package ocr

import (
	"errors"
	"fmt"
	"image"
	"math"
	"path/filepath"
	"runtime/debug"
	"sort"
	"strings"
	"sync"
	"time"
	"unicode"

	"pinpix/internal/winapi"
)

const (
	detLimitMinSide = 736
	detLimitMaxSide = 1600
	detProbThresh   = float32(0.30)
	detBoxThresh    = float32(0.50)
	detUnclipRatio  = 1.60
	recImgHeight    = 48
	recMinWidth     = 320
	recMaxWidth     = 2048
	recBatchSize    = 6
	recScoreThresh  = 0.50
	sessionIdleTTL  = 60 * time.Second
)

// PPOCREngine manages lazy-loaded PP-OCRv6 ONNX sessions and releases them
// automatically after 60s of inactivity so tray memory stays minimal.
type PPOCREngine struct {
	mu        sync.Mutex
	dir       string
	rt        *ortRuntime
	detSess   *ortSession
	recSess   *ortSession
	charList  []string
	idleTimer *time.Timer
}

// NewPPOCREngine creates a PP-OCRv6 inference engine bound to model directory dir.
func NewPPOCREngine(dir string) *PPOCREngine {
	return &PPOCREngine{dir: dir}
}

// Release immediately unloads ONNX Runtime sessions and DLL handles.
func (e *PPOCREngine) Release() {
	e.mu.Lock()
	e.releaseLocked()
	e.mu.Unlock()
}

func (e *PPOCREngine) releaseLocked() {
	if e.idleTimer != nil {
		e.idleTimer.Stop()
		e.idleTimer = nil
	}
	if e.detSess != nil {
		e.detSess.Close()
		e.detSess = nil
	}
	if e.recSess != nil {
		e.recSess.Close()
		e.recSess = nil
	}
	if e.rt != nil {
		e.rt.Close()
		e.rt = nil
	}
	e.charList = nil
}

func (e *PPOCREngine) ensureLoadedLocked() error {
	if e.detSess != nil && e.recSess != nil && len(e.charList) > 2 {
		return nil
	}
	if !Installed(e.dir) {
		return errors.New("PP-OCRv6 模型尚未下载")
	}

	rt, err := loadORTRuntime(filepath.Join(e.dir, ortDLLFile))
	if err != nil {
		return err
	}
	detSess, err := rt.NewSession(filepath.Join(e.dir, detModelFile))
	if err != nil {
		rt.Close()
		return err
	}
	recSess, err := rt.NewSession(filepath.Join(e.dir, recModelFile))
	if err != nil {
		detSess.Close()
		rt.Close()
		return err
	}

	rawDict, err := recSess.CustomMetadata("character")
	if err != nil || strings.TrimSpace(rawDict) == "" {
		recSess.Close()
		detSess.Close()
		rt.Close()
		return fmt.Errorf("无法读取 PP-OCRv6 内置字符表: %w", err)
	}

	e.rt = rt
	e.detSess = detSess
	e.recSess = recSess
	e.charList = parseCharacterList(rawDict)
	return nil
}

func (e *PPOCREngine) bumpIdleTimerLocked() {
	if e.idleTimer != nil {
		e.idleTimer.Stop()
	}
	var timer *time.Timer
	timer = time.AfterFunc(sessionIdleTTL, func() {
		e.mu.Lock()
		// A previous timer may have fired while recognition held the lock.
		if e.idleTimer != timer {
			e.mu.Unlock()
			return
		}
		e.releaseLocked()
		e.mu.Unlock()
		debug.FreeOSMemory()
	})
	e.idleTimer = timer
}

