//go:build !windows

package storage

import "os"

// OpenScratch unlinks the file immediately while its descriptor stays usable.
func OpenScratch(dir string) (*os.File, error) {
	if err := os.MkdirAll(dir, 0o700); err != nil {
		return nil, err
	}
	f, err := os.CreateTemp(dir, ".pinpix-*.tmp")
	if err != nil {
		return nil, err
	}
	if err := os.Remove(f.Name()); err != nil {
		f.Close()
		return nil, err
	}
	return f, nil
}

// The desktop recorder is Windows-only. Other platforms use this for tests.
func ScratchAvailable(dir string) (uint64, error) { return ^uint64(0), nil }
