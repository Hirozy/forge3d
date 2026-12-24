package main

import (
	"archive/zip"
	"bytes"
	"errors"
	"fmt"
	"image"
	"image/color"
	"image/png"
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

func sampleImage(t *testing.T, red uint8) []byte {
	t.Helper()
	var out bytes.Buffer
	img := image.NewRGBA(image.Rect(0, 0, 1, 1))
	img.Set(0, 0, color.RGBA{red, 111, 55, 255})
	if err := png.Encode(&out, img); err != nil {
		t.Fatal(err)
	}
	return out.Bytes()
}

func sampleProject(t *testing.T, plates ...int) []byte {
	t.Helper()
	var out bytes.Buffer
	z := zip.NewWriter(&out)
	add := func(name string, data []byte) {
		f, err := z.Create(name)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := f.Write(data); err != nil {
			t.Fatal(err)
		}
	}
	add("3D/3dmodel.model", []byte(`<model><metadata name="Designer">Florisator</metadata><metadata name="Title">Stormbreaker</metadata><resources/></model>`))
	add("Auxiliaries/.thumbnails/thumbnail_middle.png", sampleImage(t, 200))
	add("Auxiliaries/Model Pictures/b.png", sampleImage(t, 42))
	add("Auxiliaries/Profile Pictures/b.png", sampleImage(t, 42))
	add("Auxiliaries/Model Pictures/a.png", sampleImage(t, 41))
	add("Auxiliaries/Model Pictures/readme.txt", []byte("not a picture"))
	add("Metadata/plate_no_light_1.png", sampleImage(t, 100))
	add("Metadata/plate_1_small.png", sampleImage(t, 90))
	for _, p := range plates {
		add(fmt.Sprintf("Metadata/plate_%d.png", p), sampleImage(t, uint8(p)))
	}
	if err := z.Close(); err != nil {
		t.Fatal(err)
	}
	return out.Bytes()
}

func scanPut(t *testing.T, root, name string, content []byte) {
	t.Helper()
	location := filepath.Join(root, name)
	if err := os.MkdirAll(filepath.Dir(location), 0700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(location, content, 0600); err != nil {
		t.Fatal(err)
	}
}

func inspectLibrary(t *testing.T, root string, persist bool) *Library {
	t.Helper()
	lib, err := Scan(root, persist)
	if err != nil {
		t.Fatal(err)
	}
	return lib
}

func TestScannerReadOnlyAndGrouping(t *testing.T) {
	root := t.TempDir()
	dir := "034.暴风战斧 "
	link := "https://makerworld.cn/zh/models/123?x=+ab&y=2#profileId-336"
	scanPut(t, root, "3D打印模型列表.org", []byte("| 模型序号 | 模型名字 | 模型 URL |\n|----+----+----|\n| 034 | 新名称 | "+link+" |\n"))
	content := sampleProject(t, 12, 1, 3)
	files := map[string]string{"同名+A.3MF": "original", "originals/同名+A.3MF": "original", "X2D/同名+A.3MF": "working", "working/子目录/同名+A.3MF": "working", "backup/同名+A.3MF": "other", "assets/photo.JPEG": "image", "record.Mp4": "video"}
	for file := range files {
		scanPut(t, root, dir+"/"+file, content)
	}
	for _, file := range []string{"3D打印材料/secret.3mf", "hidden/secret.3mf", dir + "/.index/cache.3mf", dir + "/~backup.3mf", dir + "/.temp.3mf"} {
		scanPut(t, root, file, content)
	}
	if err := os.Symlink(root, filepath.Join(root, dir, "link")); err != nil {
		t.Fatal(err)
	}
	lib := inspectLibrary(t, root, false)
	if lib.Indexed || len(lib.Models) != 1 {
		t.Fatal(lib)
	}
	m := &lib.Models[0]
	if m.Name != "新名称" || m.URL != link || m.Author != "Florisator" || m.Dir != dir || len(m.Files) != len(files) || m.Number != "034" || m.Revision != "missing" {
		t.Fatal(m)
	}
	for _, f := range m.Files {
		if f.Group != files[f.Path] {
			t.Fatal(f)
		}
		if f.Project() && (!slices.Equal(f.Plates, []int{1, 3, 12}) || !f.HasCover || f.Pictures != 2 || f.Title != "Stormbreaker") {
			t.Fatal(f)
		}
	}
	for _, file := range []string{".forge3d", dir + "/model.yaml"} {
		if _, err := os.Lstat(filepath.Join(root, file)); !errors.Is(err, os.ErrNotExist) {
			t.Fatalf("预览写入了 %q", file)
		}
	}
	f, err := m.Find("同名+A.3MF")
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		kind  string
		plate int
		want  uint8
	}{{"cover", 0, 200}, {"plate", 0, 1}, {"plate", 12, 12}, {"picture", 1, 41}, {"picture", 2, 42}} {
		data, mime, err := Image(root, m, f, tc.kind, tc.plate)
		if err != nil || mime != "image/png" || !bytes.Equal(data, sampleImage(t, tc.want)) {
			t.Fatalf("错误的图片 %v, %q %v", tc, mime, err)
		}
	}
	if _, _, err := Image(root, m, f, "plate", 2); err == nil {
		t.Fatal("missing plate")
	}
	for _, invalid := range []int{-1, 0, 3} {
		if _, _, err := Image(root, m, f, "picture", invalid); err == nil {
			t.Fatalf("accepted invalid picture %d", invalid)
		}
	}
}

func TestScanMetadataAndRebuild(t *testing.T) {
	root := t.TempDir()
	const model = "018.火箭/"
	scanPut(t, root, "3D打印模型列表.org", []byte("|018|清单名|[[https://example.org/path?arg#profileId-12][source]]|\n"))
	scanPut(t, root, model+"working/A.3mf", sampleProject(t, 2))
	scanPut(t, root, model+"model.yaml", []byte(`schema_version: 1
id: fixed
url: null
author: ""
tags: [玩具, PETG]
favorite: true
preferred: working/A.3mf
cover: assets/失效.png
files:
  - path: working/A.3mf
    forked_from: 原始.3mf
`))
	lib := inspectLibrary(t, root, true)
	m, err := lib.Find("018")
	if err != nil || !Indexed(root) || !lib.Indexed || m.ID != "fixed" || m.URL != "" || m.Author != "" || m.Name != "清单名" || !m.Matches("petg") || !m.Favorite || m.Files[0].ForkedFrom != "原始.3mf" || len(m.Warnings) != 1 {
		t.Fatal(lib, err)
	}
	db := filepath.Join(root, ".forge3d", indexName)
	st, err := os.Stat(db)
	if err != nil {
		t.Fatal(err)
	}
	inspectLibrary(t, root, true)
	if now, err := os.Stat(db); err != nil || !os.SameFile(st, now) {
		t.Fatal("unchanged scan rewrote database")
	}
	cache := projectCache{}
	readIndex(root, cache)
	if f := cache["018.火箭/working/A.3mf"].file; !f.HasCover || f.Pictures != 2 {
		t.Fatal(cache)
	}
	if err := os.Remove(db); err != nil {
		t.Fatal(err)
	}
	rebuilt, err := Rebuild(root)
	if err != nil || !rebuilt.Indexed || rebuilt.Models[0].Revision != m.Revision || rebuilt.Models[0].Preferred != m.Preferred || rebuilt.Models[0].Files[0].ForkedFrom != "原始.3mf" {
		t.Fatal(err, rebuilt)
	}
	scanPut(t, root, model+"model.yaml", []byte("schema_version: 2\n"))
	invalid := inspectLibrary(t, root, false).Models[0]
	if !invalid.ReadOnly || !strings.Contains(invalid.Warnings[0], "model.yaml") || len(invalid.Files) != 1 || invalid.URL != "https://example.org/path?arg#profileId-12" {
		t.Fatal(invalid)
	}
}

func TestScanExternalSaves(t *testing.T) {
	root := t.TempDir()
	const file = "001.模型/working/作品.3mf"
	scanPut(t, root, file, sampleProject(t, 1))
	inspectLibrary(t, root, false)
	scanPut(t, root, file, []byte("partial"))
	partial := inspectLibrary(t, root, false).Models[0].Files[0]
	if partial.Warning != "Updating" || partial.Pictures != 2 || !slices.Equal(partial.Plates, []int{1}) {
		t.Fatal(partial)
	}
	scanPut(t, root, "001.模型/.saving", sampleProject(t, 1, 2))
	if err := os.Rename(filepath.Join(root, "001.模型/.saving"), filepath.Join(root, file)); err != nil {
		t.Fatal(err)
	}
	current := inspectLibrary(t, root, false).Models[0]
	if len(current.Files) != 1 || current.Files[0].Warning != "" || len(current.Files[0].Plates) != 2 {
		t.Fatal(current)
	}
	scanPut(t, root, "001.模型/working/副本.3mf", sampleProject(t, 1, 2))
	next := inspectLibrary(t, root, false).Models[0]
	if len(next.Files) != 2 || next.Files[1].ForkedFrom != "" {
		t.Fatal(next)
	}
}

func TestScanConflictsAndLinks(t *testing.T) {
	root, other := t.TempDir(), t.TempDir()
	for _, dir := range []string{"001.A", "001.B", "002.C"} {
		scanPut(t, root, dir+"/model.yaml", []byte("id: same\n"))
	}
	scanPut(t, root, "003.安全/assets/cover.png", sampleImage(t, 1))
	lib := inspectLibrary(t, root, false)
	if _, err := lib.Find("001"); err == nil {
		t.Fatal("duplicate numbers accepted")
	}
	for _, m := range lib.Models[:3] {
		if !m.ReadOnly {
			t.Fatal(m)
		}
	}
	m, err := lib.Find("003")
	if err != nil {
		t.Fatal(err)
	}
	asset := filepath.Join(root, "003.安全/assets")
	if err := os.Rename(asset, filepath.Join(root, "003.安全/renamed")); err != nil {
		t.Fatal(err)
	}
	scanPut(t, other, "cover.png", sampleImage(t, 2))
	if err := os.Symlink(other, asset); err != nil {
		t.Fatal(err)
	}
	if _, _, err := Image(root, m, &m.Files[0], "asset", 0); err == nil {
		t.Fatal("escaped model through symlink")
	}
	if err := os.Symlink(other, filepath.Join(root, ".forge3d")); err != nil {
		t.Fatal(err)
	}
	if _, err := Scan(root, true); err == nil {
		t.Fatal("unsafe index path")
	}
	if _, err := os.Stat(filepath.Join(other, indexName)); !errors.Is(err, os.ErrNotExist) {
		t.Fatal("index escaped root")
	}
}