// Recognize runs PP-OCRv6 DBNet text detection + batched CTC recognition on img.
func (e *PPOCREngine) Recognize(img *image.RGBA) (winapi.OCRResult, error) {
	if img == nil || img.Bounds().Dx() < 2 || img.Bounds().Dy() < 2 {
		return winapi.OCRResult{}, errors.New("图像为空或尺寸过小")
	}

	e.mu.Lock()
	defer e.mu.Unlock()

	if err := e.ensureLoadedLocked(); err != nil {
		return winapi.OCRResult{}, err
	}
	defer e.bumpIdleTimerLocked()

	const pad = 16
	padded := padImageBorder(img, pad)
	pw, ph := padded.Bounds().Dx(), padded.Bounds().Dy()

	detTensor, detW, detH := preprocessDet(padded)
	detOut, detShape, err := e.detSess.RunFloat32(detTensor, []int64{1, 3, int64(detH), int64(detW)})
	if err != nil {
		return winapi.OCRResult{}, fmt.Errorf("PP-OCRv6 文本检测失败: %w", err)
	}
	outH, outW := detH, detW
	if len(detShape) >= 4 {
		outH, outW = int(detShape[2]), int(detShape[3])
	}

	boxes := extractTextBoxes(detOut, outW, outH, pw, ph)
	if len(boxes) == 0 {
		if pw > ph && ph <= 160 {
			boxes = []textBox{{X0: pad, Y0: pad, X1: pw - pad, Y1: ph - pad, Score: 1.0}}
		} else {
			return winapi.OCRResult{}, nil
		}
	}

	crops := make([]*image.RGBA, len(boxes))
	for i, b := range boxes {
		crops[i] = cropBoxRGBA(padded, b)
	}

	recs, err := e.recognizeCropsLocked(crops)
	if err != nil {
		return winapi.OCRResult{}, fmt.Errorf("PP-OCRv6 文本识别失败: %w", err)
	}

	type recognizedBox struct {
		box  textBox
		text string
	}
	origW, origH := img.Bounds().Dx(), img.Bounds().Dy()
	var kept []recognizedBox
	var words []winapi.OCRWord
	for i := range boxes {
		rc := recs[i]
		txt := strings.TrimSpace(rc.Text)
		if txt == "" || rc.Score < recScoreThresh {
			continue
		}
		kept = append(kept, recognizedBox{box: boxes[i], text: txt})
		if aligned := ctcSpansToWords(boxes[i], pad, origW, origH, rc.ResizedW, rc.BatchW, rc.TimeSteps, rc.Chars, len(kept)-1); len(aligned) > 0 {
			words = append(words, aligned...)
		} else {
			x0 := clampInt(boxes[i].X0-pad, 0, max(0, origW-1))
			y0 := clampInt(boxes[i].Y0-pad, 0, max(0, origH-1))
			x1 := clampInt(boxes[i].X1-pad, x0+1, origW)
			y1 := clampInt(boxes[i].Y1-pad, y0+1, origH)
			if x1 > x0 && y1 > y0 {
				words = append(words, winapi.OCRWord{
					Text: txt,
					Rect: image.Rect(x0, y0, x1, y1),
					Line: len(kept) - 1,
				})
			}
		}
	}
	if len(kept) == 0 {
		return winapi.OCRResult{}, nil
	}

	lines := assembleReadingLines(kept)
	return winapi.OCRResult{
		Text:  strings.Join(lines, "\n"),
		Lines: lines,
		Words: words,
	}, nil
}

type ctcChar struct {
	Text   string
	TStart int
	TEnd   int
}

type cropRecResult struct {
	Text      string
	Score     float32
	Chars     []ctcChar
	ResizedW  int
	BatchW    int
	TimeSteps int
}

