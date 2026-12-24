package main

import (
	"archive/zip"
	"crypto/rand"
	"errors"
	"fmt"
	"maps"
	"os"
	"path/filepath"
	"slices"
	"strconv"
	"strings"

	"gopkg.in/yaml.v3"
)

func importSource(dir *os.Root, path string) error {
	name := filepath.Base(path)
	if !actionPath(name) || !strings.EqualFold(filepath.Ext(name), ".3mf") {
		return fail("INVALID_PATH", "Choose an original 3MF file. %s", "请选择 3MF 原件 %s", name)
	}
	st, err := os.Lstat(path)
	if err != nil {
		return err
	}
	if !st.Mode().IsRegular() {
		return fail("INVALID_PATH", "The original must be a regular file. %s", "原件必须是普通文件 %s", name)
	}
	f, err := os.Open(path)
	if err != nil {
		return err
	}
	defer f.Close()
	archive, err := zip.NewReader(f, st.Size())
	if err != nil {
		return fail("INVALID_FILE", "Could not read %s. Check that the 3MF download is complete.", "无法读取 3MF 文件 %s，请确认下载已完成", name)
	}
	if !slices.ContainsFunc(archive.File, func(entry *zip.File) bool {
		return strings.EqualFold(filepath.Ext(entry.Name), ".model")
	}) {
		return fail("INVALID_FILE", "The file %s contains no 3MF model data.", "文件 %s 缺少 3MF 模型数据", name)
	}
	err = copyChecked(f, dir, name, func() (os.FileInfo, error) { return os.Lstat(path) })
	if errors.Is(err, os.ErrExist) {
		return fail("TARGET_EXISTS", "An original named %s already exists.", "存在同名原件 %s", name)
	}
	return err
}

func nextNumber(lib *Library) (string, error) {
	var highest uint64
	for _, m := range lib.Models {
		prefix, _, _ := strings.Cut(m.Dir, ".")
		for _, s := range []string{prefix, m.Number} {
			i, err := strconv.ParseUint(s, 10, 63)
			if err != nil {
				return "", fail("INVALID_METADATA", "Could not assign a model number. Check %s.", "无法分配编号，请检查 %s", m.Dir)
			}
			highest = max(highest, i)
		}
	}
	return fmt.Sprintf("%03d", highest+1), nil
}

func ImportModel(root, name, link string, paths []string) (*Model, error) {
	name = strings.TrimSpace(name)
	if strings.Contains(name, "/") || !actionPath(name) || len(paths) == 0 {
		return nil, fail("INVALID_ARGUMENT", "Enter a valid model name and select at least one original 3MF file.", "请填写有效的模型名称并选择至少一个 3MF 原件")
	}
	if err := checkModelURL(link); err != nil {
		return nil, err
	}
	library, err := os.OpenRoot(root)
	if err != nil {
		return nil, err
	}
	defer library.Close()
	// Build the complete model in a private hidden directory. A failed
	// upload never exposes a partial model or consumes a sequence number.
	stage := ".forge3d-import-" + rand.Text()
	if err := library.Mkdir(stage, 0700); err != nil {
		return nil, err
	}
	defer library.RemoveAll(stage)
	dir, err := library.OpenRoot(stage)
	if err != nil {
		return nil, err
	}
	defer dir.Close()
	if err := dir.Mkdir("originals", 0755); err != nil {
		return nil, err
	}
	originals, err := dir.OpenRoot("originals")
	if err != nil {
		return nil, err
	}
	defer originals.Close()
	for _, path := range paths {
		if err := importSource(originals, path); err != nil {
			return nil, err
		}
	}
	lock, err := lockLibrary(root)
	if err != nil {
		return nil, err
	}
	defer lock.Close()
	lib, err := Scan(root, false)
	if err != nil {
		return nil, err
	}
	number, err := nextNumber(lib)
	if err != nil {
		return nil, err
	}
	m := Model{Dir: number + "." + name, Number: number, Revision: YAMLRevision(nil)}
	doc := &yaml.Node{Kind: yaml.MappingNode}
	setField(doc, "name", name)
	setField(doc, "url", link)
	if err := writeDocument(dir, &m, doc); err != nil {
		return nil, err
	}
	if _, err := library.Lstat(m.Dir); err == nil {
		return nil, fail("TARGET_EXISTS", "A folder already exists at %s.", "目录已存在 %s", m.Dir)
	} else if !errors.Is(err, os.ErrNotExist) {
		return nil, err
	}
	if err := library.Rename(stage, m.Dir); err != nil {
		return nil, err
	}
	return refreshModel(root, number)
}

func ImportOrg(root string, dryRun bool) (*OrgReport, error) {
	if !dryRun {
		lock, err := lockLibrary(root)
		if err != nil {
			return nil, err
		}
		defer lock.Close()
	}
	rows, err := ReadOrg(root)
	if err != nil {
		return nil, err
	}
	lib, err := Scan(root, false)
	if err != nil {
		return nil, err
	}
	report := &OrgReport{Added: []string{}, Skipped: []string{}, Conflicts: []string{}}
	for _, number := range slices.Sorted(maps.Keys(rows)) {
		row := rows[number]
		m, err := lib.Find(number)
		var lookupErr *AppError
		switch {
		case row.Conflict:
			report.Conflicts = append(report.Conflicts, number)
		case errors.As(err, &lookupErr) && lookupErr.Code == "NOT_FOUND":
			report.Skipped = append(report.Skipped, number)
		case err != nil || m.ReadOnly:
			report.Conflicts = append(report.Conflicts, number)
		default:
			changed, err := applyOrg(root, m, row, dryRun)
			switch {
			case err != nil:
				report.Conflicts = append(report.Conflicts, number)
			case changed:
				report.Added = append(report.Added, number)
			default:
				report.Skipped = append(report.Skipped, number)
			}
		}
	}
	if !dryRun && len(report.Added) > 0 {
		if _, err := Scan(root, Indexed(root)); err != nil {
			return report, fail("REFRESH_FAILED", "The Org list was merged. Refresh the index. %v", "清单已合并，索引待刷新。%v", err)
		}
	}
	return report, nil
}

func applyOrg(root string, m *Model, row OrgEntry, dryRun bool) (bool, error) {
	dir, err := modelDir(root, m)
	if err != nil {
		return false, err
	}
	defer dir.Close()
	doc, err := readDocument(dir, m)
	if err != nil {
		return false, err
	}
	changed := false
	if row.Name != "" && field(doc, "name") == nil {
		setField(doc, "name", row.Name)
		changed = true
	}
	if row.URL != "" && field(doc, "url") == nil {
		if err := checkModelURL(row.URL); err != nil {
			return false, err
		}
		setField(doc, "url", row.URL)
		changed = true
	}
	if changed && !dryRun {
		if err := writeDocument(dir, m, doc); err != nil {
			return false, err
		}
	}
	return changed, nil
}
