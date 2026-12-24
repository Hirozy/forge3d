package main

import (
	"bytes"
	"encoding/json"
	"os"
	"path/filepath"
	"strings"
	"testing"
	"unicode"

	"github.com/modelcontextprotocol/go-sdk/mcp"
)

func TestMCPAndCLIWithoutHTTP(t *testing.T) {
	root, _ := interfaceFixture(t)
	ctx := t.Context()
	server := newMCP(root)
	in, out := mcp.NewInMemoryTransports()
	ss, err := server.Connect(ctx, in, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer ss.Close()
	client := mcp.NewClient(&mcp.Implementation{Name: "test", Version: "0"}, nil)
	cs, err := client.Connect(ctx, out, nil)
	if err != nil {
		t.Fatal(err)
	}
	defer cs.Close()
	tools, err := cs.ListTools(ctx, nil)
	if err != nil || len(tools.Tools) != 8 {
		t.Fatalf("tools %#v %v", tools, err)
	}
	schemas, err := json.Marshal(tools.Tools)
	if err != nil || strings.ContainsFunc(string(schemas), func(r rune) bool { return unicode.Is(unicode.Han, r) }) {
		t.Fatalf("expected English tool descriptions and schemas, got %s %v", schemas, err)
	}
	call := func(tool string, args map[string]any, wantErr bool) map[string]any {
		t.Helper()
		res, err := cs.CallTool(ctx, &mcp.CallToolParams{Name: tool, Arguments: args})
		if err != nil {
			t.Fatalf("%s %v", tool, err)
		}
		output, ok := res.StructuredContent.(map[string]any)
		if !ok || res.IsError != wantErr {
			t.Fatalf("%s %+v", tool, res)
		}
		return output
	}
	if info := call("scan_library", map[string]any{"dry_run": true}, false); info["indexed"] != false {
		t.Fatal(info)
	}
	if _, err := os.Stat(filepath.Join(root, ".forge3d")); !os.IsNotExist(err) {
		t.Fatal("MCP preview wrote files")
	}
	args := map[string]any{"number": "034", "source": "A+B.3mf", "target": "working/副本.3mf"}
	if result := call("fork_file", args, false); result["created"] != true || result["after_status"] != "none" {
		t.Fatal(result)
	}
	if result := call("fork_file", args, true); result["code"] != "TARGET_EXISTS" || result["message"] != "A file already exists at working/副本.3mf." {
		t.Fatal(result)
	}
	m := call("get_model", map[string]any{"number": "034"}, false)
	updated := call("update_model", map[string]any{"number": "034", "revision": m["revision"], "tags": []string{"hello"}, "favorite": true}, false)
	call("set_preferred_file", map[string]any{"number": "034", "revision": updated["revision"], "path": "working/副本.3mf"}, false)
	if res := call("update_model", map[string]any{"number": "034", "revision": m["revision"], "favorite": false}, true); res["code"] != "METADATA_CONFLICT" {
		t.Fatal(res)
	}

	var buf bytes.Buffer
	if err := run([]string{"--root", root, "model", "list", "--query", "HELLO", "--favorite", "--json"}, &buf); err != nil {
		t.Fatal(err)
	}
	var l Library
	if err := json.Unmarshal(buf.Bytes(), &l); err != nil || len(l.Models) != 1 || l.Models[0].Preferred != "working/副本.3mf" {
		t.Fatalf("CLI mismatch %s", buf.String())
	}
}
