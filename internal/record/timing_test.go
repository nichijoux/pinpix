package record

import (
	"bytes"
	"encoding/binary"
	"encoding/json"
	"image"
	"image/gif"
	"os"
	"testing"

	"golang.org/x/image/webp"
)

func TestAnimationClocksAndIdenticalFrames(t *testing.T) {
	data, err := os.ReadFile("../../testdata/behavior/record-timing.json")
	if err != nil {
		t.Fatal(err)
	}
	var clocks []struct {
		FPS          int
		Centiseconds int `json:"gif_cs"`
		Milliseconds int `json:"webp_ms"`
		Denominator  int `json:"apng_denominator"`
	}
	if err := json.Unmarshal(data, &clocks); err != nil || len(clocks) != 6 {
		t.Fatalf("clock fixture: %v (%d rows)", err, len(clocks))
	}
	img := sample(18, 14, 11)
	frames := []*image.RGBA{img, img}
	for _, tc := range clocks {
		raw, err := EncodeGIF(frames, tc.FPS)
		if err != nil {
			t.Fatal(err)
		}
		g, err := gif.DecodeAll(bytes.NewReader(raw))
		if err != nil {
			t.Fatal(err)
		}
		if len(g.Delay) != 2 || g.Delay[0] != tc.Centiseconds || g.Delay[1] != tc.Centiseconds || g.LoopCount != 0 {
			t.Fatalf("%d FPS GIF: delays %v, want two frames of %d cs, loop=%d", tc.FPS, g.Delay, tc.Centiseconds, g.LoopCount)
		}
		raw, err = EncodeAPNG(frames, tc.FPS)
		if err != nil {
			t.Fatal(err)
		}
		n := 0
		for _, chunk := range splitPNGChunks(raw) {
			if chunk.typ != "fcTL" {
				continue
			}
			n++
			if num, den := binary.BigEndian.Uint16(chunk.data[20:]), binary.BigEndian.Uint16(chunk.data[22:]); num != 1 || int(den) != tc.Denominator {
				t.Fatalf("%d FPS APNG %d/%d", tc.FPS, num, den)
			}
		}
		if n != 2 {
			t.Fatalf("%d FPS APNG lost a duplicate", tc.FPS)
		}
		raw, err = EncodeAnimatedWebP(frames, tc.FPS)
		if err != nil {
			t.Fatal(err)
		}
		n = 0
		for pos := 12; pos+8 <= len(raw); {
			size := int(binary.LittleEndian.Uint32(raw[pos+4:]))
			if string(raw[pos:pos+4]) == "ANMF" {
				n++
				ms := int(binary.LittleEndian.Uint32(raw[pos+20:]) & 0xffffff)
				if ms != tc.Milliseconds {
					t.Fatalf("%d FPS WebP got %dms", tc.FPS, ms)
				}
			}
			pos += 8 + size + size%2
		}
		if n != 2 {
			t.Fatalf("%d FPS WebP lost a duplicate", tc.FPS)
		}
	}
	raw, err := EncodeAnimatedWebP(frames[:1], 15)
	if err != nil {
		t.Fatal(err)
	}
	first, err := webp.Decode(bytes.NewReader(raw))
	if err != nil || first.Bounds() != img.Bounds() || string(raw[12:16]) != "VP8L" {
		t.Fatalf("single WebP: %v", err)
	}
}
