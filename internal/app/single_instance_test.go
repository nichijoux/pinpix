package app

import (
	"bufio"
	"context"
	"fmt"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"testing"
	"time"

	"github.com/egoist/mygo"
)

func TestRunSingleInstance(t *testing.T) {
	ctx, cancel := context.WithTimeout(context.Background(), 20*time.Second)
	defer cancel()

	// Give both processes an isolated, short socket path so the test neither
	// contacts a running PinPix nor holds its real lock until the suite exits.
	dir := t.TempDir()
	command := func(mode string) *exec.Cmd {
		cmd := exec.CommandContext(ctx, os.Args[0], "-test.run=^TestRunSingleInstanceHelper$")
		cmd.Dir = dir
		cmd.Env = append(os.Environ(),
			"PINPIX_TEST_SINGLE_INSTANCE="+mode,
			"XDG_RUNTIME_DIR=.",
			"MYGO_GENERATE=",
		)
		return cmd
	}

	first := command("primary")
	first.Stderr = os.Stderr
	in, err := first.StdinPipe()
	if err != nil {
		t.Fatal(err)
	}
	defer in.Close()
	out, err := first.StdoutPipe()
	if err != nil {
		t.Fatal(err)
	}
	if err := first.Start(); err != nil {
		t.Fatal(err)
	}
	defer func() {
		_ = first.Process.Kill()
		_ = first.Wait()
	}()

	lines := bufio.NewScanner(out)
	if !lines.Scan() || lines.Text() != "locked" {
		t.Fatalf("primary instance did not acquire its lock: %q (%v)", lines.Text(), lines.Err())
	}

	// App.Run must hand off and return without starting the native event loop.
	// Calling that loop from a test goroutine would otherwise return an error.
	if output, err := command("secondary").CombinedOutput(); err != nil {
		t.Fatalf("second instance did not exit cleanly: %v\n%s", err, output)
	}
}

func TestRunSingleInstanceHelper(t *testing.T) {
	switch os.Getenv("PINPIX_TEST_SINGLE_INSTANCE") {
	case "primary":
		mygo.App.SetName("PinPix")
		if !mygo.App.RequestSingleInstanceLock() {
			t.Fatal("isolated primary instance could not acquire its lock")
		}
		fmt.Println("locked")
		_, _ = io.Copy(io.Discard, os.Stdin)
	case "secondary":
		a := NewWithSettingsPath(filepath.Join(t.TempDir(), "settings.json"))
		if err := a.Run(); err != nil {
			t.Fatalf("Run: %v", err)
		}
		if mygo.App.IsReady() || a.tray != nil || a.panelWin != nil {
			t.Fatal("second instance initialized the application UI")
		}
	}
}