func (e *PPOCREngine) recognizeCropsLocked(crops []*image.RGBA) ([]cropRecResult, error) {
	n := len(crops)
	results := make([]cropRecResult, n)
	if n == 0 {
		return results, nil
	}

	order := make([]int, n)
	ratios := make([]float64, n)
	for i, c := range crops {
		order[i] = i
		w, h := max(1, c.Bounds().Dx()), max(1, c.Bounds().Dy())
		ratios[i] = float64(w) / float64(h)
	}
	sort.Slice(order, func(i, j int) bool { return ratios[order[i]] < ratios[order[j]] })

	for start := 0; start < n; start += recBatchSize {
		end := min(n, start+recBatchSize)
		batchN := end - start

		maxRatio := float64(recMinWidth) / float64(recImgHeight)
		for k := start; k < end; k++ {
			if r := ratios[order[k]]; r > maxRatio {
				maxRatio = r
			}
		}
		batchW := clampInt(int(math.Ceil(float64(recImgHeight)*maxRatio)), recMinWidth, recMaxWidth)

		planeSize := recImgHeight * batchW
		itemSize := 3 * planeSize
		batchTensor := make([]float32, batchN*itemSize)
		resizedWs := make([]int, batchN)

		for bi := 0; bi < batchN; bi++ {
			crop := crops[order[start+bi]]
			cw, ch := max(1, crop.Bounds().Dx()), max(1, crop.Bounds().Dy())
			resizedW := clampInt(int(math.Ceil(float64(recImgHeight)*float64(cw)/float64(ch))), 1, batchW)
			resizedWs[bi] = resizedW
			fillRecCropBGR(crop, batchTensor[bi*itemSize:(bi+1)*itemSize], resizedW, batchW, recImgHeight)
		}

		out, outShape, err := e.recSess.RunFloat32(batchTensor, []int64{int64(batchN), 3, recImgHeight, int64(batchW)})
		if err != nil {
			return nil, err
		}
		if len(outShape) < 3 {
			return nil, fmt.Errorf("异常的识别输出形状: %v", outShape)
		}
		timeSteps := int(outShape[1])
		numClasses := int(outShape[2])

		for bi := 0; bi < batchN; bi++ {
			slice := out[bi*timeSteps*numClasses : (bi+1)*timeSteps*numClasses]
			txt, sc, spans := decodeCTCWithSpans(slice, timeSteps, numClasses, e.charList)
			origIdx := order[start+bi]
			results[origIdx] = cropRecResult{
				Text:      txt,
				Score:     sc,
				Chars:     spans,
				ResizedW:  resizedWs[bi],
				BatchW:    batchW,
				TimeSteps: timeSteps,
			}
		}
	}
	return results, nil
}

func parseCharacterList(raw string) []string {
	raw = strings.ReplaceAll(raw, "\r\n", "\n")
	raw = strings.TrimRight(raw, "\n")
	lines := strings.Split(raw, "\n")
	chars := make([]string, 0, len(lines)+2)
	chars = append(chars, "")
	chars = append(chars, lines...)
	chars = append(chars, " ")
	return chars
}

func decodeCTCWithSpans(probs []float32, timeSteps, numClasses int, charList []string) (string, float32, []ctcChar) {
	if timeSteps <= 0 || numClasses <= 0 || len(probs) < timeSteps*numClasses {
		return "", 0, nil
	}
	var sb strings.Builder
	var spans []ctcChar
	var scoreSum float64
	var count int
	prevIdx := -1

	for t := 0; t < timeSteps; t++ {
		row := probs[t*numClasses : (t+1)*numClasses]
		bestIdx := 0
		bestVal := row[0]
		for c := 1; c < numClasses; c++ {
			if row[c] > bestVal {
				bestVal = row[c]
				bestIdx = c
			}
		}
		if bestIdx != 0 {
			if bestIdx != prevIdx {
				if bestIdx < len(charList) {
					tok := charList[bestIdx]
					sb.WriteString(tok)
					spans = append(spans, ctcChar{Text: tok, TStart: t, TEnd: t + 1})
					scoreSum += float64(bestVal)
					count++
				}
			} else if len(spans) > 0 {
				spans[len(spans)-1].TEnd = t + 1
			}
		}
		prevIdx = bestIdx
	}
	if count == 0 {
		return "", 0, nil
	}
	return sb.String(), float32(scoreSum / float64(count)), spans
}

func ctcCharHalfWidth(s string, boxH float64) float64 {
	runes := []rune(s)
	if len(runes) == 0 {
		return boxH * 0.25
	}
	r := runes[0]
	if r >= 0x2E80 && r <= 0x9FFF || r >= 0xF900 && r <= 0xFAFF || r >= 0xFF00 && r <= 0xFFEF {
		return boxH * 0.50
	}
	switch r {
	case 'i', 'l', 'I', '!', '|', '.', ',', ':', ';', '\'', '`':
		return boxH * 0.20
	case 'm', 'w', 'M', 'W', '@', '%':
		return boxH * 0.40
	default:
		return boxH * 0.30
	}
}

