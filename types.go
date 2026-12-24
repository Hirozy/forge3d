package main

import (
	"fmt"
	"strings"
	"time"
)

type Library struct {
	Root     string   `json:"root"`
	Indexed  bool     `json:"indexed"`
	Models   []Model  `json:"models"`
	Warnings []string `json:"warnings,omitempty"`
}

type Model struct {
	ID        string   `json:"id"`
	Number    string   `json:"number"`
	Dir       string   `json:"dir"` // directory relative to library root
	Name      string   `json:"name"`
	URL       string   `json:"url"`
	Author    string   `json:"author"`
	Category  string   `json:"category"`
	Tags      []string `json:"tags"`
	Favorite  bool     `json:"favorite"`
	Notes     string   `json:"notes"`
	Cover     string   `json:"cover"` // explicitly selected file path, if set
	Preferred string   `json:"preferred"`
	Files     []File   `json:"files"`
	Revision  string   `json:"revision"`
	Warnings  []string `json:"warnings,omitempty"`
	ReadOnly  bool     `json:"read_only,omitempty"` // invalid metadata or conflict
}

type File struct {
	Pictures   int       `json:"pictures,omitempty"`
	Title      string    `json:"title,omitempty"`
	Author     string    `json:"author,omitempty"`
	Path       string    `json:"path"`  // relative to model
	Group      string    `json:"group"` // original, working, other, image, video
	Size       int64     `json:"size"`
	Modified   time.Time `json:"modified"`
	Plates     []int     `json:"plates,omitempty"`    // sorted plate numbers, 1-based
	HasCover   bool      `json:"has_cover,omitempty"` // embedded model cover independent of plates
	ForkedFrom string    `json:"forked_from,omitempty"`
	Warning    string    `json:"warning,omitempty"`
}

func (f File) Project() bool {
	return f.Group == "original" || f.Group == "working" || f.Group == "other"
}

type AppError struct {
	Code       string `json:"code"`
	Message    string `json:"message"`
	Suggestion string `json:"suggestion,omitempty"`
}

func (e *AppError) Error() string { return e.Message }
func fail(code, format string, args ...any) *AppError {
	return &AppError{Code: code, Message: fmt.Sprintf(format, args...)}
}
func (l *Library) Find(number string) (*Model, error) {
	var m *Model
	for i := range l.Models {
		if l.Models[i].Number == number {
			if m != nil {
				return nil, fail("AMBIGUOUS", "编号 %s 存在冲突", number)
			}
			m = &l.Models[i]
		}
	}
	if m == nil {
		return nil, fail("NOT_FOUND", "找不到模型 %s", number)
	}
	return m, nil
}
func (m *Model) Find(path string) (*File, error) {
	for i := range m.Files {
		if m.Files[i].Path == path {
			return &m.Files[i], nil
		}
	}
	return nil, fail("NOT_FOUND", "文件不存在 %s", path)
}
func (m *Model) Matches(query string) bool {
	return strings.Contains(strings.ToLower(strings.Join([]string{m.Number, m.Name, m.Author, m.Category, strings.Join(m.Tags, " ")}, " ")), strings.ToLower(strings.TrimSpace(query)))
}

type Patch struct {
	Revision  string    `json:"revision"`
	Name      *string   `json:"name,omitempty"`
	URL       *string   `json:"url,omitempty"`
	Author    *string   `json:"author,omitempty"`
	Category  *string   `json:"category,omitempty"`
	Tags      *[]string `json:"tags,omitempty"`
	Favorite  *bool     `json:"favorite,omitempty"`
	Notes     *string   `json:"notes,omitempty"`
	Cover     *string   `json:"cover,omitempty"`
	Preferred *string   `json:"preferred,omitempty"`
}
type ForkRequest struct {
	Source string `json:"source"`
	Target string `json:"target"`
	After  string `json:"after,omitempty"`
}
type ForkResult struct {
	Created     bool     `json:"created"`
	Path        string   `json:"path"`
	ForkedFrom  string   `json:"forked_from"`
	AfterStatus string   `json:"after_status"` // none, open, reveal, failed
	Warnings    []string `json:"warnings,omitempty"`
}
type OrgReport struct {
	Added     []string `json:"added"`
	Skipped   []string `json:"skipped"`
	Conflicts []string `json:"conflicts"`
}
type OrgEntry struct {
	Name, URL string
	Conflict  bool
}
