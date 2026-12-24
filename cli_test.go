package main

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"testing"
)

func TestCLIConfigAndMetadata(t *testing.T) {
	root, _ := interfaceFixture(t)
	home := t.TempDir()
	t.Setenv("HOME", home)
	if got, err := resolveRoot(""); err != nil || got != filepath.Join(home, "Forge3D") {
		t.Fatalf("default root %q %v", got, err)
	}
	config := filepath.Join(home, ".config", "forge3d")
	if err := os.MkdirAll(config, 0700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(config, "config.yaml"), []byte("root: ~/自定义\n"), 0600); err != nil {
		t.Fatal(err)
	}
	if got, err := resolveRoot(""); err != nil || got != filepath.Join(home, "自定义") {
		t.Fatalf("config root %q %v", got, err)
	}

	call := func(args ...string) []byte {
		t.Helper()
		var result bytes.Buffer
		args = append(append([]string{"--root", root}, args...), "--json")
		if err := run(args, &result); err != nil {
			t.Fatal(err)
		}
		return result.Bytes()
	}
	call("library", "scan", "--dry-run")
	if Indexed(root) {
		t.Fatal("dry run wrote an index")
	}
	call("file", "fork", "034", "--source", "A+B.3mf", "--target", "working/副本.3mf")
	var m Model
	if err := json.Unmarshal(call("model", "get", "034"), &m); err != nil {
		t.Fatal(err)
	}
	if err := json.Unmarshal(call("model", "update", "034", "--revision", m.Revision, "--name", "别名", "--favorite", "--tags", "a, b"), &m); err != nil {
		t.Fatal(err)
	}
	if !m.Favorite || m.Name != "别名" || len(m.Tags) != 2 {
		t.Fatal(m)
	}
	if err := json.Unmarshal(call("model", "prefer", "034", "--revision", m.Revision, "--path", "working/副本.3mf"), &m); err != nil || m.Preferred != "working/副本.3mf" {
		t.Fatal(m, err)
	}
	if err := json.Unmarshal(call("model", "prefer", "034", "--revision", m.Revision, "--clear"), &m); err != nil || m.Preferred != "" {
		t.Fatal(m, err)
	}
	if err := json.Unmarshal(call("model", "update", "034", "--revision", m.Revision, "--favorite=false", "--tags", ""), &m); err != nil || m.Favorite || len(m.Tags) != 0 || m.Name != "别名" {
		t.Fatal(m, err)
	}
}

func TestServiceWorkingDirectory(t *testing.T) {
	home := t.TempDir()
	t.Setenv("HOME", home)
	t.Chdir(home)
	workspace := filepath.Join(home, "Forge3D")
	config := filepath.Join(home, ".config", "forge3d")
	actionOK(t, os.MkdirAll(config, 0700))
	actionOK(t, os.WriteFile(filepath.Join(config, "config.yaml"), []byte("root: ~/Forge3D/Models\n"), 0600))
	// A missing workspace must not be created by a read-only startup.
	actionOK(t, enterServiceDir())
	if _, err := os.Stat(workspace); !os.IsNotExist(err) {
		t.Fatalf("unexpected workspace: %v", err)
	}
	models := filepath.Join(workspace, "Models")
	actionOK(t, os.MkdirAll(models, 0700))
	root, err := resolveRoot("")
	actionOK(t, err)
	actionOK(t, enterServiceDir())
	cwd, err := os.Stat(".")
	actionOK(t, err)
	want, err := os.Stat(workspace)
	actionOK(t, err)
	if !os.SameFile(cwd, want) || root != models {
		t.Fatalf("expected working directory %s and library %s, got library %s", workspace, models, root)
	}
}
