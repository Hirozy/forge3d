# Forge3D

**English** · [简体中文](README.zh-CN.md)

Forge3D manages a local library of 3MF models on macOS. Find a model by its cover, name, or number, reveal its files in Finder, and edit working copies in Bambu Studio. Use **Fork** to keep the current version and start an independent copy.

## Install and run

The library directory must already exist. Forge3D uses `--root` first, then `root` in `~/.config/forge3d/config.yaml`, and finally `~/Forge3D`. To create the default directory, run `mkdir -p "$HOME/Forge3D"`. If your models are in `~/Forge3D/Models`, set `root: ~/Forge3D/Models` in the configuration file or run `./forge3d --root "$HOME/Forge3D/Models" serve`. Startup leaves your configuration and file layout unchanged.

If you have the `forge3d` binary, run `./forge3d serve` from its directory. To build from source, install the macOS Command Line Tools, stable Rust via rustup, Node.js 22.12 or later, and npm. Run these commands from the project root.

```sh
make build
./forge3d serve
```

Open the [local gallery](http://127.0.0.1:7331/). The server listens only on the loopback address. If the port is in use, run `./forge3d serve --port 7332`. Press `Ctrl+C` in the terminal to stop it.

The [rust-toolchain.toml](rust-toolchain.toml) file selects stable Rust for this project. Cargo installs the web dependencies with `npm ci` when needed and builds the Vue interface with Vite. Running `cargo build --release --locked` directly produces `target/release/forge3d`.

The binary includes the web interface and SQLite. To run it from any directory, copy it to a directory on your `PATH`, such as `~/.local/bin/`, then run `forge3d serve`.

Both `forge3d serve` and `forge3d mcp` use `~/Forge3D` as their working directory when it exists. Otherwise they keep the directory from which you started them. The CLI resolves relative import paths from the directory where you ran the command.

**The web interface opens an unindexed library in preview mode.** Check the directory before selecting **Build index**. This creates `.forge3d/library.db` without moving originals or generating `model.yaml` files for every model. Forge3D automatically refreshes indexed libraries.

## Language

On your first visit, the web interface uses Simplified Chinese if Chinese is your browser's preferred language. It uses English for all other languages and when no preference is available. The language selector in the upper-right corner saves your choice only in the current browser.

CLI help, prompts, and errors are always in English. Model names, filenames, and paths retain their original text in both languages.

## Edit a working copy

To add a model to an empty library, build the index, select **Import model**, enter a name, and choose one or more local 3MF files. Forge3D assigns the next number and copies the originals into the new model's `originals/` directory. Search existing models by name, number, author, or tag, and filter by category or favorites.

1. Open a model in the gallery to see its originals and working copies. Forge3D reads cover images and plate previews from the project. Check filenames carefully because projects with different settings can have identical previews.
2. Select **Fork** on an original or a working copy and name the new file. Choose whether to open it in Bambu Studio, reveal it in Finder, or just create the copy.
3. Edit the copy in Bambu Studio and save with `⌘S`. The web interface refreshes automatically. If you use **Save As** in the same model's `working/` directory, the new file appears in the list too.

Click a project thumbnail to browse its plate previews. When a project includes pictures from the designer, you can view them on the model page. Set a preferred working copy to open it directly from the gallery.

Forge3D opens only working copies in Bambu Studio. File permissions stay unchanged, so you can still overwrite an original if you open it directly from Finder. **Fork copies only what you have saved to disk.** To keep the current version, fork it before overwriting the working copy. Forge3D has no automatic snapshots or rollback.

## Try the CLI with a temporary library

Replace the download path below with an existing 3MF file. The first import copies it into `001.Sample/originals/` in the temporary library. The file in Downloads stays intact.

```sh
demo=$(mktemp -d)
./forge3d --root "$demo" model import --name Sample "$HOME/Downloads/Sample.3mf"
./forge3d --root "$demo" library scan --dry-run --json
./forge3d --root "$demo" model list --query Sample
./forge3d --root "$demo" model get 001 --json
```

These commands assume the original is named `Sample.3mf`. If yours has a different name, use the `files[].path` value returned by `model get` for `--source`. Run the next commands in the same terminal, then open the [temporary gallery](http://127.0.0.1:7332/) to inspect the copy.

```sh
./forge3d --root "$demo" file fork 001 --source "originals/Sample.3mf" --target "working/Color test.3mf"
./forge3d --root "$demo" library scan
./forge3d --root "$demo" serve --port 7332
```

The CLI and MCP server run independently of the web server. Explicit import, fork, and update commands can write files even when the web interface is in preview mode. Use `library scan --dry-run` to preview a scan or `library scan` to build or refresh the index. Run `./forge3d --help` to list commands and `./forge3d model update --help` for options on a particular command.

## Library layout and backups

Each model occupies a directory directly under the library root. Its name starts with at least three digits and a period, as in `034.Stormbreaker`. Keep leading zeros when referring to a model by number.

| Location within a model directory | Purpose |
| --- | --- |
| The model directory itself and `originals/` | Original projects |
| `working/` and existing `X2D/` directories | Working copies |
| Other subdirectories | Projects appear under Other projects |
| Images and videos anywhere in the model directory, including `assets/` | Attachments |
| `model.yaml` | User metadata, the preferred file, and fork origins, saved as needed |

Back up entire model directories and the optional `3D打印模型列表.org` file at the library root. Forge3D treats the Org file as read-only. Run `library import-org` to preview the import, then add `--apply` to fill in missing model names and source links in YAML. Existing fields stay intact, including values you explicitly cleared. Run `library rebuild` to regenerate the SQLite index.

## Connect via MCP or HTTP

Codex can launch the MCP server over standard input and output. Replace `command` with the absolute path to your binary and add this entry to your local Codex configuration. It uses your existing library settings.

```toml
[mcp_servers.forge3d]
command = "/Users/yourname/Projects/forge3d/forge3d"
args = ["mcp"]
```

The HTTP API runs under `/api/v1` on the web server. Include the `X-Forge3D: 1` header on `POST` and `PATCH` requests. Browser requests must come from the same origin. Use `Accept-Language: zh-CN` for Chinese warnings and error messages or `Accept-Language: en` for English. In the table, `{n}` is the model number.

| Action | MCP tool | HTTP endpoint |
| --- | --- | --- |
| Scan or preview | `scan_library` | `POST /scan` with `{"dry_run":true}` for a preview |
| Search or get details | `search_models`, `get_model` | `GET /models?query=034`, `GET /models/{n}` |
| Edit metadata or set a preferred file | `update_model`, `set_preferred_file` | `PATCH /models/{n}` |
| Fork a project | `fork_file` | `POST /models/{n}/fork` |
| Open or reveal a file | `open_file`, `reveal_file` | `POST /models/{n}/open`, `POST /models/{n}/reveal` |
| Rebuild the index | — | `POST /scan` with `{"rebuild":true}` |
| Import the Org list | — | `POST /import-org` previews by default. Send `{"dry_run":false}` to apply changes. |
| Import local projects | — | `POST /models/import` with `multipart/form-data` fields `name`, `files`, and optional `url` |
| View images or videos | — | `GET /models/{n}/image`, `GET /models/{n}/video` |

Build the index before using HTTP to import files, apply an Org import, edit metadata, or fork a project. For media requests, set the `path` query parameter to a file path relative to the model directory. For images, also set `kind` to `cover`, `plate`, `picture` (designer photo), or `asset` (image attachment). Use the `plate` parameter for the plate number or the 1-based designer photo number.

To update metadata or change the preferred file, include the `revision` returned by the model details request. If you receive `METADATA_CONFLICT`, reload the details and merge your changes.

For a fork, supply `source` and `target` paths relative to the model directory. The optional `after` parameter defaults to `none` and also accepts `open` or `reveal`. Choose another filename if you receive `TARGET_EXISTS`. When `created` is `true`, the copy already exists at the returned `path`. If the application failed to open, retry only the open action.

Omitting `path` when opening a project selects the preferred working copy. If it is unset or missing, Forge3D returns `NO_PREFERRED_FILE`. Omitting `path` when revealing a file opens the model directory in Finder.

## Development and testing

Run `make test` to check Rust formatting, run unit and integration tests, and run Clippy. Cargo type-checks and builds the frontend when its sources change. Run `make ui` to build the frontend on its own. File-writing tests use temporary directories. Tests for launching macOS applications use stand-ins. After frontend changes, run `make build` and restart the server to load the updated web interface.

Run `make smoke` to test English and Chinese desktop and mobile layouts in headless Chromium. The test covers language switching, saved preferences, search, indexing, forks, Save As, metadata edits, favorites, and imports. It starts its own local server and removes its temporary library when done. If Chromium is missing, run `make build`, then `web/node_modules/.bin/playwright-core install chromium`.

To check external saves manually, edit a working copy in the temporary library. Saving over the same file should leave the file count unchanged. Saving under a new name should add an entry. Finally, rebuild the index and check that the preferred file and fork origins are still present.
