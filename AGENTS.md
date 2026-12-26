# Developing Forge3D

These instructions apply to the Forge3D source repository. The desktop app's
**Set up agents** dialog installs the English guide from
`crates/core/src/agent/instructions.md` in the user's workspace. Edit that
template when model management changes. Never run agent setup against this
checkout to update this file.

## Protect the library

- Test with a temporary library and an explicit `--root`.
  To test defaults, use a temporary `HOME` on macOS or `USERPROFILE` on
  Windows and omit `--root`. Never run write tests against a user's library
  or an existing desktop or MCP session.
- Keep root selection in `crates/core/src/config.rs`. An explicit `--root` takes precedence
  over the configured root, then `~/Forge3D`. Resolve relative paths before
  changing directories. For `~/Forge3D/Models`, agent setup belongs in the
  parent workspace `~/Forge3D`.
- Treat model files and `model.yaml` as the source of truth. The SQLite index
  is rebuildable. Preserve unknown YAML fields, explicit clears, leading zeros
  in model numbers and the distinction between model notes and file notes.
- Keep original 3MFs intact, including those directly in a model directory.
  Import by copying. Fork independent files into `working/`. Only working
  projects may be opened in a slicer or moved to system trash. Never fall
  back to permanent deletion.
- Use `/` in model-relative paths on both platforms. Reuse the checked directory
  handles, locks and staged writes in the core crate's `src/platform/fs.rs`, `src/metadata.rs`
  and `src/lock.rs`. Recheck revisions before writing. Reject links and Windows
  reparse points. Never overwrite a fork or upload destination on collision.
- Report completed writes accurately. If a fork succeeds and the slicer fails
  to open, return the created path and warning so a retry opens the same copy.

## Keep interfaces consistent

- Put shared behavior in `crates/core`. Start with `src/scan.rs` for discovery,
  `src/actions.rs` for edits, and `src/import.rs` or `src/uploads.rs` for
  incoming files. Keep OS-specific behavior in `src/platform/` and `src/lock/`.
- Check core types, `crates/desktop/src/{ipc,mcp}.rs` and `ui/src/desktop.ts`
  when a contract changes. Update affected schemas, handlers, clients and tests.
  Preserve intentional differences in the README interface table. Keep MCP
  stdout reserved for protocol messages and send startup errors to stderr.
- Keep the desktop app local. Use Tauri IPC and the read-only media protocol.
  Do not introduce a network listener or expose arbitrary filesystem paths.
  Preserve index requirements for desktop edits. Agent setup works before
  indexing and points to the running application's absolute path without
  changing `PATH`. Start MCP without opening a window or activating an
  existing desktop session.
  Bind confirmation to the preview revision, executable and force mode.
  Preserve unrelated instructions and MCP servers even with **Force update**.
- Provide English and Simplified Chinese desktop text in
  `ui/src/messages.ts` or `ui/src/dialogMessages.ts`. Localize
  errors and warnings in Rust. Keep `README.md` and `README.zh-CN.md` in sync.

## Build and verify

Use stable Rust, Node.js 22.12+ and npm. Run `npm --prefix ui ci`, then
`node ui/desktop.mjs build` for the release app or `node ui/desktop.mjs build debug`
for a debug build. On macOS, `make build` and `make build debug` handle these
steps. Use `make build release` to also package the macOS app, DMG and ZIP.
Rebuild after frontend changes. Keep the executable under the Cargo
target directory and keep generated bundles, binaries and local library data
out of Git.

- Add regression tests near the affected Rust module, in `crates/desktop/tests/`
  for process behavior or in `ui/smoke.mjs` for desktop flows. Cover failed writes
  and stale revisions when changing mutations. Stub external launches.
- Run `make test` on macOS. Equivalent checks on both platforms are
  `cargo fmt --all -- --check`, `cargo test --workspace --locked` and
  `cargo clippy --workspace --locked --all-targets -- -D warnings`.
- For UI or IPC changes run `make smoke` or `node ui/desktop.mjs smoke`.
  If Chromium is missing, run `npx --no-install playwright-core install chromium`
  from `ui/`. For system WebView checks run `node ui/desktop.mjs native`.
- Check platform-specific behavior on the affected OS when available. Report
  what was tested and any gaps. CI covers macOS and Windows in
  `.github/workflows/test.yml`.
- Before committing, review `git diff --cached` and run `git diff --cached --check`.
  Keep commits focused and use English messages in the existing Conventional
  Commits style.