func ctcSpansToWords(box textBox, pad, origW, origH, resizedW, batchW, timeSteps int, chars []ctcChar, lineIdx int) []winapi.OCRWord {
	if len(chars) == 0 || resizedW <= 0 || batchW <= 0 || timeSteps <= 0 {
		return nil
	}
	boxX0 := float64(box.X0 - pad)
	boxY0 := clampInt(box.Y0-pad, 0, max(0, origH-1))
	boxX1 := float64(box.X1 - pad)
	boxY1 := clampInt(box.Y1-pad, boxY0+1, origH)
	boxW := boxX1 - boxX0
	boxH := float64(boxY1 - boxY0)
	if boxW < 2 || boxH < 2 {
		return nil
	}

	stepToOrigX := (float64(batchW) / float64(timeSteps)) * (boxW / float64(resizedW))

	type glyphPos struct {
		text    string
		isSpace bool
		cx      float64
		halfW   float64
		x0, x1  float64
	}
	glyphs := make([]glyphPos, 0, len(chars))
	for _, ch := range chars {
		isSp := strings.TrimSpace(ch.Text) == ""
		tMid := (float64(ch.TStart) + float64(ch.TEnd)) * 0.5
		cx := math.Max(boxX0, math.Min(boxX1, boxX0+tMid*stepToOrigX))
		hw := math.Max(ctcCharHalfWidth(ch.Text, boxH), float64(ch.TEnd-ch.TStart)*stepToOrigX*0.5)
		glyphs = append(glyphs, glyphPos{text: ch.Text, isSpace: isSp, cx: cx, halfW: hw})
	}

	visIdx := make([]int, 0, len(glyphs))
	for i := range glyphs {
		if !glyphs[i].isSpace {
			visIdx = append(visIdx, i)
		}
	}
	if len(visIdx) == 0 {
		return nil
	}

	for k, gi := range visIdx {
		g := &glyphs[gi]
		left, right := g.cx-g.halfW, g.cx+g.halfW
		if k > 0 {
			mid := (glyphs[visIdx[k-1]].cx + g.cx) * 0.5
			if left < mid {
				left = mid
			}
		}
		if k+1 < len(visIdx) {
			mid := (g.cx + glyphs[visIdx[k+1]].cx) * 0.5
			if right > mid {
				right = mid
			}
		}
		left = math.Max(boxX0, left)
		right = math.Min(boxX1, right)
		if right <= left {
			right = left + 1
		}
		g.x0, g.x1 = left, right
	}

	gapBreak := math.Max(4.0, boxH*0.28)
	var out []winapi.OCRWord
	var curTxt strings.Builder
	var curX0, curX1 float64
	hasCur := false
	flush := func() {
		if !hasCur {
			return
		}
		if txt := strings.TrimSpace(curTxt.String()); txt != "" {
			ix0 := clampInt(int(math.Floor(curX0)), 0, max(0, origW-1))
			ix1 := clampInt(int(math.Ceil(curX1)), ix0+1, origW)
			if ix1 > ix0 && boxY1 > boxY0 {
				out = append(out, winapi.OCRWord{
					Text: txt,
					Rect: image.Rect(ix0, boxY0, ix1, boxY1),
					Line: lineIdx,
				})
			}
		}
		curTxt.Reset()
		hasCur = false
	}

	for _, g := range glyphs {
		if g.isSpace {
			flush()
			continue
		}
		if hasCur && g.x0-curX1 > gapBreak {
			flush()
		}
		if !hasCur {
			curX0, curX1 = g.x0, g.x1
			hasCur = true
		} else {
			curX0 = math.Min(curX0, g.x0)
			curX1 = math.Max(curX1, g.x1)
		}
		curTxt.WriteString(g.text)
	}
	flush()
	return out
}

type textBox struct {
	X0, Y0, X1, Y1 int
	Score          float32
}

func (b textBox) height() int { return b.Y1 - b.Y0 }

