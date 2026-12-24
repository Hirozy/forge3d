package main

import (
	"os"
	"path/filepath"
	"slices"
	"strings"
	"testing"
)

func TestActionMergeAndOrg(t *testing.T) {
	root, dir, source := actionFixture(t)
	metadata := filepath.Join(dir, "model.yaml")
	const before = "# 保留备注\nname: 自定名称\nfavorite: true\ncustom: [one, two]\n"
	actionOK(t, os.WriteFile(metadata, []byte(before), 0600))
	const link = "https://example.org/source?q=one+two#profileId-3"
	const table = "| 034 | 清单名 | " + link + " |\n| 035 | 不在目录 |  |\n| 036 | 重复 |  |\n| 036 | 重复 2 |  |\n"
	org := filepath.Join(root, "3D打印模型列表.org")
	actionOK(t, os.WriteFile(org, []byte(table), 0644))
	for _, preview := range []bool{true, false} {
		report, err := ImportOrg(root, preview)
		actionOK(t, err)
		if !slices.Equal(report.Added, []string{"034"}) || !slices.Equal(report.Skipped, []string{"035"}) || !slices.Equal(report.Conflicts, []string{"036"}) {
			t.Fatal(report)
		}
		if preview && actionRead(t, metadata) != before {
			t.Fatal("dry-run modified metadata")
		}
	}
	report, err := ImportOrg(root, false)
	actionOK(t, err)
	if len(report.Added) != 0 || actionRead(t, org) != table {
		t.Fatal(report)
	}
	if got := actionRead(t, metadata); !strings.Contains(got, link) || !strings.Contains(got, "自定名称") || !strings.Contains(got, "custom: [one, two]") || !strings.Contains(got, "# 保留备注") {
		t.Fatal(got)
	}
	m := actionGet(t, root, "034")
	tags := []string{"影视道具", "PLA"}
	empty := ""
	updated, err := Update(root, m.Number, Patch{Revision: m.Revision, URL: &empty, Tags: &tags, Cover: &source})
	actionOK(t, err)
	if updated.ID != m.ID || updated.URL != "" || !slices.Equal(updated.Tags, tags) || !updated.Favorite || updated.Cover != source {
		t.Fatalf("%+v", updated)
	}
	report, err = ImportOrg(root, false)
	actionOK(t, err)
	if len(report.Added) != 0 {
		t.Fatal("re-import filled manually cleared URL")
	}
	const invalid = "schema_version: 9999\n"
	actionOK(t, os.WriteFile(metadata, []byte(invalid), 0600))
	_, err = Update(root, m.Number, Patch{Revision: YAMLRevision([]byte(invalid)), Favorite: &m.Favorite})
	wantActionError(t, err, "METADATA_CONFLICT")
	if actionRead(t, metadata) != invalid {
		t.Fatal("overwrote unsupported YAML")
	}
}

func TestActionImport(t *testing.T) {
	root, dir, source := actionFixture(t)
	path := filepath.Join(dir, source)
	content := actionRead(t, path)
	_, err := ImportModel(root, "测试", "", []string{path, path})
	wantActionError(t, err, "TARGET_EXISTS")
	files, err := os.ReadDir(root)
	actionOK(t, err)
	if len(files) != 1 {
		t.Fatal("failed import left partial files")
	}
	results := make(chan error, 2)
	for range 2 {
		go func() {
			_, err := ImportModel(root, "测试", "https://example.org/", []string{path})
			results <- err
		}()
	}
	actionOK(t, <-results)
	actionOK(t, <-results)
	for _, number := range []string{"035", "036"} {
		m := actionGet(t, root, number)
		if m.Dir != number+".测试" || m.Name != "测试" || len(m.Files) != 1 || m.Files[0].Path != "originals/"+source || m.Files[0].Group != "original" || m.URL != "https://example.org/" {
			t.Fatalf("%+v", m)
		}
		if actionRead(t, filepath.Join(root, m.Dir, m.Files[0].Path)) != content || actionRead(t, path) != content {
			t.Fatal("original not preserved")
		}
	}
	if Indexed(root) {
		t.Fatal("unexpected index")
	}
}
