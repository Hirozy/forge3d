package main

import (
	"bufio"
	"bytes"
	"crypto/sha256"
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"regexp"
	"strings"

	"gopkg.in/yaml.v3"
)

// Read small, user-editable metadata files without following links or opening
// devices. A nil result means the file is absent; empty files are distinct.
func metadataBytes(dir *os.Root, name string, limit int64) ([]byte, error) {
	st, err := dir.Lstat(name)
	if errors.Is(err, fs.ErrNotExist) {
		return nil, nil
	}
	if err != nil {
		return nil, err
	}
	if !st.Mode().IsRegular() {
		return nil, fail("IO_ERROR", "%s is not a regular file.", "%s 不是普通文件", name)
	}
	f, err := dir.Open(name)
	if err != nil {
		return nil, err
	}
	defer f.Close()
	data, err := io.ReadAll(io.LimitReader(f, limit+1))
	if int64(len(data)) > limit {
		return nil, fail("IO_ERROR", "%s exceeds %d MiB.", "%s 超过 %d MiB", name, limit>>20)
	}
	return data, err
}

func YAMLRevision(data []byte) string {
	if data == nil {
		return "missing"
	}
	return fmt.Sprintf("%x", sha256.Sum256(data))
}

var numberPattern = regexp.MustCompile(`^[0-9]{3,}$`)

func ReadOrg(root string) (map[string]OrgEntry, error) {
	dir, err := os.OpenRoot(root)
	if err != nil {
		return nil, err
	}
	defer dir.Close()
	data, err := metadataBytes(dir, "3D打印模型列表.org", 16<<20)
	if err != nil {
		return nil, err
	}

	result := map[string]OrgEntry{}
	scanner := bufio.NewScanner(bytes.NewReader(data))
	scanner.Buffer(make([]byte, 4096), 1<<20)
	for scanner.Scan() {
		row := strings.TrimSpace(scanner.Text())
		if !strings.HasPrefix(row, "|") {
			continue
		}
		cols := strings.Split(row, "|")
		if len(cols) < 4 {
			continue
		}
		number := strings.TrimSpace(cols[1])
		if !numberPattern.MatchString(number) {
			continue
		}
		name, link := strings.TrimSpace(cols[2]), strings.TrimSpace(cols[3])
		if strings.HasPrefix(link, "[[") && strings.HasSuffix(link, "]]") {
			link, _, _ = strings.Cut(link[2:len(link)-2], "][")
		}
		_, duplicate := result[number]
		result[number] = OrgEntry{Name: name, URL: link, Conflict: duplicate}
	}
	return result, scanner.Err()
}

// Decode a single mapping. Field presence is tracked separately so explicit
// nulls mask fallback values from Org and the archive.
type modelMetadata struct {
	Schema    int    `yaml:"schema_version"`
	ID        string `yaml:"id"`
	Number    string
	Name      string
	URL       string `yaml:"url"`
	Author    string
	Category  string
	Tags      []string
	Favorite  bool
	Notes     string
	Cover     string
	Preferred string
	Files     []struct {
		Path       string
		ForkedFrom string `yaml:"forked_from"`
	}
}

func parseModelMetadata(data []byte) (modelMetadata, map[string]bool, error) {
	var meta modelMetadata
	fields := map[string]bool{}
	if data == nil {
		return meta, fields, nil
	}
	dec := yaml.NewDecoder(bytes.NewReader(data))
	var doc yaml.Node
	if err := dec.Decode(&doc); err != nil {
		if err == io.EOF {
			err = fail("INVALID_METADATA", "The file is empty.", "文件为空")
		}
		return meta, nil, err
	}
	if len(doc.Content) != 1 || doc.Content[0].Kind != yaml.MappingNode {
		return meta, nil, fail("INVALID_METADATA", "The top level of the YAML document must be a mapping.", "顶层必须是对象")
	}
	if err := dec.Decode(&yaml.Node{}); err != io.EOF {
		return meta, nil, fail("INVALID_METADATA", "Only one YAML document is supported.", "仅支持一个 YAML 文档")
	}
	if err := doc.Decode(&meta); err != nil {
		return meta, nil, err
	}
	nodes := doc.Content[0].Content
	for i := 0; i < len(nodes); i += 2 {
		fields[nodes[i].Value] = true
	}
	if fields["schema_version"] && meta.Schema != 1 {
		return meta, nil, fail("INVALID_METADATA", "Unsupported schema_version %d.", "不支持的 schema_version %d", meta.Schema)
	}
	if fields["number"] && !numberPattern.MatchString(meta.Number) {
		return meta, nil, fail("INVALID_METADATA", "The model number must contain at least three digits.", "编号应为至少三位数字")
	}
	return meta, fields, nil
}
