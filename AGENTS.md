# Developing Forge3D

These instructions apply to the Forge3D source repository. The English guide
installed in a user's model library by `forge3d agent init` lives in
`src/agent/instructions.md`. Edit that template when model management changes.
Never run `agent init` against this checkout to update this file.

## Protect the library

- Test with a temporary library, an explicit `--root` and `serve --port 0`.
  To test defaults, use a temporary `HOME` on macOS or `USERPROFILE` on
  Windows and omit `--root`. Never run write tests against a user's library
  or an existing server.
- Keep root selection in `src/cli.rs`. An explicit `--root` takes precedence
  over the configured root, then `~/Forge3D`. Resolve relative paths before
  changing directories. For `~/Forge3D/Models`, agent setup belongs in the
  parent workspace `~/Forge3D`.
- Treat model files and `model.yaml` as the source of truth. The SQLite index
  is rebuildable. Preserve unknown YAML fields, explicit clears, leading zeros
  in model numbers and the distinction between model notes and file notes.
- Keep original 3MFs intact, including those directly in a model directory.
  Import by copying. Fork independent files into `working/` and keep existing
  `X2D/` copies usable. Only working projects may be opened in a slicer or
  moved to system trash. Never fall back to permanent deletion.
- Use `/` in model-relative paths on both platforms. Reuse the checked directory
  handles, locks and staged writes in `src/platform/fs.rs`, `src/metadata.rs`
  and `src/lock.rs`. Recheck revisions before writing. Reject links and Windows
  reparse points. Never overwrite a fork or upload destination on collision.
- Report completed writes accurately. If a fork succeeds and the slicer fails
  to open, return the created path and warning so a retry opens the same copy.

## Keep interfaces consistent

- Put shared behavior in Rust. Start with `src/scan.rs` for discovery,
  `src/actions.rs` for edits, and `src/import.rs` or `src/uploads.rs` for
  incoming files. Keep OS-specific behavior in `src/platform/` and `src/lock/`.
- When a contract changes, check `src/types.rs`, `src/cli.rs`, `src/server.rs`,
  `src/mcp.rs` and `web/src/library.ts` together. Update affected schemas,
  handlers, clients and tests. Preserve intentional differences in the README
  interface table. Keep MCP stdout reserved for protocol messages.
- Keep HTTP loopback-only. Preserve Host and origin checks, the `X-Forge3D: 1`
  write header and index requirements for model edits. Agent setup works
  before indexing. Bind its confirmation to the preview revision and force
  mode. Preserve unrelated instructions and MCP servers even with `--force`.
- Keep CLI help and output in English. Provide English and Simplified Chinese
  web text in `web/src/messages.ts` or `web/src/dialogMessages.ts`. Localize
  server errors and warnings in Rust. Keep `README.md` (English) and
  `README.zh-CN.md` in sync for user-facing changes.

## Build and verify

Use stable Rust, Node.js 22.12+ and npm. Cargo runs `build.rs` to install
locked web dependencies as needed and embed the Vue UI. Rebuild and restart
the test server after frontend changes. Edit the sources in `web/src/` and
keep generated bundles, binaries and local model data out of Git.

- Add regression tests near the affected Rust module, in `tests/cli.rs` for
  CLI behavior or in `web/smoke.mjs` for browser flows. Cover failed writes
  and stale revisions when changing mutations. Stub desktop launches.
- Run `make test` on macOS. The equivalent checks on both platforms are
  `cargo fmt --all -- --check`, `cargo test --locked` and
  `cargo clippy --locked --all-targets -- -D warnings`.
- For UI or HTTP changes, run `make smoke` on macOS. On Windows, run
  `cargo build --release --locked`, copy `target/release/forge3d.exe` to the
  repository root and run `node web/smoke.mjs`. If Chromium is missing, run
  `npx --no-install playwright-core install chromium` from `web/`.
- Check platform-specific behavior on the affected OS when available. Report
  what was tested and any gaps. CI covers macOS and Windows in
  `.github/workflows/test.yml`.
- Before committing, review `git diff --cached` and run `git diff --cached --check`.
  Keep commits focused and use English messages in the existing Conventional
  Commits style.
