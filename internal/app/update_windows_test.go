//go:build windows && pinpix_native

package app

import (
	"errors"
	"io"
	"net/http"
	"strings"
	"sync/atomic"
	"testing"
	"time"

	"github.com/egoist/mygo"
)

// Only the dedicated window child installs this transport. It cannot
// connect to a release service, download an executable or launch one.
type updateReplies struct {
	count   atomic.Int32
	replies chan *http.Response
}

func (u *updateReplies) RoundTrip(req *http.Request) (*http.Response, error) {
	if req.Method != http.MethodGet || req.URL.Path != "/repos/nichijoux/pinpix/releases/latest" {
		return nil, errors.New("unexpected request during update check")
	}
	u.count.Add(1)
	select {
	case resp := <-u.replies:
		resp.Request = req
		return resp, nil
	case <-req.Context().Done():
		return nil, req.Context().Err()
	}
}

func TestNativeUpdateStatusAndToastReplacement(t *testing.T) {
	if !inWindowHost() {
		launchWindowTest(t, t.TempDir())
		return
	}
	if mygo.Updater.Enabled() {
		t.Fatal("test requires an unpackaged executable without a native update feed")
	}
	a := &App{settings: Settings{Language: "zh-CN"}}
	stub := &updateReplies{replies: make(chan *http.Response, 1)}
	old := http.DefaultTransport
	http.DefaultTransport = stub
	defer func() { http.DefaultTransport = old }()
	await := func(what string, ready func() bool) {
		t.Helper()
		deadline := time.Now().Add(8 * time.Second)
		for !ready() {
			if time.Now().After(deadline) {
				t.Fatalf("timed out waiting for %s, state %+v", what, a.GetUpdateState())
			}
			time.Sleep(10 * time.Millisecond)
		}
	}
	check := func(n int32, silent bool, status int, body string) UpdateState {
		t.Helper()
		a.CheckForUpdates(silent)
		await("pending request", func() bool { return stub.count.Load() >= n })
		a.CheckForUpdates(!silent)
		if s := a.GetUpdateState(); !s.Checking || s.ErrorMsg != "" || s.StatusMsg != "正在检查最新版本..." {
			t.Fatalf("pending check: %+v", s)
		}
		stub.replies <- &http.Response{StatusCode: status, Header: make(http.Header), Body: io.NopCloser(strings.NewReader(body))}
		await("update result", func() bool { return !a.GetUpdateState().Checking })
		if stub.count.Load() != n {
			t.Fatalf("duplicate update request, got %d want %d", stub.count.Load(), n)
		}
		return a.GetUpdateState()
	}
	toast := func() (*mygo.Window, string, string, int) {
		a.mu.Lock()
		defer a.mu.Unlock()
		return a.toastWin, a.toastMsg, a.toastActionLabel, a.toastSeq
	}
	current := check(1, true, 404, "")
	if current.HasUpdate || current.LatestVer != "1.1.1" || current.LastChecked.IsZero() || current.StatusMsg != "当前已是最新版本" {
		t.Fatalf("silent missing release: %+v", current)
	}
	check(2, false, 200, `{"tag_name":"v1.1.1"}`)
	await("manual feedback", func() bool {
		w, msg, _, seq := toast()
		return w != nil && seq == 1 && msg == "当前已是最新版本 v1.1.1"
	})
	first, _, _, _ := toast()
	update := check(3, true, 200, `{"tag_name":"v1.2.0"}`)
	if !update.HasUpdate || update.Release == nil || update.LatestVer != "1.2.0" || update.StatusMsg != "发现新版本 v1.2.0" {
		t.Fatalf("new release: %+v", update)
	}
	await("silent check announcing a newer release", func() bool {
		w, msg, _, seq := toast()
		return w == first && seq == 2 && msg == "发现新版本 v1.2.0，可在「关于」中下载升级"
	})
	failed := check(4, false, 429, "")
	if !strings.Contains(failed.ErrorMsg, "429") || failed.StatusMsg != "" || failed.Release != update.Release ||
		!failed.HasUpdate || !failed.LastChecked.IsZero() {
		t.Fatalf("failed check should retain the last offer but clear its timestamp: %+v", failed)
	}
	a.ShowToastWithAction("saved", "open", func() { t.Error("toast action ran without a click") })
	// The earlier 2200 ms dismissals may not close the replacement action
	// toast. Its own 4500 ms timer must clear the action and close it.
	time.Sleep(2500 * time.Millisecond)
	if w, msg, label, seq := toast(); w != first || w.IsDestroyed() || msg != "saved" || label != "open" || seq != 3 {
		t.Fatalf("stale toast dismissal or unexpected feedback: %q %q %d", msg, label, seq)
	}
	await("action toast dismissal", func() bool {
		w, _, label, _ := toast()
		return w == nil && label == "" && first.IsDestroyed()
	})
}
