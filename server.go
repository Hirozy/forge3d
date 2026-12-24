package main

import (
	"context"
	"crypto/sha256"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"log"
	"net"
	"net/http"
	"os"
	"strconv"
	"strings"
	"sync/atomic"
	"time"
)

func serveHTTP(ctx context.Context, root string, port int) error {
	initial, err := Scan(root, false)
	if err != nil {
		return err
	}
	listener, err := net.Listen("tcp4", net.JoinHostPort("127.0.0.1", strconv.Itoa(port)))
	if err != nil {
		return err
	}
	defer listener.Close()
	port = listener.Addr().(*net.TCPAddr).Port
	api := &localAPI{root: root}
	api.last.Store(initial)
	srv := &http.Server{
		Handler:           api.handler(port),
		ReadHeaderTimeout: 5 * time.Second,
		IdleTimeout:       60 * time.Second,
		MaxHeaderBytes:    64 << 10,
	}
	ctx, cancel := context.WithCancel(ctx)
	defer cancel()
	go api.refreshIndex(ctx)
	done := make(chan struct{})
	go func() {
		defer close(done)
		<-ctx.Done()
		timeout, stop := context.WithTimeout(context.Background(), 10*time.Second)
		defer stop()
		_ = srv.Shutdown(timeout)
	}()
	fmt.Fprintf(os.Stderr, "Forge3D  http://%s/\n%s\n", listener.Addr(), root)
	err = srv.Serve(listener)
	if errors.Is(err, http.ErrServerClosed) {
		<-done
		return nil
	}
	return err
}

type localAPI struct {
	root string
	// Reuse file lists for a burst of image requests. Image and OpenAsset
	// independently validate and open the file relative to the model root.
	last atomic.Pointer[Library]
}

func (a *localAPI) refreshIndex(ctx context.Context) {
	timer := time.NewTicker(3 * time.Second)
	defer timer.Stop()
	for {
		if Indexed(a.root) {
			if l, err := Scan(a.root, true); err != nil {
				log.Printf("Could not refresh the index. %v", err)
			} else {
				a.last.Store(l)
			}
		}
		select {
		case <-ctx.Done():
			return
		case <-timer.C:
		}
	}
}

func (a *localAPI) handler(port int) http.Handler {
	mux := http.NewServeMux()
	mux.Handle("GET /", http.FileServerFS(webFiles()))
	mux.HandleFunc("GET /api/v1/models", a.models)
	mux.HandleFunc("GET /api/v1/models/{number}", func(w http.ResponseWriter, r *http.Request) {
		m, err := details(a.root, r.PathValue("number"))
		reply(w, m, err)
	})
	mux.HandleFunc("GET /api/v1/models/{number}/image", a.media)
	mux.HandleFunc("GET /api/v1/models/{number}/video", a.media)
	mux.HandleFunc("POST /api/v1/scan", a.scan)
	mux.HandleFunc("POST /api/v1/import-org", a.importOrg)
	mux.HandleFunc("POST /api/v1/models/import", a.writable(a.upload))
	mux.HandleFunc("PATCH /api/v1/models/{number}", a.writable(func(w http.ResponseWriter, r *http.Request) {
		var req Patch
		if !readJSON(w, r, &req) {
			return
		}
		m, err := Update(a.root, r.PathValue("number"), req)
		reply(w, m, err)
	}))
	mux.HandleFunc("POST /api/v1/models/{number}/fork", a.writable(func(w http.ResponseWriter, r *http.Request) {
		var req ForkRequest
		if !readJSON(w, r, &req) {
			return
		}
		result, err := Fork(a.root, r.PathValue("number"), req)
		reply(w, result, err)
	}))
	for _, action := range []string{"open", "reveal"} {
		mux.HandleFunc("POST /api/v1/models/{number}/"+action, func(w http.ResponseWriter, r *http.Request) {
			var req struct {
				Path string `json:"path"`
			}
			if !readJSON(w, r, &req) {
				return
			}
			result, err := launchResult(a.root, r.PathValue("number"), req.Path, action)
			reply(w, result, err)
		})
	}
	addr := net.JoinHostPort("127.0.0.1", strconv.Itoa(port))
	local := net.JoinHostPort("localhost", strconv.Itoa(port))
	if port == 80 {
		addr, local = "127.0.0.1", "localhost"
	}
	return http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		h := w.Header()
		if strings.HasPrefix(r.URL.Path, "/api/") {
			h.Add("Vary", "Accept-Language")
			h.Set("Content-Language", responseLanguage(r.Header.Get("Accept-Language")))
		}
		h.Set("X-Content-Type-Options", "nosniff")
		h.Set("Referrer-Policy", "same-origin")
		h.Set("Cross-Origin-Resource-Policy", "same-origin")
		h.Set("Content-Security-Policy", "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; media-src 'self' blob:; frame-ancestors 'none'; base-uri 'none'; object-src 'none'; form-action 'self'")
		origin := r.Header.Get("Origin")
		// No CORS. Cross-origin pages cannot supply a custom header without a
		// successful preflight. Validate Host separately to prevent DNS rebinding.
		if (r.Host != addr && r.Host != local) || (origin != "" && origin != "http://"+r.Host) ||
			(r.Method != http.MethodGet && r.Method != http.MethodHead && r.Header.Get("X-Forge3D") != "1") {
			reply(w, nil, fail("FORBIDDEN", "Use the local Forge3D page for this action.", "请从本机 Forge3D 页面操作"))
			return
		}
		mux.ServeHTTP(w, r)
	})
}

