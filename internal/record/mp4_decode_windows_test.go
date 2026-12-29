//go:build windows

package record

import (
	"bytes"
	"context"
	"image"
	"image/color"
	"image/draw"
	"math"
	"os"
	"os/exec"
	"path/filepath"
	"regexp"
	"strconv"
	"testing"
	"time"
)

// Uses the same opt-in as TestRecordingIntegration. FFmpeg decodes the
// finished file independently of the Media Foundation writer.
func TestMP4OddCropAndPlayback(t *testing.T) {
	if os.Getenv("PINPIX_RECORD_TEST_DIR") == "" {
		t.Skip("set PINPIX_RECORD_TEST_DIR and put ffmpeg on PATH")
	}
	decoder, err := exec.LookPath("ffmpeg")
	if err != nil {
		t.Skip("ffmpeg is required for independent playback checks")
	}
	clip := &Clip{Width: 161, Height: 97, FPS: 10}
	defer clip.Close()
	writer := frameWriter{clip: clip, dir: t.TempDir()}
	red, green, blue := color.RGBA{232, 22, 20, 255}, color.RGBA{23, 224, 20, 255}, color.RGBA{30, 30, 229, 255}
	colors := []color.RGBA{green, red, red, blue, green}
	for _, ink := range colors {
		img := image.NewRGBA(image.Rect(0, 0, 161, 97))
		draw.Draw(img, img.Rect, image.NewUniform(ink), image.Point{}, draw.Src)
		draw.Draw(img, image.Rect(0, 48, 161, 97), image.White, image.Point{}, draw.Src)
		if err := writer.append(img); err != nil {
			t.Fatal(err)
		}
	}
	part := clip.Trim(1, 4)
	defer part.Close()
	clip.Close()
	path := filepath.Join(t.TempDir(), "录制 选段.mp4")
	if err := part.Export(path, FormatMP4); err != nil {
		t.Fatal(err)
	}
	part.Close()
	ctx, cancel := context.WithTimeout(t.Context(), 30*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, decoder, "-nostdin", "-hide_banner", "-i", path, "-vf", "showinfo", "-fps_mode", "passthrough", "-pix_fmt", "rgb24", "-f", "rawvideo", "pipe:1")
	var log bytes.Buffer
	cmd.Stderr = &log
	pixels, err := cmd.Output()
	if err != nil {
		t.Fatalf("MP4 playback: %v\n%s", err, log.String())
	}
	info := regexp.MustCompile(`\bn:\s*\d+\s+pts:\s*\d+\s+pts_time:(\S+).*\bs:160x96\b`).FindAllStringSubmatch(log.String(), -1)
	const stride = 160 * 96 * 3
	if len(info) != 4 || len(pixels) != 4*stride {
		t.Fatalf("decoded %d frames, %d bytes\n%s", len(info), len(pixels), log.String())
	}
	for i, frame := range info {
		pts, err := strconv.ParseFloat(frame[1], 64)
		if err != nil || math.Abs(pts-float64(i)/10) > 0.001 {
			t.Fatalf("frame %d time: %s", i, frame[1])
		}
		for _, spot := range []struct {
			y    int
			want color.RGBA
		}{{24, colors[1+i]}, {72, color.RGBA{255, 255, 255, 255}}} {
			offset := i*stride + (spot.y*160+80)*3
			got := pixels[offset : offset+3]
			for channel, want := range []byte{spot.want.R, spot.want.G, spot.want.B} {
				if math.Abs(float64(got[channel])-float64(want)) > 12 {
					t.Fatalf("frame %d y=%d RGB %v, want %v", i, spot.y, got, spot.want)
				}
			}
		}
	}
}
