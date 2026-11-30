package main

import (
	"fmt"
	"log/slog"
	"os"
	"path/filepath"
	"runtime"
	"time"

	"github.com/egoist/mygo"

	"pinpix/internal/app"
	"pinpix/internal/logging"
	"pinpix/internal/storage"
	_ "pinpix/locales"
)

func main() {
	if err := run(); err != nil {
		// run logs errors while the file is open; stderr is a last resort for
		// failures that happen before logging could be initialized.
		fmt.Fprintln(os.Stderr, "PinPix:", err)
		os.Exit(1)
	}
}

func run() (err error) {
	// Take the lock before opening shared log files or migrating data. Run
	// checks it again for callers that construct App directly (it is idempotent).
	mygo.App.SetName("PinPix")
	if os.Getenv("MYGO_GENERATE") != "" {
		return mygo.App.Run() // client generation must not migrate real user data
	}
	if !mygo.App.RequestSingleInstanceLock() {
		return nil
	}
	paths, err := storage.Initialize()
	if err != nil {
		return err
	}
	closeLog, err := logging.Initialize(paths.Logs())
	if err != nil {
		return err
	}
	defer closeLog()
	defer func() {
		if err != nil {
			slog.Error("application stopped with error", "error", err)
		}
	}()
	slog.Info("application starting", "pid", os.Getpid(), "os", runtime.GOOS,
		"arch", runtime.GOARCH, "go", runtime.Version(), "data_dir", paths.Root)
	if paths.FallbackReason != nil {
		slog.Warn("installation directory is not writable; using user data directory",
			"data_dir", paths.Root, "error", paths.FallbackReason)
	}
	if err := storage.MigrateLegacy(paths); err != nil {
		return err // do not silently replace a user's old settings with defaults
	}
	storage.CleanupUpdates(paths.Updates(), time.Now())
	storage.CleanupUpdates(filepath.Join(os.TempDir(), "PinPix-Updates"), time.Now())

	for name, path := range map[mygo.PathName]string{
		mygo.PathUserData: paths.Root,
		mygo.PathCache:    paths.Cache(),
		mygo.PathLogs:     paths.Logs(),
		mygo.PathTemp:     paths.Temp(),
	} {
		if err := os.MkdirAll(path, 0o700); err != nil {
			return err
		}
		mygo.App.SetPath(name, path)
	}
	err = app.New().Run()
	if err == nil {
		slog.Info("application stopped")
	}
	return err
}
