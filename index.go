package main

import (
	"crypto/sha256"
	"database/sql"
	"encoding/json"
	"errors"
	"fmt"
	"net/url"
	"os"
	"path"
	"path/filepath"

	_ "github.com/mattn/go-sqlite3"
)

// SQLite contains a replaceable snapshot. No model fields are recovered from
// it: those always come from disk, YAML, Org and the embedded 3MF metadata.
const indexName = "library.db"

func Indexed(root string) bool {
	dir := filepath.Join(root, ".forge3d")
	st, err := os.Lstat(dir)
	if err != nil || !st.IsDir() {
		return false
	}
	st, err = os.Lstat(filepath.Join(dir, indexName))
	return err == nil && st.Mode().IsRegular()
}

func indexDB(filename string, readOnly bool) (*sql.DB, error) {
	u := url.URL{Scheme: "file", Path: filename}
	if readOnly {
		// Snapshots are built under unique names and atomically published.
		// Even a dry run in a read-only directory can use this cache.
		u.RawQuery = "mode=ro&immutable=1"
	}
	return sql.Open("sqlite3", u.String())
}

func readIndex(root string, cache projectCache) {
	db, err := indexDB(filepath.Join(root, ".forge3d", indexName), true)
	if err != nil {
		return
	}
	defer db.Close()
	rows, err := db.Query("SELECT dir, data FROM files WHERE length(data) <= 1048576")
	if err != nil {
		return
	}
	defer rows.Close()
	for rows.Next() {
		var dir string
		var data []byte
		var f File
		if rows.Scan(&dir, &data) == nil && json.Unmarshal(data, &f) == nil && f.Project() && f.Warning == "" {
			cache[path.Join(dir, f.Path)] = projectCacheEntry{file: f}
		}
	}
}

func currentSnapshot(filename string, digest string) bool {
	db, err := indexDB(filename, true)
	if err != nil {
		return false
	}
	defer db.Close()
	var saved string
	return db.QueryRow("SELECT digest FROM snapshot").Scan(&saved) == nil && digest == saved
}

// A failed rebuild (including ENOSPC) leaves the previous snapshot untouched.
// No user metadata is stored exclusively in the database.
func writeIndex(lib *Library, rebuild bool) error {
	data, err := json.Marshal(lib.Models)
	if err != nil {
		return err
	}
	digest := fmt.Sprintf("%x", sha256.Sum256(data))
	dir := filepath.Join(lib.Root, ".forge3d")
	if err := os.Mkdir(dir, 0700); err != nil && !errors.Is(err, os.ErrExist) {
		return err
	}
	if st, err := os.Lstat(dir); err != nil || !st.IsDir() {
		return fail("INVALID_PATH", "Invalid index folder %s.", "索引目录无效 %s", dir)
	}
	dest := filepath.Join(dir, indexName)
	if st, err := os.Lstat(dest); err == nil {
		if !st.Mode().IsRegular() {
			return fail("INVALID_PATH", "Invalid index file %s.", "索引文件无效 %s", dest)
		}
		if !rebuild && currentSnapshot(dest, digest) {
			return nil
		}
	} else if !errors.Is(err, os.ErrNotExist) {
		return err
	}

	tmp, err := os.CreateTemp(dir, ".index-*.db")
	if err != nil {
		return err
	}
	defer os.Remove(tmp.Name())
	if err := tmp.Close(); err != nil {
		return err
	}
	if err := buildIndex(tmp.Name(), lib, digest); err != nil {
		return err
	}
	return os.Rename(tmp.Name(), dest)
}

func buildIndex(filename string, lib *Library, digest string) error {
	db, err := indexDB(filename, false)
	if err != nil {
		return err
	}
	defer db.Close()
	tx, err := db.Begin()
	if err != nil {
		return err
	}
	defer tx.Rollback()
	if _, err := tx.Exec(`
	CREATE TABLE models(dir TEXT PRIMARY KEY, number TEXT, name TEXT, data BLOB);
	CREATE INDEX model_number ON models(number);
	CREATE TABLE files(dir TEXT, path TEXT, data BLOB, PRIMARY KEY(dir,path));
	CREATE TABLE snapshot(digest TEXT);`); err != nil {
		return err
	}
	if _, err := tx.Exec("INSERT INTO snapshot VALUES (?)", digest); err != nil {
		return err
	}
	for _, m := range lib.Models {
		files := m.Files
		m.Files = nil
		body, err := json.Marshal(m)
		if err != nil {
			return err
		}
		if _, err := tx.Exec("INSERT INTO models VALUES(?,?,?,?)", m.Dir, m.Number, m.Name, body); err != nil {
			return err
		}
		for _, f := range files {
			body, err := json.Marshal(f)
			if err != nil {
				return err
			}
			if _, err := tx.Exec("INSERT INTO files VALUES(?,?,?)", m.Dir, f.Path, body); err != nil {
				return err
			}
		}
	}
	return tx.Commit()
}
