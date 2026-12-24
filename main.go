package main

import (
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"os"
	"path/filepath"
	"strings"

	"gopkg.in/yaml.v3"
)

func main() {
	if err := run(os.Args[1:], os.Stdout); err != nil {
		_ = json.NewEncoder(os.Stderr).Encode(asAppError(err))
		os.Exit(1)
	}
}

func asAppError(err error) *AppError {
	var e *AppError
	if errors.As(err, &e) {
		return e
	}
	if errors.Is(err, os.ErrNotExist) {
		return fail("NOT_FOUND", "%v", "找不到文件或目录。%v", err)
	}
	return fail("IO_ERROR", "%v", "读写失败。%v", err)
}

const defaultDir = "~/Forge3D"

// Resolve the library and any relative command-line paths before changing
// the service's working directory. A custom library works without a home
// workspace, and starting a service never creates a directory implicitly.
func enterServiceDir() error {
	dir, err := resolveRoot(defaultDir)
	if err != nil {
		return err
	}
	if err := os.Chdir(dir); err != nil && !errors.Is(err, os.ErrNotExist) {
		return err
	}
	return nil
}

func resolveRoot(value string) (string, error) {
	home, err := os.UserHomeDir()
	if err != nil && (value == "" || strings.HasPrefix(value, "~/")) {
		return "", err
	}
	if value == "" {
		path := filepath.Join(home, ".config", "forge3d", "config.yaml")
		data, err := os.ReadFile(path)
		if err != nil && !errors.Is(err, os.ErrNotExist) {
			return "", err
		}
		var config struct{ Root string }
		if err := yaml.Unmarshal(data, &config); err != nil {
			return "", fail("INVALID_CONFIG", "Could not read configuration %s. %v", "无法读取配置文件 %s。%v", path, err)
		}
		value = config.Root
		if value == "" {
			value = defaultDir
		}
	}
	if strings.HasPrefix(value, "~/") {
		value = filepath.Join(home, value[2:])
	}
	return filepath.Abs(value)
}

type searchInput struct {
	Query    string `json:"query,omitempty"`
	Category string `json:"category,omitempty"`
	Favorite bool   `json:"favorite,omitempty"`
}

func (q searchInput) filter(l *Library) *Library {
	if q == (searchInput{}) {
		return l
	}
	copy := *l
	copy.Models = make([]Model, 0)
	for _, m := range l.Models {
		if (!q.Favorite || m.Favorite) && (q.Category == "" || m.Category == q.Category) && m.Matches(q.Query) {
			copy.Models = append(copy.Models, m)
		}
	}
	return &copy
}

func search(root string, q searchInput) (*Library, error) {
	l, err := Scan(root, false)
	if err != nil {
		return nil, err
	}
	return q.filter(l), nil
}

func details(root, number string) (*Model, error) {
	l, err := Scan(root, false)
	if err != nil {
		return nil, err
	}
	return l.Find(number)
}

func launchResult(root, number, path, action string) (any, error) {
	if err := Launch(root, number, path, action); err != nil {
		return nil, err
	}
	return map[string]any{"ok": true, "action": action, "number": number, "path": path}, nil
}

func printResult(w io.Writer, data any, compact bool) error {
	if l, ok := data.(*Library); ok && !compact {
		projects := 0
		for _, m := range l.Models {
			count := 0
			for _, f := range m.Files {
				if f.Project() {
					count++
				}
			}
			fmt.Fprintf(w, "%s  %s  (%d)\n", m.Number, m.Name, count)
			projects += count
			for _, warning := range m.Warnings {
				fmt.Fprintln(w, "  !", warning)
			}
		}
		for _, warning := range l.Warnings {
			fmt.Fprintln(w, "!", warning)
		}
		count := func(n int, noun string) string {
			if n != 1 {
				noun += "s"
			}
			return fmt.Sprintf("%d %s", n, noun)
		}
		_, err := fmt.Fprintf(w, "%s, %s\n", count(len(l.Models), "model"), count(projects, "project"))
		return err
	}
	enc := json.NewEncoder(w)
	enc.SetEscapeHTML(false)
	if !compact {
		enc.SetIndent("", "  ")
	}
	return enc.Encode(data)
}
