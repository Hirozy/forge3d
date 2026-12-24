package main

import (
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"regexp"
	"slices"
	"strings"
	"sync"
	"time"
)

var modelDirPattern = regexp.MustCompile(`^([0-9]{3,})\.(.+)$`)

func fileGroup(name string) string {
	switch strings.ToLower(path.Ext(name)) {
	case ".3mf":
		dir, _, nested := strings.Cut(name, "/")
		switch {
		case !nested, strings.EqualFold(dir, "originals"):
			return "original"
		case strings.EqualFold(dir, "working"), strings.EqualFold(dir, "X2D"):
			return "working"
		default:
			return "other"
		}
	case ".jpg", ".jpeg", ".png", ".gif", ".webp", ".bmp":
		return "image"
	case ".mp4", ".mov", ".m4v", ".webm":
		return "video"
	}
	return ""
}

// Only one active library. The cache holds immutable header data, never
// authoritative user fields or open archive handles.
type projectCacheEntry struct {
	file     File
	stat     fs.FileInfo
	failedAt time.Time
}

type projectCache map[string]projectCacheEntry

var scannerState struct {
	sync.Mutex
	root     string
	projects projectCache
}

func (cache projectCache) inspect(dir *os.Root, model string, f *File, st fs.FileInfo) {
	key := path.Join(model, f.Path)
	last, ok := cache[key]
	if ok {
		f.Title, f.Author = last.file.Title, last.file.Author
		f.Pictures = last.file.Pictures
		f.HasCover, f.Plates = last.file.HasCover, slices.Clone(last.file.Plates)
		if last.failedAt.IsZero() && last.file.Size == f.Size && last.file.Modified.Equal(f.Modified) && (last.stat == nil || os.SameFile(last.stat, st)) {
			last.stat = st
			cache[key] = last
			return
		}
	}
	var info projectInfo
	src, err := dir.Open(f.Path)
	if err == nil {
		defer src.Close()
		info, err = readProject(src, f.Size)
		current, checkErr := dir.Lstat(f.Path)
		if checkErr != nil || !os.SameFile(st, current) || current.Size() != st.Size() || !current.ModTime().Equal(st.ModTime()) {
			err = fail("IO_ERROR", "The file is being written.", "文件正在写入")
		}
	}
	if err != nil {
		if last.failedAt.IsZero() {
			last.failedAt = time.Now()
		}
		if time.Since(last.failedAt) < 4*time.Second && (last.file.Path != "" || time.Since(st.ModTime()) < 4*time.Second) {
			f.Warning, f.zhWarning = "Updating", "正在更新"
		} else {
			f.Warning, f.zhWarning = messages("Could not read file. %v", "读取失败，%v", err)
		}
		cache[key] = last
		return
	}
	f.Title, f.Author = info.title, info.author
	f.Pictures = info.pictures
	f.HasCover, f.Plates = info.hasCover, info.plates
	entry := projectCacheEntry{file: *f, stat: st}
	entry.file.Plates = slices.Clone(f.Plates)
	cache[key] = entry
}

func loadModel(dir *os.Root, m *Model, org map[string]OrgEntry, cache projectCache) bool {
	data, err := metadataBytes(dir, "model.yaml", 1<<20)
	m.Revision = YAMLRevision(data)
	meta, fields, parseErr := parseModelMetadata(data)
	if err == nil {
		err = parseErr
	}
	if err != nil {
		m.ReadOnly = true
		m.warn("Could not read %s/model.yaml. %v", "%s/model.yaml 无法读取，%v", m.Dir, err)
		meta, fields = modelMetadata{}, nil
	}
	if meta.Number != "" {
		m.Number = meta.Number
	}
	if meta.ID != "" {
		m.ID = meta.ID
	}
	if entry, found := org[m.Number]; found {
		if entry.Conflict {
			m.warn("Duplicate model number %s in the Org list. Ignored these entries.", "Org 中编号 %s 重复，已忽略清单内容", m.Number)
		} else {
			if entry.Name != "" {
				m.Name = entry.Name
			}
			m.URL = entry.URL
		}
	}
	if fields["name"] {
		m.Name = meta.Name
	}
	if fields["url"] {
		m.URL = meta.URL
	}
	m.Author, m.Category, m.Notes = meta.Author, meta.Category, meta.Notes
	m.Tags, m.Favorite = meta.Tags, meta.Favorite
	if m.Tags == nil {
		m.Tags = []string{}
	}
	m.Cover, m.Preferred = meta.Cover, meta.Preferred
	sources := map[string]string{}
	for _, entry := range meta.Files {
		sources[entry.Path] = entry.ForkedFrom
	}
	complete := true
	warn := func(rel string, err error) {
		m.warn("Could not access %s. %v", "%s 无法访问，%v", path.Join(m.Dir, rel), err)
		complete = false
	}
	// WalkDir does not follow links. Keep both same-name and byte-identical
	// projects: paths, not content hashes, are their identities.
	err = fs.WalkDir(dir.FS(), ".", func(rel string, d fs.DirEntry, walkErr error) error {
		if walkErr != nil {
			warn(rel, walkErr)
			return nil
		}
		if rel == "." {
			return nil
		}
		if strings.HasPrefix(d.Name(), ".") || strings.HasPrefix(d.Name(), "~") {
			if d.IsDir() {
				return fs.SkipDir
			}
			return nil
		}
		if !d.Type().IsRegular() {
			return nil
		}
		group := fileGroup(rel)
		if group == "" {
			return nil
		}
		st, err := d.Info()
		if err != nil {
			warn(rel, err)
			return nil
		}
		if !st.Mode().IsRegular() {
			return nil
		}
		f := File{Path: rel, Size: st.Size(), Modified: st.ModTime(), Group: group}
		if f.Project() {
			cache.inspect(dir, m.Dir, &f, st)
			f.ForkedFrom = sources[rel]
		}
		m.Files = append(m.Files, f)
		return nil
	})
	if err != nil {
		warn(".", err)
	}
	if !fields["author"] {
		for _, f := range m.Files {
			if f.Author != "" && (m.Author == "" || f.Group == "original") {
				m.Author = f.Author
				if f.Group == "original" {
					break
				}
			}
		}
	}
	if m.Cover != "" {
		if f, err := m.Find(m.Cover); err != nil || (f.Group != "image" && !f.Project()) {
			m.warn("Missing cover file %s. Choose another cover.", "封面文件缺失，请重新选择 %s", m.Cover)
		}
	}
	if m.Preferred != "" {
		if f, err := m.Find(m.Preferred); err != nil || f.Group != "working" {
			m.warn("Missing preferred file %s. Choose another working file.", "推荐工作文件缺失，请重新选择 %s", m.Preferred)
		}
	}
	return complete
}

