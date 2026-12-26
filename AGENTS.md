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
  is rebuildable. Preserve unknown YAML fields, explicit clears and the
  distinction between model notes and file notes.
- Discover models by `model.yaml` in top-level directories. Preserve its
  stable UUID `id` across edits, scans and index rebuilds. Missing, invalid
  or duplicate IDs make a model read-only. Use the UUID from `search_models`
  for MCP model operations. Spool IDs and print plate numbers remain numeric.
- Derive a single portable directory name from the display name using the
  helpers in `import.rs`. Append ` (2)`, ` (3)`, etc. on collisions and for
  reserved workspace names.
  Keep the display name intact. Scans and metadata edits leave paths alone.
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
- Check core types, GPUI views and `crates/desktop/src/mcp.rs` when a
  contract changes. Update affected schemas, handlers, clients and tests.
  Preserve intentional differences in the README interface table. Keep MCP
  stdout reserved for protocol messages and send startup errors to stderr.
- Keep the desktop app local. Use the core library's checked file handles
  for media and avoid blocking the GPUI thread during file operations.
  Do not introduce a network listener or expose arbitrary filesystem paths.
  Preserve index requirements for desktop edits. Agent setup works before
  indexing and points to the running application's absolute path without
  changing `PATH`. Start MCP without opening a window or activating an
  existing desktop session.
  Bind confirmation to the preview revision, executable and force mode.
  Preserve unrelated instructions and MCP servers even with **Force update**.
- Provide English and Simplified Chinese desktop text alongside each view
  in `crates/desktop/src/`. Localize errors and warnings in Rust. Keep
  `README.md` and `README.zh-CN.md` in sync.

## Build and verify

Use stable Rust. On macOS, install the Xcode Metal toolchain and run
`make build` or `make build debug` to create `Forge3D.app`. Use
`make build release` to also package the DMG and ZIP. On Windows, build
with `cargo build --release --locked` and package with NSIS 3 via
`scripts/package-windows.ps1`. Rebuild after UI changes. Keep the executable
under the Cargo target directory and keep generated bundles, binaries and
local library data out of Git.

- Add regression tests near the affected Rust module, in `crates/desktop/tests/`
  for process behavior or in `crates/desktop/src/smoke.rs` for desktop flows.
  Cover failed writes and stale revisions when changing mutations. Stub
  external launches.
- Run `make test` on macOS. Equivalent checks on both platforms are
  `cargo fmt --all -- --check`, `cargo test --workspace --locked`,
  `cargo clippy --workspace --locked --all-targets -- -D warnings` and
  `cargo clippy --locked -p forge3d --all-targets --features smoke -- -D warnings`.
- For UI changes run `make smoke` with Python 3 and FFmpeg with libx264 and AAC.
  On Windows run `cargo build --locked -p forge3d`, then
  `cargo build --locked -p forge3d --features smoke --target-dir target/smoke`
  and `python -B crates/desktop/smoke.py target/smoke/debug/forge3d.exe target/debug/forge3d.exe`
  to check both desktop and MCP writes in the same temporary library.
  Keep the smoke driver separate from the regular application.
- Check platform-specific behavior on the affected OS when available. Report
  what was tested and any gaps. CI covers macOS and Windows in
  `.github/workflows/test.yml`.
- Before committing, review `git diff --cached` and run `git diff --cached --check`.
  Keep commits focused and use English messages in the existing Conventional
  Commits style.
