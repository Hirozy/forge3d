package main

import (
	"bytes"
	"encoding/json"
	"errors"
	"net/http"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"
	"unicode"
)

func TestEnglishCLIAndConfigErrors(t *testing.T) {
	t.Setenv("LANG", "zh_CN.UTF-8")
	t.Setenv("LC_ALL", "zh_CN.UTF-8")
	root := t.TempDir()
	scanPut(t, root, "034.Model/model.yaml", []byte("schema_version: 99\n"))
	for _, args := range [][]string{
		{"--help"},
		{"--root", root, "library", "scan", "--dry-run"},
		{"--root", root, "model", "get", "034", "--json"},
		{"--root", root, "model", "get", "034", "--bad-arg"},
		{"--root", root, "model", "get", "999"},
		{"--root", root, "model", "prefer", "034"},
	} {
		var out bytes.Buffer
		if err := run(args, &out); err != nil {
			out.WriteString(err.Error())
		}
		if out.Len() == 0 || strings.ContainsFunc(out.String(), func(r rune) bool { return unicode.Is(unicode.Han, r) }) {
			t.Fatalf("expected English for %v: %s", args, out.String())
		}
	}
	home := t.TempDir()
	t.Setenv("HOME", home)
	scanPut(t, home, ".config/forge3d/config.yaml", []byte("root: [\n"))
	_, err := resolveRoot("")
	e := wantActionError(t, err, "INVALID_CONFIG")
	if !strings.Contains(e.Error(), "configuration") || !strings.Contains(e.zhMessage, "配置文件") {
		t.Fatal(e, e.zhMessage)
	}
}

func TestLocalizedLibraryResponses(t *testing.T) {
	root := t.TempDir()
	scanPut(t, root, "001.模型/model.yaml", []byte(`name: 正在更新
notes: "Missing cover file %s. 查看"
cover: "原始 + 50%.png"
`))
	scanPut(t, root, "002.模型/model.yaml", []byte("schema_version: 88\n"))
	// Make the failure stable even if the tests run for several seconds.
	const path = "001.模型/working/正在更新.3mf"
	scanPut(t, root, path, []byte("bad archive"))
	past := time.Now().Add(-time.Hour)
	actionOK(t, os.Chtimes(filepath.Join(root, path), past, past))
	inspectLibrary(t, root, true)
	index := filepath.Join(root, ".forge3d", indexName)
	before := actionRead(t, index)
	api := &localAPI{root: root}
	h := api.handler(7331)
	check := func(header, lang, cover, project, metadata string) string {
		headers := map[string]string{"Accept-Language": header}
		res := serveRequest(h, "GET", "/models", nil, headers)
		if res.Code != 200 || res.Header().Get("Vary") != "Accept-Language" || res.Header().Get("Content-Language") != lang {
			t.Errorf("%s: %d %+v", header, res.Code, res.Header())
			return ""
		}
		var l Library
		if err := json.Unmarshal(res.Body.Bytes(), &l); err != nil || len(l.Models) != 2 {
			t.Errorf("invalid library %v %s", err, res.Body)
			return ""
		}
		m := l.Models[0]
		if m.Name != "正在更新" || m.Notes != "Missing cover file %s. 查看" || m.Cover != "原始 + 50%.png" || m.Files[0].Path != "working/正在更新.3mf" {
			t.Errorf("user data changed: %+v", m)
		}
		if len(m.Warnings) != 1 || !strings.Contains(m.Warnings[0], cover) || !strings.Contains(m.Warnings[0], m.Cover) ||
			!strings.Contains(m.Files[0].Warning, project) || !strings.Contains(strings.Join(l.Models[1].Warnings, " "), metadata) {
			t.Errorf("wrong language %q: %s", header, res.Body)
		}
		return res.Header().Get("ETag")
	}
	english := func(header string) string {
		return check(header, "en", "Missing cover file", "Could not read file", "Unsupported schema_version")
	}
	chinese := func(header string) string {
		return check(header, "zh-CN", "封面文件缺失", "读取失败", "不支持的 schema_version")
	}
	en, zh := english(""), chinese("zh-CN")
	if en == "" || zh == "" || en == zh {
		t.Fatalf("bad ETags %s %s", en, zh)
	}
	for _, tc := range []struct {
		lang string
		want int
	}{{"zh-CN", 200}, {"en", 304}} {
		res := serveRequest(h, "GET", "/models", nil, map[string]string{"Accept-Language": tc.lang, "If-None-Match": en})
		if res.Code != tc.want {
			t.Fatalf("wrong ETag handling %s %d", tc.lang, res.Code)
		}
	}
	var wg sync.WaitGroup
	for range 6 {
		wg.Go(func() { english("zh-CN;q=0.5, en-US") })
		wg.Go(func() { chinese("zh-CN, en;q=0.5") })
	}
	wg.Wait()
	if !strings.Contains(api.last.Load().Models[0].Warnings[0], "Missing cover file") {
		t.Fatal("localization mutated the shared snapshot")
	}
	res := serveRequest(h, "POST", "/scan", strings.NewReader("{}"), map[string]string{"Accept-Language": "zh-CN", "X-Forge3D": "1"})
	if !strings.Contains(res.Body.String(), "封面文件缺失") || actionRead(t, index) != before {
		t.Fatal("localized scan changed index or warning")
	}
}

func TestLocalizedForkAndConflict(t *testing.T) {
	root, _ := interfaceFixture(t)
	inspectLibrary(t, root, true)
	h := (&localAPI{root: root}).handler(7331)
	launch := launchMac
	t.Cleanup(func() { launchMac = launch })
	launchMac = func(...string) error { return errors.New("unavailable") }
	for _, tc := range []struct{ lang, created, failed, conflict string }{
		{"zh-CN", "副本已创建", "无法启动 Bambu Studio", "文件已存在"},
		{"en", "Copy created", "Could not start Bambu Studio", "A file already exists"},
	} {
		target := "working/原始 + 50% " + tc.lang + ".3mf"
		data, err := json.Marshal(ForkRequest{Source: "A+B.3mf", Target: target, After: "open"})
		actionOK(t, err)
		headers := map[string]string{"X-Forge3D": "1", "Accept-Language": tc.lang}
		call := func() *http.Response {
			return serveRequest(h, "POST", "/models/034/fork", bytes.NewReader(data), headers).Result()
		}
		res := call()
		var result ForkResult
		actionOK(t, json.NewDecoder(res.Body).Decode(&result))
		res.Body.Close()
		if res.StatusCode != 200 || result.Path != target || !result.Created || len(result.Warnings) != 1 ||
			!strings.Contains(result.Warnings[0], tc.created) || !strings.Contains(result.Warnings[0], tc.failed) {
			t.Fatal(result)
		}
		res = call()
		var e AppError
		actionOK(t, json.NewDecoder(res.Body).Decode(&e))
		res.Body.Close()
		if res.StatusCode != 409 || e.Code != "TARGET_EXISTS" || !strings.Contains(e.Message, tc.conflict) || !strings.Contains(e.Message, target) ||
			e.Suggestion != strings.TrimSuffix(target, ".3mf")+" (2).3mf" {
			t.Fatal(e)
		}
	}
}