func (a *localAPI) writable(next http.HandlerFunc) http.HandlerFunc {
	return func(w http.ResponseWriter, r *http.Request) {
		if !Indexed(a.root) {
			reply(w, nil, fail("INDEX_REQUIRED", "Read-only preview. Build the index first.", "当前为只读预览，请先建立索引"))
			return
		}
		next(w, r)
		a.last.Store(nil)
	}
}

func readJSON(w http.ResponseWriter, r *http.Request, v any) bool {
	if r.ContentLength == 0 {
		return true
	}
	decoder := json.NewDecoder(http.MaxBytesReader(w, r.Body, 1<<20))
	decoder.DisallowUnknownFields()
	if err := decoder.Decode(v); err != nil || decoder.Decode(new(any)) != io.EOF {
		reply(w, nil, fail("INVALID_REQUEST", "Check the JSON request parameters.", "请检查 JSON 请求参数"))
		return false
	}
	return true
}

func reply(w http.ResponseWriter, value any, err error) {
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	w.Header().Set("Cache-Control", "no-store")
	if err != nil {
		e := asAppError(err)
		status := http.StatusBadRequest
		switch e.Code {
		case "NOT_FOUND":
			status = http.StatusNotFound
		case "FORBIDDEN":
			status = http.StatusForbidden
		case "INDEX_REQUIRED", "AMBIGUOUS", "TARGET_EXISTS", "METADATA_CONFLICT", "NO_PREFERRED_FILE":
			status = http.StatusConflict
		case "IO_ERROR":
			status = http.StatusInternalServerError
		}
		w.WriteHeader(status)
		value = e
	}
	_ = json.NewEncoder(w).Encode(responseValue(w, value))
}

func (a *localAPI) models(w http.ResponseWriter, r *http.Request) {
	l, err := Scan(a.root, false)
	if err != nil {
		reply(w, nil, err)
		return
	}
	a.last.Store(l)
	q := r.URL.Query()
	filter := searchInput{Query: q.Get("query"), Category: q.Get("category"), Favorite: q.Get("favorite") == "true"}
	body, err := json.Marshal(responseValue(w, filter.filter(l)))
	if err != nil {
		reply(w, nil, err)
		return
	}
	w.Header().Set("Content-Type", "application/json; charset=utf-8")
	sendCached(w, r, body)
}

func sendCached(w http.ResponseWriter, r *http.Request, body []byte) {
	tag := fmt.Sprintf("\"%x\"", sha256.Sum256(body))
	w.Header().Set("Cache-Control", "private, no-cache")
	w.Header().Set("ETag", tag)
	if r.Header.Get("If-None-Match") == tag {
		w.WriteHeader(http.StatusNotModified)
		return
	}
	w.Write(body)
}

func (a *localAPI) scan(w http.ResponseWriter, r *http.Request) {
	var req struct {
		DryRun  bool `json:"dry_run"`
		Rebuild bool `json:"rebuild"`
	}
	if !readJSON(w, r, &req) {
		return
	}
	var l *Library
	var err error
	if req.Rebuild && !req.DryRun {
		l, err = Rebuild(a.root)
	} else {
		l, err = Scan(a.root, !req.DryRun)
	}
	if err == nil {
		a.last.Store(l)
	}
	reply(w, l, err)
}

func (a *localAPI) importOrg(w http.ResponseWriter, r *http.Request) {
	req := struct {
		DryRun bool `json:"dry_run"`
	}{true}
	if !readJSON(w, r, &req) {
		return
	}
	if !req.DryRun && !Indexed(a.root) {
		reply(w, nil, fail("INDEX_REQUIRED", "Read-only preview. Build the index first.", "当前为只读预览，请先建立索引"))
		return
	}
	report, err := ImportOrg(a.root, req.DryRun)
	reply(w, report, err)
}
