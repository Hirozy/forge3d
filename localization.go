package main

import (
	"fmt"
	"net/http"
	"slices"
	"strconv"
	"strings"
)

// English is the canonical representation for CLI, MCP, and index snapshots.
// Build the alternate text from the same arguments, never from rendered text.
// This also handles nested application errors in scan and Fork warnings.
func messages(en, zh string, args ...any) (string, string) {
	english := fmt.Sprintf(en, args...)
	local := slices.Clone(args)
	for i, arg := range local {
		if err, ok := arg.(*AppError); ok && err.zhMessage != "" {
			local[i] = err.zhMessage
		}
	}
	return english, fmt.Sprintf(zh, local...)
}

func fail(code, en, zh string, args ...any) *AppError {
	english, chinese := messages(en, zh, args...)
	return &AppError{Code: code, Message: english, zhMessage: chinese}
}

type notices struct {
	Warnings   []string `json:"warnings,omitempty"`
	zhWarnings []string
}

func (n *notices) warn(en, zh string, args ...any) {
	english, chinese := messages(en, zh, args...)
	n.Warnings = append(n.Warnings, english)
	n.zhWarnings = append(n.zhWarnings, chinese)
}

func (n *notices) merge(from notices) {
	n.Warnings = append(n.Warnings, from.Warnings...)
	n.zhWarnings = append(n.zhWarnings, from.zhWarnings...)
}

func responseLanguage(header string) string {
	lang, best := "en", 0.0
	for _, item := range strings.Split(header, ",") {
		tag, param, hasParam := strings.Cut(strings.ToLower(strings.TrimSpace(item)), ";")
		base, _, _ := strings.Cut(strings.TrimSpace(tag), "-")
		if base != "zh" && base != "en" {
			continue
		}
		q := 1.0
		if hasParam {
			weight, ok := strings.CutPrefix(strings.TrimSpace(param), "q=")
			parsed, err := strconv.ParseFloat(weight, 64)
			if !ok || err != nil || parsed > 1 {
				continue
			}
			q = parsed
		}
		if q > best {
			lang, best = base, q
		}
	}
	if lang == "zh" {
		return "zh-CN"
	}
	return "en"
}

// Work on request-local copies. The server concurrently uses the original
// library for previews and for other clients with independent languages.
func chineseModel(m Model) Model {
	m.Warnings = m.zhWarnings
	m.Files = slices.Clone(m.Files)
	for i := range m.Files {
		m.Files[i].Warning = m.Files[i].zhWarning
	}
	return m
}

func responseValue(w http.ResponseWriter, value any) any {
	if w.Header().Get("Content-Language") != "zh-CN" {
		return value
	}
	switch v := value.(type) {
	case *AppError:
		e := *v
		if e.zhMessage != "" {
			e.Message = e.zhMessage
		}
		return e
	case *Library:
		lib := *v
		lib.Warnings = lib.zhWarnings
		lib.Models = slices.Clone(lib.Models)
		for i, m := range lib.Models {
			lib.Models[i] = chineseModel(m)
		}
		return lib
	case *Model:
		return chineseModel(*v)
	case *ForkResult:
		result := *v
		result.Warnings = result.zhWarnings
		return result
	default:
		return value
	}
}
