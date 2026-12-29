package record

import (
	"image"
	"math/rand/v2"
	"testing"
)

func BenchmarkCaptureCache1080(b *testing.B) {
	benchmarkCache(b, sample(1920, 1080, 0), 30)
}

// High-entropy input forces the file-backed path even for a short recording.
func BenchmarkCaptureCacheNoise1080(b *testing.B) {
	img := image.NewRGBA(image.Rect(0, 0, 1920, 1080))
	rng := rand.NewChaCha8([32]byte{1})
	_, _ = rng.Read(img.Pix)
	for i := 3; i < len(img.Pix); i += 4 {
		img.Pix[i] = 255
	}
	benchmarkCache(b, img, 15)
}

// A benchmark iteration is one complete clip. Release the file after each
// iteration so increasing -benchtime does not grow the scratch directory.
func benchmarkCache(b *testing.B, img *image.RGBA, frames int) {
	dir := b.TempDir()
	var cache int
	var disk int64
	b.ReportAllocs()
	for b.Loop() {
		clip := &Clip{Width: img.Rect.Dx(), Height: img.Rect.Dy(), FPS: 15}
		writer := frameWriter{clip: clip, dir: dir, remaining: frameCacheBytes}
		for i := range frames {
			img.Pix[0] = byte(i)
			if err := writer.append(img); err != nil {
				clip.Close()
				b.Fatal(err)
			}
		}
		cache, disk = frameCacheBytes-writer.remaining, writer.offset
		clip.Close()
	}
	b.ReportMetric(float64(frames), "frames/op")
	b.ReportMetric(float64(cache)/1048576, "MiBcached")
	b.ReportMetric(float64(disk)/1048576, "MiBdisk")
}