func preprocessDet(src *image.RGBA) ([]float32, int, int) {
	sw, sh := src.Bounds().Dx(), src.Bounds().Dy()
	ratio := 1.0
	minSide := min(sw, sh)
	maxSide := max(sw, sh)
	if minSide < detLimitMinSide {
		ratio = math.Min(2.0, float64(detLimitMinSide)/float64(minSide))
	}
	if float64(maxSide)*ratio > float64(detLimitMaxSide) {
		ratio = float64(detLimitMaxSide) / float64(maxSide)
	}

	rw := max(32, int(math.Round(float64(sw)*ratio/32.0))*32)
	rh := max(32, int(math.Round(float64(sh)*ratio/32.0))*32)

	plane := rw * rh
	out := make([]float32, 3*plane)
	invX := float64(sw) / float64(rw)
	invY := float64(sh) / float64(rh)

	for y := 0; y < rh; y++ {
		sy := (float64(y)+0.5)*invY - 0.5
		y0 := clampInt(int(math.Floor(sy)), 0, sh-1)
		y1 := clampInt(y0+1, 0, sh-1)
		fy := math.Max(0, sy-float64(y0))
		sRow0, sRow1, dRow := y0*src.Stride, y1*src.Stride, y*rw
		for x := 0; x < rw; x++ {
			sx := (float64(x)+0.5)*invX - 0.5
			x0 := clampInt(int(math.Floor(sx)), 0, sw-1)
			x1 := clampInt(x0+1, 0, sw-1)
			fx := math.Max(0, sx-float64(x0))
			o00, o10, o01, o11 := sRow0+x0*4, sRow0+x1*4, sRow1+x0*4, sRow1+x1*4
			r := bilerp(src.Pix[o00], src.Pix[o10], src.Pix[o01], src.Pix[o11], fx, fy)
			g := bilerp(src.Pix[o00+1], src.Pix[o10+1], src.Pix[o01+1], src.Pix[o11+1], fx, fy)
			b := bilerp(src.Pix[o00+2], src.Pix[o10+2], src.Pix[o01+2], src.Pix[o11+2], fx, fy)
			idx := dRow + x
			out[0*plane+idx] = float32(b*(1.0/127.5) - 1.0)
			out[1*plane+idx] = float32(g*(1.0/127.5) - 1.0)
			out[2*plane+idx] = float32(r*(1.0/127.5) - 1.0)
		}
	}
	return out, rw, rh
}

func fillRecCropBGR(crop *image.RGBA, dst []float32, resizedW, batchW, targetH int) {
	sw, sh := crop.Bounds().Dx(), crop.Bounds().Dy()
	plane := targetH * batchW
	invX := float64(sw) / float64(resizedW)
	invY := float64(sh) / float64(targetH)
	for y := 0; y < targetH; y++ {
		sy := (float64(y)+0.5)*invY - 0.5
		y0 := clampInt(int(math.Floor(sy)), 0, sh-1)
		y1 := clampInt(y0+1, 0, sh-1)
		fy := math.Max(0, sy-float64(y0))
		sRow0, sRow1, dRow := y0*crop.Stride, y1*crop.Stride, y*batchW
		for x := 0; x < resizedW; x++ {
			sx := (float64(x)+0.5)*invX - 0.5
			x0 := clampInt(int(math.Floor(sx)), 0, sw-1)
			x1 := clampInt(x0+1, 0, sw-1)
			fx := math.Max(0, sx-float64(x0))
			o00, o10, o01, o11 := sRow0+x0*4, sRow0+x1*4, sRow1+x0*4, sRow1+x1*4
			r := bilerp(crop.Pix[o00], crop.Pix[o10], crop.Pix[o01], crop.Pix[o11], fx, fy)
			g := bilerp(crop.Pix[o00+1], crop.Pix[o10+1], crop.Pix[o01+1], crop.Pix[o11+1], fx, fy)
			b := bilerp(crop.Pix[o00+2], crop.Pix[o10+2], crop.Pix[o01+2], crop.Pix[o11+2], fx, fy)
			idx := dRow + x
			dst[0*plane+idx] = float32(b*(1.0/127.5) - 1.0)
			dst[1*plane+idx] = float32(g*(1.0/127.5) - 1.0)
			dst[2*plane+idx] = float32(r*(1.0/127.5) - 1.0)
		}
	}
}

