package main

import (
	"io"
	"mime"
	"net/http"
	"os"
	"path/filepath"
	"strconv"
	"strings"
)

func (a *localAPI) media(w http.ResponseWriter, r *http.Request) {
	l := a.last.Load()
	if l == nil {
		var err error
		l, err = Scan(a.root, false)
		if err != nil {
			reply(w, nil, err)
			return
		}
		a.last.Store(l)
	}
	m, err := l.Find(r.PathValue("number"))
	if err != nil {
		reply(w, nil, err)
		return
	}
	q := r.URL.Query()
	f, err := m.Find(q.Get("path"))
	if err != nil {
		reply(w, nil, err)
		return
	}
	if strings.HasSuffix(r.URL.Path, "/video") {
		if f.Group != "video" {
			reply(w, nil, fail("INVALID_PATH", "Choose a video attachment.", "请选择视频附件"))
			return
		}
		handle, err := OpenAsset(a.root, m, f)
		if err != nil {
			reply(w, nil, err)
			return
		}
		defer handle.Close()
		contentType := mime.TypeByExtension(strings.ToLower(filepath.Ext(f.Path)))
		if !strings.HasPrefix(contentType, "video/") {
			contentType = "application/octet-stream"
		}
		w.Header().Set("Content-Type", contentType)
		http.ServeContent(w, r, f.Path, f.Modified, handle)
		return
	}
	plate, err := strconv.Atoi(q.Get("plate"))
	if q.Get("plate") != "" && (err != nil || plate < 0) {
		reply(w, nil, fail("INVALID_ARGUMENT", "Invalid plate number.", "无效的打印盘编号"))
		return
	}
	data, mimeType, err := Image(a.root, m, f, q.Get("kind"), plate)
	if err != nil {
		reply(w, nil, err)
		return
	}
	w.Header().Set("Content-Type", mimeType)
	sendCached(w, r, data)
}

func (a *localAPI) upload(w http.ResponseWriter, r *http.Request) {
	r.Body = http.MaxBytesReader(w, r.Body, 1<<30)
	reader, err := r.MultipartReader()
	if err != nil {
		reply(w, nil, fail("INVALID_REQUEST", "Choose the 3MF files to import.", "请选择要导入的 3MF 文件"))
		return
	}
	stage, err := os.MkdirTemp("", "forge3d-import-")
	if err != nil {
		reply(w, nil, err)
		return
	}
	defer os.RemoveAll(stage)

	var paths []string
	var name, url string
	for {
		part, err := reader.NextPart()
		if err == io.EOF {
			break
		}
		if err != nil {
			reply(w, nil, fail("INVALID_REQUEST", "Could not read the upload. Each import is limited to 1 GiB.", "无法读取上传文件，单次导入最多 1 GiB"))
			return
		}
		switch part.FormName() {
		case "name", "url":
			data, err := io.ReadAll(io.LimitReader(part, 65537))
			if err != nil || len(data) > 65536 {
				reply(w, nil, fail("INVALID_REQUEST", "The model name or URL is too long.", "模型名或链接过长"))
				return
			}
			if part.FormName() == "name" {
				name = string(data)
			} else {
				url = string(data)
			}
		case "files":
			filename := part.FileName()
			_, params, parseErr := mime.ParseMediaType(part.Header.Get("Content-Disposition"))
			if parseErr != nil || filename != params["filename"] || strings.Contains(filename, "\\") ||
				strings.HasPrefix(filename, ".") || !strings.EqualFold(filepath.Ext(filename), ".3mf") {
				reply(w, nil, fail("INVALID_PATH", "Upload an original 3MF file with a valid name.", "请上传文件名有效的 3MF 原件"))
				return
			}
			target := filepath.Join(stage, filename)
			file, err := os.OpenFile(target, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0600)
			if os.IsExist(err) {
				reply(w, nil, fail("TARGET_EXISTS", "The upload includes multiple files named %s.", "导入文件有重名 %s", filename))
				return
			}
			if err != nil {
				reply(w, nil, err)
				return
			}
			_, err = io.Copy(file, part)
			closeErr := file.Close()
			if err != nil {
				reply(w, nil, fail("INVALID_REQUEST", "The upload was interrupted. Each import is limited to 1 GiB.", "上传中断，单次导入最多 1 GiB"))
				return
			}
			if closeErr != nil {
				reply(w, nil, closeErr)
				return
			}
			paths = append(paths, target)
		default:
			reply(w, nil, fail("INVALID_REQUEST", "Unsupported upload field.", "不支持的上传字段"))
			return
		}
	}
	m, err := ImportModel(a.root, name, url, paths)
	reply(w, m, err)
}
