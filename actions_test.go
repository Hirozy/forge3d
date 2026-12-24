package main

import (
	"archive/zip"
	"bytes"
	"errors"
	"io"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

func actionOK(t *testing.T, err error) {
	t.Helper()
	if err != nil {
		t.Fatal(err)
	}
}

func wantActionError(t *testing.T, err error, code string) *AppError {
	t.Helper()
	var got *AppError
	if !errors.As(err, &got) || got.Code != code {
		t.Fatalf("want %s, got %v", code, err)
	}
	return got
}

func actionFixture(t *testing.T) (string, string, string) {
	t.Helper()
	root := t.TempDir()
	dir := filepath.Join(root, "034.暴风战斧 ")
	actionOK(t, os.Mkdir(dir, 0755))
	name := "Stormbreaker + V2.3MF"
	var content bytes.Buffer
	z := zip.NewWriter(&content)
	w, err := z.Create("3D/3dmodel.model")
	actionOK(t, err)
	_, err = io.WriteString(w, "<model><resources/></model>")
	actionOK(t, err)
	actionOK(t, z.Close())
	actionOK(t, os.WriteFile(filepath.Join(dir, name), content.Bytes(), 0644))
	return root, dir, name
}

func actionRead(t *testing.T, path string) string {
	t.Helper()
	b, err := os.ReadFile(path)
	actionOK(t, err)
	return string(b)
}

func actionGet(t *testing.T, root, number string) *Model {
	t.Helper()
	lib, err := Scan(root, false)
	actionOK(t, err)
	m, err := lib.Find(number)
	actionOK(t, err)
	return m
}

func TestActionWorkflow(t *testing.T) {
	root, dir, name := actionFixture(t)
	launch := launchMac
	t.Cleanup(func() { launchMac = launch })
	var calls [][]string
	launchMac = func(args ...string) error { calls = append(calls, args); return nil }
	wantActionError(t, Launch(root, "034", name, "open"), "INVALID_PATH")
	wantActionError(t, Launch(root, "034", "", "open"), "NO_PREFERRED_FILE")
	r := ForkRequest{Source: name, Target: "working/50% 圆钝 + PETG.3mf", After: "reveal"}
	before := actionRead(t, filepath.Join(dir, name))
	res, err := Fork(root, "034", r)
	actionOK(t, err)
	target := filepath.Join(dir, r.Target)
	if !res.Created || res.Path != r.Target || res.ForkedFrom != name || res.AfterStatus != "reveal" || len(res.Warnings) > 0 {
		t.Fatalf("unexpected result %+v", res)
	}
	if len(calls) != 1 || !slices.Equal(calls[0], []string{"-R", target}) {
		t.Fatalf("Finder %v", calls)
	}
	if actionRead(t, target) != before {
		t.Fatal("copy has different content")
	}
	m := actionGet(t, root, "034")
	f, err := m.Find(r.Target)
	actionOK(t, err)
	if f.ForkedFrom != name || m.Preferred != "" || m.Revision == "missing" || strings.HasPrefix(m.ID, "dir:") || Indexed(root) {
		t.Fatalf("unexpected model %+v", m)
	}
	_, err = Update(root, "034", Patch{Revision: m.Revision, Preferred: &name})
	wantActionError(t, err, "INVALID_PATH")
	_, err = Update(root, "034", Patch{Revision: m.Revision, Preferred: &r.Target})
	actionOK(t, err)
	actionOK(t, Launch(root, "034", "", "open"))
	if len(calls) != 2 || !slices.Equal(calls[1], []string{"-a", "BambuStudio", target}) {
		t.Fatalf("open %v", calls)
	}
	_, err = Update(root, "034", Patch{Revision: m.Revision, Name: &name})
	wantActionError(t, err, "METADATA_CONFLICT")
	_, err = Fork(root, "034", ForkRequest{Source: r.Target, Target: "X2D/配色试验.3mf"})
	actionOK(t, err)
	if len(calls) != 2 {
		t.Fatal("unexpected GUI invocation")
	}
	m = actionGet(t, root, "034")
	f, err = m.Find("X2D/配色试验.3mf")
	actionOK(t, err)
	if f.ForkedFrom != r.Target || m.Preferred != r.Target {
		t.Fatalf("metadata changed %+v", m)
	}
	actionOK(t, os.WriteFile(target, []byte("edited"), 0600))
	if actionRead(t, filepath.Join(dir, name)) != before || actionRead(t, filepath.Join(dir, f.Path)) != before {
		t.Fatal("linked work files")
	}
	actionOK(t, os.Rename(target, filepath.Join(dir, "working/另存.3mf")))
	wantActionError(t, Launch(root, "034", "", "open"), "NO_PREFERRED_FILE")
	actionOK(t, Launch(root, "034", "", "reveal"))
	if !slices.Equal(calls[2], []string{dir}) {
		t.Fatalf("reveal model %v", calls)
	}
}

func TestActionFailureAfterPublish(t *testing.T) {
	root, dir, name := actionFixture(t)
	launch := launchMac
	t.Cleanup(func() { launchMac = launch })
	launchMac = func(args ...string) error { return errors.New("unavailable") }
	r := ForkRequest{Source: name, Target: "working/副本.3mf", After: "open"}
	res, err := Fork(root, "034", r)
	actionOK(t, err)
	if !res.Created || res.AfterStatus != "failed" || len(res.Warnings) != 1 || res.Path != r.Target || actionRead(t, filepath.Join(dir, res.Path)) == "" {
		t.Fatalf("%+v", res)
	}
	_, err = Fork(root, "034", r)
	conflict := wantActionError(t, err, "TARGET_EXISTS")
	if conflict.Suggestion != "working/副本 (2).3mf" {
		t.Fatal(conflict)
	}
}

func TestActionConfinement(t *testing.T) {
	root, dir, name := actionFixture(t)
	external := t.TempDir()
	actionOK(t, os.Symlink(external, filepath.Join(dir, "X2D")))
	actionOK(t, os.Symlink(name, filepath.Join(dir, "alias.3mf")))
	for _, path := range []string{"foo.3mf", "originals/test.3mf", "/tmp/blocked.3mf", "working/../a.3mf", "working/a.txt", "X2D/escape.3mf", "working/.hidden.3mf", "working//a.3mf", name} {
		_, err := Fork(root, "034", ForkRequest{Source: name, Target: path})
		wantActionError(t, err, "INVALID_PATH")
	}
	_, err := Fork(root, "034", ForkRequest{Source: "alias.3mf", Target: "working/a.3mf"})
	wantActionError(t, err, "INVALID_PATH")
	files, err := os.ReadDir(external)
	actionOK(t, err)
	if len(files) > 0 {
		t.Fatal("escaped model root")
	}
	if _, err := os.Stat(filepath.Join(dir, "model.yaml")); !errors.Is(err, os.ErrNotExist) {
		t.Fatal("wrote metadata on failure")
	}
	actionOK(t, os.Mkdir(filepath.Join(dir, "working"), 0755))
	actionOK(t, os.Link(filepath.Join(dir, name), filepath.Join(dir, "working/linked.3mf")))
	wantActionError(t, Launch(root, "034", "working/linked.3mf", "open"), "INVALID_PATH")
}

func TestActionConcurrent(t *testing.T) {
	root, dir, name := actionFixture(t)
	_, err := Scan(root, true)
	actionOK(t, err)
	r := ForkRequest{Source: name, Target: "working/test.3mf"}
	run := func() error { _, err := Fork(root, "034", r); return err }
	results := make(chan error, 2)
	go func() { results <- run() }()
	go func() { results <- run() }()
	first, second := <-results, <-results
	if second == nil {
		first, second = second, first
	}
	actionOK(t, first)
	wantActionError(t, second, "TARGET_EXISTS")
	if b := actionRead(t, filepath.Join(dir, "model.yaml")); strings.Count(b, "forked_from") != 1 {
		t.Fatal(b)
	}
	expected := actionRead(t, filepath.Join(dir, name))
	if actionRead(t, filepath.Join(dir, r.Target)) != expected {
		t.Fatal("corrupt copy")
	}
}

func TestActionFailedCopy(t *testing.T) {
	_, dir, name := actionFixture(t)
	src, err := os.Open(filepath.Join(dir, name))
	actionOK(t, err)
	defer src.Close()
	out, err := os.OpenRoot(t.TempDir())
	actionOK(t, err)
	defer out.Close()
	err = copyChecked(src, out, name, func() (os.FileInfo, error) { return nil, os.ErrNotExist })
	wantActionError(t, err, "SOURCE_CHANGED")
	entries, err := os.ReadDir(out.Name())
	actionOK(t, err)
	if len(entries) != 0 {
		t.Fatalf("invalid copy residue %v", entries)
	}
}

func TestActionReadOnly(t *testing.T) {
	if os.Geteuid() == 0 {
		t.Skip("requires ordinary file permissions")
	}
	root, dir, name := actionFixture(t)
	work := filepath.Join(dir, "working")
	actionOK(t, os.Mkdir(work, 0555))
	defer os.Chmod(work, 0755)
	r := ForkRequest{Source: name, Target: "working/copy.3mf"}
	if _, err := Fork(root, "034", r); !errors.Is(err, os.ErrPermission) {
		t.Fatalf("expected permission error, got %v", err)
	}
	if _, err := os.Stat(filepath.Join(dir, "model.yaml")); !errors.Is(err, os.ErrNotExist) {
		t.Fatal("wrote metadata for failed copy")
	}
	// A writable working directory can still accept a complete copy when
	// the parent model directory cannot store its origin record.
	actionOK(t, os.Chmod(work, 0755))
	actionOK(t, os.Chmod(dir, 0555))
	defer os.Chmod(dir, 0755)
	res, err := Fork(root, "034", r)
	actionOK(t, err)
	if !res.Created || res.Path != r.Target || len(res.Warnings) != 1 || !strings.Contains(res.Warnings[0], "source") {
		t.Fatalf("partial success missing %+v", res)
	}
	if actionRead(t, filepath.Join(dir, name)) != actionRead(t, filepath.Join(dir, r.Target)) {
		t.Fatal("work copy corrupted")
	}
}