func extractTextBoxes(probMap []float32, mapW, mapH, origW, origH int) []textBox {
	if mapW <= 0 || mapH <= 0 || len(probMap) < mapW*mapH {
		return nil
	}
	n := mapW * mapH
	bin := make([]uint8, n)
	for i := 0; i < n; i++ {
		if probMap[i] > detProbThresh {
			bin[i] = 1
		}
	}
	dilated := make([]uint8, n)
	for y := 0; y < mapH; y++ {
		yMin, yMax := max(0, y-1), min(mapH-1, y+1)
		for x := 0; x < mapW; x++ {
			if bin[y*mapW+x] == 0 {
				continue
			}
			xMin, xMax := max(0, x-1), min(mapW-1, x+1)
			for yy := yMin; yy <= yMax; yy++ {
				row := yy * mapW
				for xx := xMin; xx <= xMax; xx++ {
					dilated[row+xx] = 1
				}
			}
		}
	}

	visited := make([]bool, n)
	queue := make([]int, 0, 256)
	scaleX := float64(origW) / float64(mapW)
	scaleY := float64(origH) / float64(mapH)

	var boxes []textBox
	for y := 0; y < mapH; y++ {
		for x := 0; x < mapW; x++ {
			start := y*mapW + x
			if dilated[start] == 0 || visited[start] {
				continue
			}
			visited[start] = true
			queue = append(queue[:0], start)

			minX, maxX, minY, maxY := x, x, y, y
			var probSum float64
			var probCnt int

			for head := 0; head < len(queue); head++ {
				cur := queue[head]
				cx, cy := cur%mapW, cur/mapW
				if cx < minX {
					minX = cx
				}
				if cx > maxX {
					maxX = cx
				}
				if cy < minY {
					minY = cy
				}
				if cy > maxY {
					maxY = cy
				}
				probSum += float64(probMap[cur])
				probCnt++
				for dy := -1; dy <= 1; dy++ {
					ny := cy + dy
					if ny < 0 || ny >= mapH {
						continue
					}
					row := ny * mapW
					for dx := -1; dx <= 1; dx++ {
						if dx == 0 && dy == 0 {
							continue
						}
						nx := cx + dx
						if nx < 0 || nx >= mapW {
							continue
						}
						idx := row + nx
						if dilated[idx] != 0 && !visited[idx] {
							visited[idx] = true
							queue = append(queue, idx)
						}
					}
				}
			}

			bw, bh := float64(maxX-minX+1), float64(maxY-minY+1)
			if bw < 3 || bh < 3 || probCnt == 0 {
				continue
			}
			score := float32(probSum / float64(probCnt))
			if score < detBoxThresh {
				continue
			}
			dist := (bw * bh) * detUnclipRatio / (2.0 * (bw + bh))
			padX := math.Max(1.0, dist*0.85)
			padY := math.Max(1.0, dist*0.90)
			ox0 := clampInt(int(math.Floor((float64(minX)-padX)*scaleX)), 0, origW-1)
			oy0 := clampInt(int(math.Floor((float64(minY)-padY)*scaleY)), 0, origH-1)
			ox1 := clampInt(int(math.Ceil((float64(maxX+1)+padX)*scaleX)), ox0+1, origW)
			oy1 := clampInt(int(math.Ceil((float64(maxY+1)+padY)*scaleY)), oy0+1, origH)
			if ox1-ox0 < 4 || oy1-oy0 < 4 {
				continue
			}
			boxes = append(boxes, textBox{X0: ox0, Y0: oy0, X1: ox1, Y1: oy1, Score: score})
			if len(boxes) >= 1000 {
				return boxes
			}
		}
	}
	return boxes
}

func assembleReadingLines[T interface {
	~struct {
		box  textBox
		text string
	}
}](items []T) []string {
	type item struct {
		box  textBox
		text string
	}
	all := make([]item, len(items))
	for i, it := range items {
		v := struct {
			box  textBox
			text string
		}(it)
		all[i] = item{box: v.box, text: v.text}
	}
	sort.Slice(all, func(i, j int) bool {
		ci, cj := all[i].box.Y0+all[i].box.Y1, all[j].box.Y0+all[j].box.Y1
		if ci != cj {
			return ci < cj
		}
		return all[i].box.X0 < all[j].box.X0
	})
	type rowGroup struct {
		y0, y1 int
		items  []item
	}
	var rows []rowGroup
	for _, it := range all {
		placed := false
		for ri := range rows {
			ov := min(rows[ri].y1, it.box.Y1) - max(rows[ri].y0, it.box.Y0)
			minH := min(rows[ri].y1-rows[ri].y0, it.box.height())
			if minH > 0 && float64(ov)/float64(minH) >= 0.45 {
				rows[ri].items = append(rows[ri].items, it)
				rows[ri].y0 = min(rows[ri].y0, it.box.Y0)
				rows[ri].y1 = max(rows[ri].y1, it.box.Y1)
				placed = true
				break
			}
		}
		if !placed {
			rows = append(rows, rowGroup{y0: it.box.Y0, y1: it.box.Y1, items: []item{it}})
		}
	}
	sort.Slice(rows, func(i, j int) bool { return rows[i].y0 < rows[j].y0 })
	lines := make([]string, 0, len(rows))
	for _, rg := range rows {
		sort.Slice(rg.items, func(i, j int) bool { return rg.items[i].box.X0 < rg.items[j].box.X0 })
		var sb strings.Builder
		for idx, it := range rg.items {
			if idx > 0 {
				prev := rg.items[idx-1]
				gap := it.box.X0 - prev.box.X1
				avgH := float64(prev.box.height()+it.box.height()) * 0.5
				if shouldInsertGapSpace(prev.text, it.text, gap, avgH) {
					sb.WriteByte(' ')
				}
			}
			sb.WriteString(it.text)
		}
		if line := strings.TrimSpace(sb.String()); line != "" {
			lines = append(lines, line)
		}
	}
	return lines
}

