//go:build !windows

package ocr

import "errors"

type ortRuntime struct{}
type ortSession struct{}

func loadORTRuntime(string) (*ortRuntime, error) {
	return nil, errors.New("PP-OCRv6 本地推理目前仅支持 Windows")
}

func (*ortRuntime) Close()                                        {}
func (*ortRuntime) NewSession(string) (*ortSession, error)        { return nil, errors.New("unsupported") }
func (*ortSession) Close()                                        {}
func (*ortSession) CustomMetadata(string) (string, error)         { return "", errors.New("unsupported") }
func (*ortSession) RunFloat32([]float32, []int64) ([]float32, []int64, error) {
	return nil, nil, errors.New("unsupported")
}
