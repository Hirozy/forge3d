package main

import (
	"errors"
	"fmt"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"strings"
	"syscall"
)

func actionModel(root, number string) (*Model, *os.Root, error) {
	lib, err := Scan(root, false)
	if err != nil {
		return nil, nil, err
	}
	m, err := lib.Find(number)
	if err != nil {
		return nil, nil, err
	}
	dir, err := modelDir(root, m)
	return m, dir, err
}

func modelDir(root string, m *Model) (*os.Root, error) {
	lib, err := os.OpenRoot(root)
	if err != nil {
		return nil, err
	}
	defer lib.Close()
	st, err := lib.Lstat(m.Dir)
	if err != nil || !st.IsDir() || filepath.Base(m.Dir) != m.Dir {
		return nil, fail("INVALID_PATH", "模型目录无效 %s", m.Dir)
	}
	return lib.OpenRoot(m.Dir)
}

func refreshModel(root, number string) (*Model, error) {
	lib, err := Scan(root, Indexed(root))
	if err == nil {
		m, findErr := lib.Find(number)
		if findErr == nil {
			m.Warnings = append(m.Warnings, lib.Warnings...)
		}
		return m, findErr
	}
	// A database failure must not make a committed change look retryable.
	retry, readErr := Scan(root, false)
	if readErr != nil {
		return nil, fail("REFRESH_FAILED", "已保存，重新加载失败，请刷新。%v", readErr)
	}
	m, readErr := retry.Find(number)
	if readErr != nil {
		return nil, readErr
	}
	m.Warnings = append(m.Warnings, "已保存，索引待刷新。"+err.Error())
	return m, nil
}

func actionPath(path string) bool {
	if !fs.ValidPath(path) || strings.ContainsAny(path, "\\\x00\r\n") {
		return false
	}
	for _, part := range strings.Split(path, "/") {
		if strings.HasPrefix(part, ".") || strings.HasPrefix(part, "~") || strings.TrimSpace(part) == "" {
			return false
		}
	}
	return true
}

// Lstat each component before descending, including existing work directories.
// os.Root also enforces containment if a directory is moved during a copy.
func actionDir(dir *os.Root, sub string, create bool) error {
	if sub == "." {
		return nil
	}
	path := ""
	for _, part := range strings.Split(sub, "/") {
		path = filepath.Join(path, part)
		st, err := dir.Lstat(path)
		if errors.Is(err, os.ErrNotExist) && create {
			if err := dir.Mkdir(path, 0755); err != nil && !errors.Is(err, os.ErrExist) {
				return err
			}
			st, err = dir.Lstat(path)
		}
		if err != nil || !st.IsDir() {
			return fail("INVALID_PATH", "目录不可用或为符号链接 %s", path)
		}
	}
	return nil
}

func actionFile(dir *os.Root, m *Model, path string) (*File, error) {
	if !actionPath(path) {
		return nil, fail("INVALID_PATH", "请使用模型内的相对文件路径")
	}
	if err := actionDir(dir, filepath.Dir(path), false); err != nil {
		return nil, err
	}
	st, err := dir.Lstat(path)
	if err != nil {
		return nil, fail("NOT_FOUND", "找不到文件 %s", path)
	}
	if !st.Mode().IsRegular() {
		return nil, fail("INVALID_PATH", "只允许普通文件 %s", path)
	}
	return m.Find(path)
}

func targetConflict(dest *os.Root, path string) *AppError {
	e := fail("TARGET_EXISTS", "文件已存在 %s", path)
	name := filepath.Base(path)
	stem := strings.TrimSuffix(name, filepath.Ext(name))
	for n := 2; n <= 10000; n++ {
		suggestion := fmt.Sprintf("%s (%d).3mf", stem, n)
		if _, err := dest.Lstat(suggestion); err != nil {
			if errors.Is(err, os.ErrNotExist) {
				e.Suggestion = filepath.Join(filepath.Dir(path), suggestion)
			}
			break
		}
	}
	return e
}

func copyChecked(src *os.File, dest *os.Root, name string, check func() (os.FileInfo, error)) error {
	before, err := src.Stat()
	if err != nil {
		return err
	}
	if !before.Mode().IsRegular() {
		return fail("INVALID_PATH", "来源必须为普通文件")
	}
	return publish(dest, name, src, false, func() error {
		now, err := check()
		if err != nil || !os.SameFile(before, now) || before.Size() != now.Size() || !before.ModTime().Equal(now.ModTime()) {
			return fail("SOURCE_CHANGED", "复制期间原文件发生了变化，请保存后重试")
		}
		return nil
	})
}