func shouldInsertGapSpace(left, right string, gapPx int, avgH float64) bool {
	if float64(gapPx) > avgH*0.35 {
		return true
	}
	lr, rr := []rune(left), []rune(right)
	if len(lr) == 0 || len(rr) == 0 {
		return false
	}
	if unicode.In(lr[len(lr)-1], unicode.Han) && unicode.In(rr[0], unicode.Han) {
		return false
	}
	return true
}

func padImageBorder(src *image.RGBA, pad int) *image.RGBA {
	sw, sh := src.Bounds().Dx(), src.Bounds().Dy()
	dw, dh := sw+pad*2, sh+pad*2
	dst := image.NewRGBA(image.Rect(0, 0, dw, dh))
	var sr, sg, sb, n int
	stepX, stepY := max(1, sw/16), max(1, sh/16)
	for x := 0; x < sw; x += stepX {
		o0, o1 := x*4, (sh-1)*src.Stride+x*4
		sr += int(src.Pix[o0]) + int(src.Pix[o1])
		sg += int(src.Pix[o0+1]) + int(src.Pix[o1+1])
		sb += int(src.Pix[o0+2]) + int(src.Pix[o1+2])
		n += 2
	}
	for y := 0; y < sh; y += stepY {
		o0, o1 := y*src.Stride, y*src.Stride+(sw-1)*4
		sr += int(src.Pix[o0]) + int(src.Pix[o1])
		sg += int(src.Pix[o0+1]) + int(src.Pix[o1+1])
		sb += int(src.Pix[o0+2]) + int(src.Pix[o1+2])
		n += 2
	}
	br, bg, bb := uint8(255), uint8(255), uint8(255)
	if n > 0 {
		br, bg, bb = uint8(sr/n), uint8(sg/n), uint8(sb/n)
	}
	for i := 0; i < len(dst.Pix); i += 4 {
		dst.Pix[i+0], dst.Pix[i+1], dst.Pix[i+2], dst.Pix[i+3] = br, bg, bb, 255
	}
	for y := 0; y < sh; y++ {
		copy(dst.Pix[(y+pad)*dst.Stride+pad*4:(y+pad)*dst.Stride+(pad+sw)*4], src.Pix[y*src.Stride:y*src.Stride+sw*4])
	}
	return dst
}

func cropBoxRGBA(src *image.RGBA, b textBox) *image.RGBA {
	sw, sh := src.Bounds().Dx(), src.Bounds().Dy()
	x0, y0 := clampInt(b.X0, 0, sw-1), clampInt(b.Y0, 0, sh-1)
	x1, y1 := clampInt(b.X1, x0+1, sw), clampInt(b.Y1, y0+1, sh)
	w, h := x1-x0, y1-y0
	dst := image.NewRGBA(image.Rect(0, 0, w, h))
	for y := 0; y < h; y++ {
		copy(dst.Pix[y*dst.Stride:y*dst.Stride+w*4], src.Pix[(y0+y)*src.Stride+x0*4:(y0+y)*src.Stride+x1*4])
	}
	return dst
}

func bilerp(c00, c10, c01, c11 uint8, fx, fy float64) float64 {
	return (float64(c00)*(1-fx)+float64(c10)*fx)*(1-fy) + (float64(c01)*(1-fx)+float64(c11)*fx)*fy
}

func clampInt(v, lo, hi int) int {
	if v < lo {
		return lo
	}
	if v > hi {
		return hi
	}
	return v
}
