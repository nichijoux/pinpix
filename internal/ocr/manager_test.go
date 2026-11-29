package ocr

import (
	"context"
	"crypto/sha256"
	"errors"
	"fmt"
	"io"
	"net/http"
	"net/http/httptest"
	"os"
	"path/filepath"
	"strconv"
	"strings"
	"sync/atomic"
	"testing"
	"time"
)

func TestDownloadAssetRetriesInterruptedTransfer(t *testing.T) {
	payload := strings.Repeat("verified runtime bytes", 100)
	var requests atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Length", strconv.Itoa(len(payload)))
		if requests.Add(1) == 1 {
			// A shorter body than Content-Length reproduces unexpected EOF.
			fmt.Fprint(w, payload[:100])
			return
		}
		fmt.Fprint(w, payload)
	}))
	defer server.Close()
	asset := modelAsset{URL: server.URL, Label: "ONNX Runtime", SHA256: fmt.Sprintf("%x", sha256.Sum256([]byte(payload)))}
	path := filepath.Join(t.TempDir(), "runtime.download")
	if err := downloadAsset(context.Background(), server.Client(), asset, path, nil); err != nil {
		t.Fatal(err)
	}
	got, err := os.ReadFile(path)
	if err != nil || string(got) != payload || requests.Load() != 2 {
		t.Fatalf("download = %d bytes, %v; requests = %d", len(got), err, requests.Load())
	}
}

func TestDownloadAssetRetriesTemporaryFailures(t *testing.T) {
	for _, status := range []int{http.StatusRequestTimeout, http.StatusTooManyRequests, http.StatusBadGateway, http.StatusServiceUnavailable} {
		t.Run(strconv.Itoa(status), func(t *testing.T) {
			var requests atomic.Int32
			server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
				if requests.Add(1) == 1 {
					w.WriteHeader(status)
					return
				}
				fmt.Fprint(w, "runtime")
			}))
			defer server.Close()
			path := filepath.Join(t.TempDir(), "runtime.download")
			if err := downloadAsset(context.Background(), server.Client(), modelAsset{URL: server.URL}, path, nil); err != nil {
				t.Fatal(err)
			}
			if requests.Load() != 2 {
				t.Fatalf("requests = %d, want 2", requests.Load())
			}
		})
	}
}

func TestDownloadAssetRetriesChecksumMismatch(t *testing.T) {
	var requests atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		if requests.Add(1) == 1 {
			fmt.Fprint(w, "corrupted runtime")
			return
		}
		fmt.Fprint(w, "runtime")
	}))
	defer server.Close()
	asset := modelAsset{URL: server.URL, SHA256: fmt.Sprintf("%x", sha256.Sum256([]byte("runtime")))}
	if err := downloadAsset(context.Background(), server.Client(), asset, filepath.Join(t.TempDir(), "runtime.download"), nil); err != nil {
		t.Fatal(err)
	}
	if requests.Load() != 2 {
		t.Fatalf("requests = %d, want 2", requests.Load())
	}
}

func TestDownloadAssetRetryLimitRemovesPartialFile(t *testing.T) {
	var requests atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests.Add(1)
		w.Header().Set("Content-Length", "1000")
		fmt.Fprint(w, "incomplete")
	}))
	defer server.Close()
	path := filepath.Join(t.TempDir(), "runtime.download")
	err := downloadAsset(context.Background(), server.Client(), modelAsset{URL: server.URL}, path, nil)
	if !errors.Is(err, io.ErrUnexpectedEOF) || requests.Load() != 3 {
		t.Fatalf("error = %v, requests = %d; want unexpected EOF after 3 attempts", err, requests.Load())
	}
	if _, err := os.Stat(path); !os.IsNotExist(err) {
		t.Fatalf("partial download still exists: %v", err)
	}
}

func TestDownloadAssetDoesNotRetryPermanentFailure(t *testing.T) {
	var requests atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests.Add(1)
		w.WriteHeader(http.StatusNotFound)
	}))
	defer server.Close()
	err := downloadAsset(context.Background(), server.Client(), modelAsset{URL: server.URL}, filepath.Join(t.TempDir(), "runtime.download"), nil)
	if err == nil || requests.Load() != 1 {
		t.Fatalf("error = %v, requests = %d; want one permanent failure", err, requests.Load())
	}
}

func TestDownloadAssetCancellationDuringRetry(t *testing.T) {
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	var requests atomic.Int32
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		requests.Add(1)
		w.WriteHeader(http.StatusServiceUnavailable)
	}))
	defer server.Close()
	client := server.Client()
	client.Transport = roundTripperFunc(func(r *http.Request) (*http.Response, error) {
		response, err := http.DefaultTransport.RoundTrip(r)
		// Cancel as soon as the failed response has actually been read.
		if err == nil {
			response.Body = &cancelOnClose{ReadCloser: response.Body, cancel: cancel}
		}
		return response, err
	})
	started := time.Now()
	err := downloadAsset(ctx, client, modelAsset{URL: server.URL}, filepath.Join(t.TempDir(), "runtime.download"), nil)
	if !errors.Is(err, context.Canceled) || requests.Load() != 1 || time.Since(started) > time.Second {
		t.Fatalf("cancellation = %v, requests = %d, duration = %v", err, requests.Load(), time.Since(started))
	}
}

type roundTripperFunc func(*http.Request) (*http.Response, error)

func (f roundTripperFunc) RoundTrip(r *http.Request) (*http.Response, error) { return f(r) }

type cancelOnClose struct {
	io.ReadCloser
	cancel context.CancelFunc
}

func (r *cancelOnClose) Close() error {
	err := r.ReadCloser.Close()
	r.cancel()
	return err
}