func Scan(root string, persist bool) (*Library, error) {
	return scanLibrary(root, persist, false)
}

func Rebuild(root string) (*Library, error) {
	return scanLibrary(root, true, true)
}

func scanLibrary(root string, persist, rebuild bool) (*Library, error) {
	scannerState.Lock()
	defer scannerState.Unlock()
	root, err := filepath.Abs(root)
	if err != nil {
		return nil, err
	}
	dir, err := os.OpenRoot(root)
	if err != nil {
		return nil, err
	}
	defer dir.Close()
	entries, err := fs.ReadDir(dir.FS(), ".")
	if err != nil {
		return nil, err
	}
	lib := &Library{Root: root, Indexed: Indexed(root), Models: []Model{}}
	if scannerState.root != root || rebuild {
		scannerState.root = root
		scannerState.projects = projectCache{}
		if lib.Indexed && !rebuild {
			readIndex(root, scannerState.projects)
		}
	}
	cache := scannerState.projects
	org, err := ReadOrg(root)
	complete := err == nil
	if err != nil {
		lib.warn("Could not read the Org list. %v", "清单读取失败，%v", err)
	}
	ids, numbers := map[string]int{}, map[string]int{}
	for _, entry := range entries {
		if !entry.IsDir() {
			continue
		}
		match := modelDirPattern.FindStringSubmatch(entry.Name())
		if match == nil {
			continue
		}
		m := Model{Dir: entry.Name(), Number: match[1], Name: strings.TrimSpace(match[2]), ID: "dir:" + entry.Name(), Files: []File{}, Tags: []string{}}
		modelRoot, err := dir.OpenRoot(m.Dir)
		if err != nil {
			m.ReadOnly = true
			m.warn("Could not access the model folder. %v", "模型目录无法访问，%v", err)
			complete = false
		} else {
			if !loadModel(modelRoot, &m, org, cache) {
				complete = false
			}
			modelRoot.Close()
		}
		ids[strings.ToLower(m.ID)]++
		numbers[m.Number]++
		lib.Models = append(lib.Models, m)
	}
	next := projectCache{}
	for idx := range lib.Models {
		m := &lib.Models[idx]
		if numbers[m.Number] > 1 {
			m.ReadOnly = true
			m.warn("Duplicate model number %s.", "模型编号冲突 %s", m.Number)
		}
		if ids[strings.ToLower(m.ID)] > 1 {
			m.ReadOnly = true
			m.warn("Duplicate model ID %s.", "模型 ID 冲突 %s", m.ID)
		}
		for _, f := range m.Files {
			if f.Project() {
				key := path.Join(m.Dir, f.Path)
				next[key] = cache[key]
			}
		}
	}
	if complete {
		scannerState.projects = next
	}
	if persist {
		if !complete {
			lib.warn("The scan was incomplete. The previous index was left unchanged.", "扫描不完整，原有索引未更新")
			return lib, nil
		}
		if err := writeIndex(lib, rebuild); err != nil {
			return lib, fail(asAppError(err).Code, "The index needs a refresh. %v", "索引待刷新，%v", err)
		}
		lib.Indexed = true
	}
	return lib, nil
}
