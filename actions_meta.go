package main

import (
	"bytes"
	"errors"
	"net/url"
	"os"

	"gopkg.in/yaml.v3"
)

func checkModelURL(value string) error {
	if value == "" {
		return nil
	}
	u, err := url.Parse(value)
	if err != nil || u.Hostname() == "" || (u.Scheme != "https" && u.Scheme != "http") {
		return fail("INVALID_URL", "Enter a complete HTTP or HTTPS source URL.", "请输入完整的 http 或 https 来源链接")
	}
	return nil
}

func field(n *yaml.Node, key string) *yaml.Node {
	for i := 0; i+1 < len(n.Content); i += 2 {
		if n.Content[i].Value == key {
			return n.Content[i+1]
		}
	}
	return nil
}

// Mutate just one pair, retaining unrecognized fields, order and comments.
func setField(n *yaml.Node, key string, value any) {
	v := field(n, key)
	if v == nil {
		v = new(yaml.Node)
		n.Content = append(n.Content, &yaml.Node{Kind: yaml.ScalarNode, Tag: "!!str", Value: key}, v)
	}
	head, line, foot := v.HeadComment, v.LineComment, v.FootComment
	// All callers supply strings, bools, ints or string slices.
	v.Encode(value)
	v.HeadComment, v.LineComment, v.FootComment = head, line, foot
}

func readDocument(dir *os.Root, m *Model) (*yaml.Node, error) {
	if m.ReadOnly {
		return nil, fail("METADATA_CONFLICT", "Fix invalid metadata or conflicting identifiers in %s/model.yaml and try again.", "%s/model.yaml 存在错误或标识冲突，请修复后重试", m.Dir)
	}
	data, err := metadataBytes(dir, "model.yaml", 1<<20)
	if err != nil {
		return nil, err
	}
	if YAMLRevision(data) != m.Revision {
		return nil, fail("METADATA_CONFLICT", "The file %s/model.yaml changed. Reload it first.", "%s/model.yaml 已变化，请重新加载", m.Dir)
	}
	if data == nil {
		return &yaml.Node{Kind: yaml.MappingNode}, nil
	}
	var doc yaml.Node
	if err := yaml.Unmarshal(data, &doc); err != nil || len(doc.Content) != 1 || doc.Content[0].Kind != yaml.MappingNode {
		return nil, fail("METADATA_CONFLICT", "Could not parse %s/model.yaml.", "%s/model.yaml 无法解析", m.Dir)
	}
	return doc.Content[0], nil
}

func writeDocument(dir *os.Root, m *Model, n *yaml.Node) error {
	if field(n, "schema_version") == nil {
		setField(n, "schema_version", 1)
	}
	if id := field(n, "id"); id == nil || id.Value == "" {
		setField(n, "id", modelUUID())
	}
	if field(n, "number") == nil {
		setField(n, "number", m.Number)
	}
	var buf bytes.Buffer
	enc := yaml.NewEncoder(&buf)
	enc.SetIndent(2)
	if err := enc.Encode(n); err != nil {
		return err
	}
	if err := enc.Close(); err != nil {
		return err
	}
	if buf.Len() > 1<<20 {
		return fail("INVALID_METADATA", "The size of model.yaml exceeds 1 MiB. Changes were not saved.", "model.yaml 超过 1 MiB，未写入")
	}
	if _, _, err := parseModelMetadata(buf.Bytes()); err != nil {
		return fail("INVALID_METADATA", "Could not save model.yaml. %v", "无法保存 model.yaml，%v", err)
	}
	err := publish(dir, "model.yaml", &buf, m.Revision != YAMLRevision(nil), func() error {
		data, err := metadataBytes(dir, "model.yaml", 1<<20)
		if err != nil {
			return err
		}
		if YAMLRevision(data) != m.Revision {
			return fail("METADATA_CONFLICT", "The file %s/model.yaml changed. Reload it first.", "%s/model.yaml 已变化，请重新加载", m.Dir)
		}
		return nil
	})
	if errors.Is(err, os.ErrExist) {
		return fail("METADATA_CONFLICT", "The file %s/model.yaml changed. Reload it first.", "%s/model.yaml 已变化，请重新加载", m.Dir)
	}
	return err
}

func recordFork(dir *os.Root, m *Model, r ForkRequest) error {
	doc, err := readDocument(dir, m)
	if err != nil {
		return err
	}
	files := field(doc, "files")
	if files == nil || files.ShortTag() == "!!null" {
		setField(doc, "files", []string{})
		files = field(doc, "files")
		files.Style = 0
	}
	if files.Kind != yaml.SequenceNode {
		return fail("INVALID_METADATA", "The files field in model.yaml must be a list.", "model.yaml 中的 files 应为列表")
	}
	var entry *yaml.Node
	for _, n := range files.Content {
		if p := field(n, "path"); p != nil && p.Value == r.Target {
			entry = n
			break
		}
	}
	if entry == nil {
		entry = &yaml.Node{Kind: yaml.MappingNode}
		setField(entry, "path", r.Target)
		files.Content = append(files.Content, entry)
	}
	setField(entry, "forked_from", r.Source)
	return writeDocument(dir, m, doc)
}

func Update(root, number string, p Patch) (*Model, error) {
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
	if p.Revision != m.Revision {
		return nil, fail("METADATA_CONFLICT", "The model changed. Reload it and merge your changes.", "模型已变化，请重新加载后合并修改")
	}
	doc, err := readDocument(dir, m)
	if err != nil {
		return nil, err
	}
	if p == (Patch{Revision: p.Revision}) {
		return m, nil
	}
	if p.URL != nil {
		if err := checkModelURL(*p.URL); err != nil {
			return nil, err
		}
		setField(doc, "url", *p.URL)
	}
	if p.Name != nil {
		setField(doc, "name", *p.Name)
	}
	if p.Author != nil {
		setField(doc, "author", *p.Author)
	}
	if p.Tags != nil {
		setField(doc, "tags", *p.Tags)
	}
	if p.Notes != nil {
		setField(doc, "notes", *p.Notes)
	}
	if p.Category != nil {
		setField(doc, "category", *p.Category)
	}
	if p.Favorite != nil {
		setField(doc, "favorite", *p.Favorite)
	}
	if p.Preferred != nil {
		if *p.Preferred != "" {
			f, err := actionFile(dir, m, *p.Preferred)
			if err != nil {
				return nil, err
			}
			if f.Group != "working" {
				return nil, fail("INVALID_PATH", "The preferred file must be a working file.", "只能推荐工作文件")
			}
		}
		setField(doc, "preferred", *p.Preferred)
	}
	if p.Cover != nil {
		if *p.Cover != "" {
			f, err := actionFile(dir, m, *p.Cover)
			if err != nil {
				return nil, err
			}
			if f.Group != "image" && !f.Project() {
				return nil, fail("INVALID_PATH", "Choose an image or a project for the cover.", "封面应选择图片或工程")
			}
		}
		setField(doc, "cover", *p.Cover)
	}
	if err := writeDocument(dir, m, doc); err != nil {
		return nil, err
	}
	return refreshModel(root, number)
}