func Fork(root, number string, r ForkRequest) (*ForkResult, error) {
	if r.After == "" {
		r.After = "none"
	}
	if r.After != "none" && r.After != "open" && r.After != "reveal" {
		return nil, fail("INVALID_ACTION", "请选择 open、reveal 或 none")
	}
	if !actionPath(r.Target) || (!strings.HasPrefix(r.Target, "working/") && !strings.HasPrefix(r.Target, "X2D/")) || !strings.EqualFold(filepath.Ext(r.Target), ".3mf") || r.Source == r.Target {
		return nil, fail("INVALID_PATH", "请在 working/ 或 X2D/ 中指定不同的 3MF 文件")
	}
	res, err := commitFork(root, number, r)
	if err != nil {
		return nil, err
	}
	if r.After != "none" {
		if err := Launch(root, number, r.Target, r.After); err != nil {
			res.AfterStatus = "failed"
			res.Warnings = append(res.Warnings, "副本已创建。"+err.Error())
		}
	}
	return res, nil
}

func commitFork(root, number string, r ForkRequest) (*ForkResult, error) {
	lock, err := lockLibrary(root)
	if err != nil {
		return nil, err
	}
	defer lock.Close()
	m, dir, err := actionModel(root, number)
	if err != nil {
		return nil, err
	}
	defer dir.Close()
	if m.ReadOnly {
		return nil, fail("METADATA_CONFLICT", "%s/model.yaml 存在错误或标识冲突，请修复后重试", m.Dir)
	}
	f, err := actionFile(dir, m, r.Source)
	if err != nil {
		return nil, err
	}
	if !f.Project() {
		return nil, fail("INVALID_PATH", "请选择一个 3MF 工程")
	}
	src, err := dir.Open(r.Source)
	if err != nil {
		return nil, err
	}
	defer src.Close()
	sub := filepath.Dir(r.Target)
	if err := actionDir(dir, sub, true); err != nil {
		return nil, err
	}
	dest, err := dir.OpenRoot(sub)
	if err != nil {
		return nil, err
	}
	defer dest.Close()
	name := filepath.Base(r.Target)
	if _, err := dest.Lstat(name); err == nil {
		return nil, targetConflict(dest, r.Target)
	} else if !errors.Is(err, os.ErrNotExist) {
		return nil, err
	}
	err = copyChecked(src, dest, name, func() (os.FileInfo, error) { return dir.Lstat(r.Source) })
	if errors.Is(err, os.ErrExist) {
		return nil, targetConflict(dest, r.Target)
	}
	if err != nil {
		return nil, err
	}
	res := &ForkResult{Created: true, Path: r.Target, ForkedFrom: r.Source, AfterStatus: r.After}
	if err := recordFork(dir, m, r); err != nil {
		res.Warnings = append(res.Warnings, "副本已创建，未能保存来源。"+err.Error())
	}
	if updated, err := Scan(root, Indexed(root)); err != nil {
		res.Warnings = append(res.Warnings, "副本已创建，索引待刷新。"+err.Error())
	} else {
		res.Warnings = append(res.Warnings, updated.Warnings...)
	}
	return res, nil
}

// The system adapter is replaced in tests. Never interpolate paths in a shell.
var launchMac = func(args ...string) error {
	return exec.Command("/usr/bin/open", args...).Run()
}

func Launch(root, number, path, action string) error {
	if action != "open" && action != "reveal" {
		return fail("INVALID_ACTION", "请选择 open 或 reveal")
	}
	m, dir, err := actionModel(root, number)
	if err != nil {
		return err
	}
	defer dir.Close()
	preferred := action == "open" && path == ""
	if preferred {
		path = m.Preferred
	}
	if path != "" || preferred {
		f, err := actionFile(dir, m, path)
		if preferred && (err != nil || f.Group != "working") {
			return fail("NO_PREFERRED_FILE", "请先选择一个有效的推荐工作文件")
		}
		if err != nil {
			return err
		}
		if action == "open" {
			if f.Group != "working" {
				return fail("INVALID_PATH", "只能编辑工作文件，请先创建副本")
			}
			// A manually created hardlink must not permit edits to an original.
			st, err := dir.Lstat(path)
			if err != nil {
				return err
			}
			if s, ok := st.Sys().(*syscall.Stat_t); ok && s.Nlink > 1 {
				return fail("INVALID_PATH", "文件有硬链接，请先创建独立副本")
			}
		}
	}
	full, err := filepath.Abs(filepath.Join(root, m.Dir, path))
	if err != nil {
		return err
	}
	switch {
	case action == "open":
		err = launchMac("-a", "BambuStudio", full)
	case path != "":
		err = launchMac("-R", full)
	default:
		err = launchMac(full)
	}
	if err != nil {
		if action == "open" {
			return fail("LAUNCH_FAILED", "无法启动 Bambu Studio，请确认已安装应用。%v", err)
		}
		return fail("LAUNCH_FAILED", "无法在 Finder 中显示。%v", err)
	}
	return nil
}
