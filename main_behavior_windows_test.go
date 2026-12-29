//go:build windows

package main

import (
	"context"
	"encoding/json"
	"errors"
	"net"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"testing"
	"time"

	"github.com/egoist/mygo"
)

// Use an isolated current directory to keep AF_UNIX paths below 100 bytes
// even on machines with long profile paths. Both failure paths prevent UI
// startup and all data (including the legacy root) belongs to this test.
func TestStartupBeforeUI(t *testing.T) {
	if mode := os.Getenv("PINPIX_TEST_EARLY_START"); mode != "" {
		cwd, err := os.Getwd()
		if err != nil || os.Getenv("XDG_RUNTIME_DIR") != "." || os.Getenv("PINPIX_DATA_DIR") != filepath.Join(cwd, "data") ||
			os.Getenv("APPDATA") != filepath.Join(cwd, "roaming") {
			t.Fatal("child did not receive isolated runtime directories")
		}
		err = run()
		if mode == "handoff" && err != nil {
			t.Fatalf("secondary touched blocked storage: %v", err)
		}
		if mode == "migration" && (err == nil || !strings.Contains(err.Error(), "destination is not a regular file")) {
			t.Fatalf("unsafe migration result: %v", err)
		}
		if mygo.App.IsReady() {
			t.Fatal("unexpected UI initialization")
		}
		return
	}
	for _, mode := range []string{"handoff", "migration"} {
		t.Run(mode, func(t *testing.T) {
			root := t.TempDir()
			t.Chdir(root)
			root, err := os.Getwd()
			if err != nil {
				t.Fatal(err)
			}
			data := filepath.Join(root, "data")
			roaming := filepath.Join(root, "roaming")
			legacy := filepath.Join(roaming, "PinPix", "settings.json")
			if err := os.MkdirAll(filepath.Dir(legacy), 0700); err != nil {
				t.Fatal(err)
			}
			const original = `{"language":"en","watermark_text":"private-fixture-marker"}`
			if err := os.WriteFile(legacy, []byte(original), 0600); err != nil {
				t.Fatal(err)
			}
			ctx, cancel := context.WithTimeout(t.Context(), 15*time.Second)
			defer cancel()
			args := []string{"-test.run=^TestStartupBeforeUI$", "--", "含 空格.png"}
			cmd := exec.CommandContext(ctx, os.Args[0], args...)
			cmd.Dir = root
			cmd.Env = append(os.Environ(), "PINPIX_TEST_EARLY_START="+mode, "XDG_RUNTIME_DIR=.", "MYGO_GENERATE=",
				"APPDATA="+roaming, "LOCALAPPDATA="+filepath.Join(root, "local"), "USERPROFILE="+root,
				"HOME="+root, "TEMP="+root, "TMP="+root, "PINPIX_DATA_DIR="+data)
			logPath := filepath.Join(data, "logs", "pinpix.log")
			if mode == "handoff" {
				if err := os.WriteFile(data, []byte("blocked"), 0600); err != nil {
					t.Fatal(err)
				}
				// Unpackaged PinPix instance name and MyGo v0.10.0 Windows user id.
				ln, err := net.ListenUnix("unix", &net.UnixAddr{Name: "mygo--1-7d3965d4d5d3.sock", Net: "unix"})
				if err != nil {
					t.Fatal(err)
				}
				defer ln.Close()
				deadline, _ := ctx.Deadline()
				if err := ln.SetDeadline(deadline); err != nil {
					t.Fatal(err)
				}
				if err := cmd.Start(); err != nil {
					t.Fatal(err)
				}
				conn, err := ln.AcceptUnix()
				if err != nil {
					cancel()
					_ = cmd.Wait()
					t.Fatal(err)
				}
				_ = conn.SetDeadline(deadline)
				var msg struct {
					Args       []string `json:"args"`
					WorkingDir string   `json:"workingDir"`
				}
				readErr := json.NewDecoder(conn).Decode(&msg)
				conn.Close()
				if err := cmd.Wait(); err != nil {
					t.Fatalf("secondary: %v", err)
				}
				if readErr != nil || !slices.Equal(msg.Args, args) || msg.WorkingDir != root {
					t.Fatalf("handoff: %+v %v", msg, readErr)
				}
				if _, err := os.Stat("mygo--1-7d3965d4d5d3.lock"); !errors.Is(err, os.ErrNotExist) {
					t.Fatalf("secondary created a lock: %v", err)
				}
			} else {
				if err := os.MkdirAll(filepath.Join(data, "settings.json"), 0700); err != nil {
					t.Fatal(err)
				}
				if out, err := cmd.CombinedOutput(); err != nil {
					t.Fatalf("migration: %s %v", out, err)
				}
				b, err := os.ReadFile(logPath)
				if err != nil || !strings.Contains(string(b), "application stopped with error") || strings.Contains(string(b), "private-fixture-marker") {
					t.Fatalf("missing or unsafe migration diagnostic: %v", err)
				}
			}
			if b, err := os.ReadFile(legacy); err != nil || string(b) != original {
				t.Fatalf("legacy settings changed: %v", err)
			}
		})
	}
}
