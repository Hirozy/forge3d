"""Exercise the regular MCP executable on both sides of the GPUI smoke run."""

from contextlib import contextmanager
from itertools import count
import json
import subprocess
from uuid import UUID


@contextmanager
def session(binary, root, env):
    process = subprocess.Popen(
        [binary, "--root", root, "mcp"], cwd=root.parent, env=env,
        stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding="utf-8",
    )
    ids = count(1)

    def exchange(method, params):
        request = dict(jsonrpc="2.0", method=method, params=params)
        if not method.startswith("notifications/"):
            request["id"] = next(ids)
        print(json.dumps(request), file=process.stdin, flush=True)
        if "id" in request:
            reply = json.loads(process.stdout.readline())
            assert reply["id"] == request["id"] and "result" in reply, reply
            return reply["result"]

    def call(name, expected=None, **arguments):
        reply = exchange("tools/call", dict(name=name, arguments=arguments))
        value = json.loads(reply["content"][0]["text"])
        assert reply.get("isError", False) == bool(expected), (name, value)
        if expected:
            assert expected == value["code"], value
        return value

    try:
        exchange("initialize", dict(
            protocolVersion="2025-06-18", clientInfo=dict(name="smoke", version="1"),
            capabilities={},
        ))
        exchange("notifications/initialized", {})
        tools = {t["name"]: t["inputSchema"] for t in exchange("tools/list", {})["tools"]}
        assert set(tools["set_file_notes"]["required"]) == {"id", "path", "notes", "revision"}
        yield call
    finally:
        process.stdin.close()
        try:
            assert process.wait(timeout=5) == 0 and not process.stdout.read()
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()


def note(model, path):
    return next(file.get("notes", "") for file in model["files"] if file["path"] == path)


@contextmanager
def check_notes(binary, root, env):
    original = "originals/Spiral Vase.3mf"
    source = root / "Spiral Vase · 螺旋花瓶" / original
    data = source.read_bytes()
    first, second = "working/Variant.3mf", "working/Smoke.3mf"
    with session(binary, root, env) as call:
        models = call("search_models", query="螺旋花瓶")["models"]
        matches = [m for m in models if m["dir"] == "Spiral Vase · 螺旋花瓶"]
        assert len(matches) == 1
        model_id = matches[0]["id"]
        assert UUID(model_id).version == 5
        initial = call("get_model", id=model_id)
        assert initial["id"] == model_id and "number" not in initial
        assert initial["dir"] == initial["name"] == matches[0]["dir"]
        model_notes = initial["notes"]
        seed = note(initial, first)
        empty = call("set_file_notes", id=model_id, path=first, revision=initial["revision"], notes="")
        assert not note(empty, first)
        restored = call("set_file_notes", id=model_id, path=first, revision=empty["revision"], notes=seed)
        assert note(restored, first) == seed and restored["notes"] == model_notes
        assert not (root / ".forge3d").exists()
        print("PASS unindexed MCP file notes and model isolation")

    yield

    with session(binary, root, env) as call:
        current = call("get_model", id=model_id)
        assert current["dir"] == initial["dir"] and current["id"] == model_id
        imported = call("search_models", query="GPUI Import")["models"]
        assert len(imported) == 1 and imported[0]["dir"] == "GPUI Import"
        assert UUID(imported[0]["id"]) != UUID(model_id) and "number" not in imported[0]
        assert current["notes"] == model_notes
        assert note(current, first) == "外壁加厚\n测试" and note(current, second) == "新版"
        call("set_file_notes", "METADATA_CONFLICT", id=model_id, path=first,
             revision=restored["revision"], notes="stale")
        call("set_file_notes", "INVALID_PATH", id=model_id, path=original,
             revision=current["revision"], notes="original")
        updated = call("update_model", id=model_id, revision=current["revision"], notes="model only")
        assert note(updated, first) == note(current, first) and note(updated, second) == "新版"
        cleared = call("set_file_notes", id=model_id, path=second, revision=updated["revision"], notes="")
        assert cleared["notes"] == "model only" and not note(cleared, second)
        assert note(cleared, first) == note(current, first) and source.read_bytes() == data
        print("PASS MCP → GPUI → MCP, stale revisions, isolated clears and original protection")
