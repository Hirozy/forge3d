package main

import (
	"archive/zip"
	"bytes"
	"encoding/base64"
	"encoding/json"
	"io"
	"mime/multipart"
	"net/http"
	"net/http/httptest"
	"net/url"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

func interfaceFixture(t *testing.T) (string, []byte) {
	t.Helper()
	// Minimal self-contained archive with a title and a one-pixel plate.
	image, err := base64.StdEncoding.DecodeString("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
	if err != nil {
		t.Fatal(err)
	}
	var buf bytes.Buffer
	z := zip.NewWriter(&buf)
	for name, data := range map[string][]byte{
		"3D/3dmodel.model":     []byte(`<model><metadata name="Title">A+B</metadata></model>`),
		"Metadata/plate_1.png": image,
	} {
		w, err := z.Create(name)
		if err != nil {
			t.Fatal(err)
		}
		if _, err = w.Write(data); err != nil {
			t.Fatal(err)
		}
	}
	if err := z.Close(); err != nil {
		t.Fatal(err)
	}
	root := t.TempDir()
	dir := filepath.Join(root, "034.暴风")
	if err := os.Mkdir(dir, 0700); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(dir, "A+B.3mf"), buf.Bytes(), 0600); err != nil {
		t.Fatal(err)
	}
	return root, buf.Bytes()
}

func serveRequest(handler http.Handler, method, route string, payload io.Reader, headers map[string]string) *httptest.ResponseRecorder {
	req := httptest.NewRequest(method, "http://127.0.0.1:7331/api/v1"+route, payload)
	for k, v := range headers {
		req.Header.Set(k, v)
	}
	res := httptest.NewRecorder()
	handler.ServeHTTP(res, req)
	return res
}

func TestLocalAPIPreviewAndBoundaries(t *testing.T) {
	root, _ := interfaceFixture(t)
	handler := (&localAPI{root: root}).handler(7331)
	for _, test := range []struct {
		method, route, payload string
		headers                map[string]string
		want                   int
	}{
		{"GET", "/models?query=暴风", "", nil, 200},
		{"GET", "/models/034", "", nil, 200},
		{"GET", "/models/34", "", nil, 404},
		{"GET", "/models/034/image?kind=plate&path=A%2BB.3mf&plate=1", "", nil, 200},
		{"GET", "/models/034/image?kind=asset&path=A%2BB.3mf", "", nil, 400},
		{"GET", "/models/034/image?kind=asset&path=../secret.png", "", nil, 404},
		{"GET", "/models/034/video?path=A%2BB.3mf", "", nil, 400},
		{"GET", "/models", "", map[string]string{"Origin": "https://example.org"}, 403},
		{"POST", "/scan", "{}", nil, 403},
		{"POST", "/scan", "{}", map[string]string{"Origin": "null", "X-Forge3D": "1"}, 403},
		{"POST", "/scan", `{"dry_run":true}`, map[string]string{"X-Forge3D": "1"}, 200},
		{"POST", "/scan", `{"dryRun":true}`, map[string]string{"X-Forge3D": "1"}, 400},
		{"POST", "/models/034/fork", `{"source":"A+B.3mf","target":"working/new.3mf"}`, map[string]string{"X-Forge3D": "1"}, 409},
	} {
		res := serveRequest(handler, test.method, test.route, strings.NewReader(test.payload), test.headers)
		if res.Code != test.want {
			t.Fatalf("%s %s got %d %s", test.method, test.route, res.Code, res.Body)
		}
	}
	badHost := httptest.NewRequest("GET", "http://untrusted.test:7331/api/v1/models", nil)
	res := httptest.NewRecorder()
	handler.ServeHTTP(res, badHost)
	if res.Code != 403 {
		t.Fatal("foreign Host accepted")
	}
	if _, err := os.Stat(filepath.Join(root, ".forge3d")); !os.IsNotExist(err) {
		t.Fatal("preview wrote an index")
	}
}

func TestLocalAPIForkAndExternalSave(t *testing.T) {
	root, data := interfaceFixture(t)
	handler := (&localAPI{root: root}).handler(7331)
	write := map[string]string{"X-Forge3D": "1", "Origin": "http://127.0.0.1:7331"}
	if res := serveRequest(handler, "POST", "/scan", nil, write); res.Code != 200 || !Indexed(root) {
		t.Fatalf("index failed %s", res.Body)
	}
	for i, want := range []int{200, 409} {
		res := serveRequest(handler, "POST", "/models/034/fork", strings.NewReader(`{"source":"A+B.3mf","target":"working/副本.3mf"}`), write)
		if res.Code != want {
			t.Fatalf("fork %d %d %s", i, res.Code, res.Body)
		}
		if i == 1 && !strings.Contains(res.Body.String(), "suggestion") {
			t.Fatal("no conflict suggestion")
		}
	}
	first := serveRequest(handler, "GET", "/models", nil, nil)
	cache := map[string]string{"If-None-Match": first.Header().Get("ETag")}
	if res := serveRequest(handler, "GET", "/models", nil, cache); res.Code != 304 {
		t.Fatalf("cache miss %s", res.Body)
	}
	dir := filepath.Join(root, "034.暴风", "working")
	if err := os.WriteFile(filepath.Join(dir, "另存为.3mf"), data, 0600); err != nil {
		t.Fatal(err)
	}
	updated := serveRequest(handler, "GET", "/models", nil, cache)
	if updated.Code != 200 || !strings.Contains(updated.Body.String(), "working/另存为.3mf") {
		t.Fatalf("missing saved file %s", updated.Body)
	}

	if err := os.WriteFile(filepath.Join(dir, "video.mp4"), []byte("123456"), 0600); err != nil {
		t.Fatal(err)
	}
	serveRequest(handler, "GET", "/models", nil, nil)
	res := serveRequest(handler, "GET", "/models/034/video?path="+url.QueryEscape("working/video.mp4"), nil, map[string]string{"Range": "bytes=1-3"})
	if res.Code != 206 || res.Body.String() != "234" {
		t.Fatalf("video range %d %s", res.Code, res.Body)
	}
}

func TestHTTPMultipartImport(t *testing.T) {
	root, data := interfaceFixture(t)
	handler := (&localAPI{root: root}).handler(7331)
	if _, err := Scan(root, true); err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		filename string
		code     int
	}{{"../escape.3mf", 400}, {"文件+名.3mf", 200}} {
		var body bytes.Buffer
		writer := multipart.NewWriter(&body)
		if err := writer.WriteField("name", "导入"); err != nil {
			t.Fatal(err)
		}
		w, err := writer.CreateFormFile("files", tc.filename)
		if err != nil {
			t.Fatal(err)
		}
		if _, err = w.Write(data); err != nil {
			t.Fatal(err)
		}
		if err = writer.Close(); err != nil {
			t.Fatal(err)
		}
		res := serveRequest(handler, "POST", "/models/import", &body, map[string]string{"X-Forge3D": "1", "Content-Type": writer.FormDataContentType()})
		if res.Code != tc.code {
			t.Fatalf("upload %q %d %s", tc.filename, res.Code, res.Body)
		}
		if tc.code == 200 {
			var m Model
			if err := json.Unmarshal(res.Body.Bytes(), &m); err != nil || m.Number != "035" || len(m.Files) != 1 || m.Files[0].Path != "originals/"+tc.filename {
				t.Fatalf("bad model %s", res.Body)
			}
		}
	}
}
