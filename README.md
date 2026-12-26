# Forge3D

**English** · [简体中文](README.zh-CN.md)

Forge3D manages a local library of 3MF models on macOS and Windows. Find a model by cover, name, or number, reveal it in Finder or File Explorer, and edit working copies in Bambu Studio or OrcaSlicer. Use **Fork** to keep the current version and start an independent copy.

## Install and run

- **macOS** — Open the `.dmg`, drag `Forge3D.app` into Applications and launch it from there.
- **Windows** — Run the NSIS installer (`.exe`) and open Forge3D from the Start menu.

Launching Forge3D again brings the existing window to the front. The app includes a command-line executable (CLI) for Codex and Claude Code. Agent setup needs no separate CLI installation or `PATH` changes. For terminal use you can also run the standalone `forge3d` or `forge3d.exe`.

If you see **Open a model library**, click **Choose folder…**. Select the folder directly containing your numbered model directories, or an empty folder to start a new library. To switch later, open **Library settings → Change library folder…**. Forge3D saves the selected path as `root` in the configuration file, which the CLI also reads. Switching libraries leaves files in place.

**An unindexed library opens in read-only preview mode.** Check the directory before selecting **Build index**. This creates `.forge3d/library.db` without moving originals or generating `model.yaml` files for every model. Forge3D automatically refreshes indexed libraries.

### Upgrading from 0.2.x

Starting with 0.3.0, launch the desktop app directly. Forge3D no longer provides `forge3d serve` or an HTTP API. The app opens no listening port. Your configuration, models, filament inventory and SQLite index carry over. Language, layout and recent history saved in your browser do not transfer to the app. To switch existing agent configurations to the bundled CLI, select **Force update** in **Set up agents** and review the paths before applying.

### Library and slicer settings

| | macOS | Windows |
| --- | --- | --- |
| Default workspace | `~/Forge3D` | `%USERPROFILE%\Forge3D` |
| Optional configuration | `~/.config/forge3d/config.yaml` | `%USERPROFILE%\.config\forge3d\config.yaml` |
| Default editor lookup | Launch Services by app name | Registry, then standard installation folders |

The library folder must exist. At startup the app and CLI use `--root` first, then `root` in the configuration file, then the default workspace. Relative CLI import paths start in the directory where you run the command. After resolving the library path, `forge3d mcp` enters the default workspace if it exists.

Forge3D looks up each slicer separately. To override automatic lookup, set the path to that application in `config.yaml`. All fields are optional. For example, on macOS you can use the following settings.

```yaml
root: ~/Forge3D/Models
bambu_studio: /Applications/BambuStudio.app
orca_slicer: /Applications/OrcaSlicer.app
```

On Windows, Forge3D also checks the [per-user and system-wide OrcaSlicer installation folders](https://github.com/OrcaSlicer/OrcaSlicer/blob/main/packaging/windows/orca-slicer.nsi#L68-L81). For custom installations, use the full executable paths in single quotes.

```yaml
bambu_studio: 'D:\Apps\Bambu Studio\bambu-studio.exe'
orca_slicer: 'D:\Apps\OrcaSlicer\orca-slicer.exe'
```

On either platform, `~` refers to the user's home directory. An explicit path takes precedence over automatic lookup. If it is invalid, fix or remove it and retry opening the existing copy.

### Build from source

Install stable Rust with rustup. On macOS, install the Xcode Command Line Tools. On Windows, use the MSVC Rust toolchain and install Visual Studio Build Tools with the **Desktop development with C++** workload and a Windows SDK.

**Standalone CLI** — Run `cargo build --locked --release -p forge3d` from the project root. The resulting `forge3d` or `forge3d.exe` is in `target/release/`. This build needs no Node.js.

**Desktop app** — Also install Node.js 22.12 or later and npm. Windows needs WebView2. See [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). Run these commands from the project root.

```sh
npm --prefix ui ci
node ui/desktop.mjs build
```

The build places `forge3d-desktop` and `forge3d` in `target/release/`, both with an `.exe` extension on Windows. Launch `forge3d-desktop` to open the app. Keep the executables together so agent setup can locate the bundled CLI.

Run `node ui/desktop.mjs package` on the target platform to create a macOS `.app` and `.dmg` or a Windows NSIS installer in `target/release/bundle/`. On macOS, the equivalent Make targets are `make build` for the CLI, `make desktop` for the app and `make package` for distribution.

## Language

On first launch, the app uses Simplified Chinese if the system's preferred language is Chinese. Otherwise it uses English. Switch languages in the upper-right corner. The app remembers your choice.

CLI help, prompts, and errors are always in English. Model names, filenames, and paths retain their original text in both languages.

By default the CLI prints errors and suggestions as plain text on stderr. For scripts, pass `--json` to receive errors as JSON on stderr, including argument errors. A failed command exits with a nonzero status.

## Shell completion

With `forge3d` on your `PATH`, run the line for your shell to enable Tab completion in the current session. To load it on startup, add the same line to the indicated file.

| Shell | Command | Startup file |
| --- | --- | --- |
| Zsh | `source <(forge3d completion zsh)` | `~/.zshrc`, after `compinit` |
| Bash | `source <(forge3d completion bash)` | `~/.bashrc` |
| Fish | `forge3d completion fish \| source` | `~/.config/fish/config.fish` |
| PowerShell | `forge3d completion powershell \| Out-String \| Invoke-Expression` | `$PROFILE` |

If Zsh reports that `compdef` is missing, run `autoload -Uz compinit && compinit` before sourcing the script. Try typing `forge3d file fo` and pressing Tab to complete `fork`.

`forge3d completion <shell>` (also `completions`) prints a script generated from the CLI definitions. It also supports `elvish`. Generation works without a model library. If you save the script to a file, regenerate it after upgrading Forge3D.

## Edit a working copy

To add a model to an empty library, build the index, select **Import model**, enter a name, and select or drop one or more 3MF files for the same model (1 GiB total). Forge3D assigns the next number and copies the originals into the new model's `originals/` directory. Search existing models by name, number, author, or tag, and filter by category or favorites.

1. Open a model in the gallery to see its originals and working copies. Forge3D reads cover images and plate previews from the project. Check filenames carefully because projects with different settings can have identical previews.
2. Select **Fork** on an original or a working copy and name the new file. Choose **Open in Bambu Studio**, **Open in OrcaSlicer**, the file manager, or **Create only**. The app remembers the last choice.
3. To reopen a working copy, select **Bambu Studio** or **OrcaSlicer** next to the file. Save with `⌘S` on macOS or `Ctrl+S` on Windows. Forge3D refreshes automatically. If you use **Save As** in the same model's `working/` directory, the new file appears in the list too.

Click a project thumbnail to browse its plate previews. When a project includes pictures from the designer, you can view them on the model page. Set a preferred working copy to open it directly from the gallery.

Forge3D sends only working copies to either slicer. The gallery's **Open preferred** shortcut uses Bambu Studio. File permissions stay unchanged, so you can still overwrite an original if you open it directly from Finder or File Explorer. **Fork copies only what you have saved to disk.** To keep the current version, fork it before overwriting the working copy. Forge3D has no automatic snapshots or rollback.

## Record changes to a working file

Click a working filename or its **…** button and select **Add change notes**. Describe what you changed, such as “Enlarged the mounting holes by 0.2 mm and switched to PETG.” The file list shows the first two lines. Click the preview to read or edit the full text. To remove the notes, clear the field and save.

Each working copy has its own notes in `model.yaml`. Saving the project in a slicer keeps its notes. A new fork starts with empty notes. Deleting the file through Forge3D clears its notes, even if you later restore the 3MF from the system trash.

## Delete a working file

Close the project in your slicer first. On the model page, click the working filename or its **…** button, then choose **Delete working file**. Check the relative path and confirm **Move to Trash** on macOS or **Move to Recycle Bin** on Windows. Only the selected 3MF working copy moves to the trash. Originals, attachments, and other copies stay in place.

If the file supplied the model cover or was the preferred file, Forge3D clears that setting. Restoring the file from the system trash does not restore those settings. If the file changes before confirmation, reopen its details and check it again.

macOS requires `/usr/bin/trash`. On Windows the library must be on a local fixed drive with a working Recycle Bin. If recycling fails, Forge3D reports the error and never retries with permanent deletion.

## Add originals to an existing model

When a designer publishes an update or a separate part, open the model and select **Add originals** under **Original files**. Choose or drop one or more `.3mf` files, then select **Add**. Each file can be up to 1 GiB.

Forge3D checks each file and copies it into the current model's `originals/` folder. The model number, metadata, preferred working copy and existing files stay unchanged. If a name is taken in `originals/`, enter a new name and select **Retry**. Forge3D retries only files that failed. You can preview each new original and use **Fork** to create an editable copy.

## Attach a print video or other files

Open a model and select **Add files** under **Attachments**. Choose or drop one or more files, then select **Add attachments**. Each file can be up to 4 GiB. Forge3D copies each attachment in chunks and saves it as one complete file in the model's `assets/` folder. The projects and `model.yaml` stay unchanged.

Each video has its own play button. If a filename is already taken, enter a new name in the dialog and select **Retry**. This keeps the existing file and retries only the files that failed.

| File type | Supported extensions | What you can do |
| --- | --- | --- |
| Print videos | MP4, MOV, M4V, WebM | Play and seek if the system supports the codec |
| Photos | JPG, JPEG, PNG, GIF, WebP, BMP | Preview images up to 16 MiB and select a cover |
| Other video and photo formats | AVI, MKV, HEIC, HEIF | Save a copy or reveal the file |
| Documents and archives | PDF, TXT, MD, ZIP | Save a copy or reveal the file |
| Design and print files | STL, STEP, STP, OBJ, DXF, IGES, IGS, PLY, F3D, SCAD, GCODE | Save a copy or reveal the file |

In the photo or video viewer, choose **Save as…** to copy an attachment to a new location. Choose a filename that is still available. You can also reveal the original in the file manager. For 3MF files, use **Add originals** on the model page or **Import model** to create a separate model.

## Manage filament and spools

Open **Filaments** and select **Add spools**. Enter the brand, material, color and quantity. You can add up to 100 matching spools at once. Each starts unopened and gets its own number. Each product appears once, with counts by status. To **Restock**, enter the quantity and optional price. The new spools inherit the specifications and gallery.

The optional **Filament code** identifies a product. You can search by code, and **Restock** fills it in for you. Codes preserve leading zeros and letter case. Different codes appear on separate rows even when the brand, material and color match.

Use the pencil next to **Restock** to edit the shared brand, material, color, code and gallery. Editing any of them updates all its spools and keeps the same product directory. To track a different variant, add it as a new product. Forge3D rejects edits that would merge two existing products.

Expand a product to see one row per spool. Select **Open spool** or **Mark empty** on the corresponding row. Empty spools appear in gray at the bottom of that product’s list and remain editable. The stock count includes unopened spools and spools in use. Select **Out of stock** to find products with no spools left. If you enter prices, use the same currency throughout the library. The purchase total includes all recorded prices, even for empty spools.

Use the pencil on a spool’s row to edit its price, status or weighing. You can enter the net filament weight in whole grams, excluding the empty spool, and the date you weighed it. Forge3D keeps just the last reading. Clear the weight and save to remove it. Slicing and printing never change stock or estimate the remaining weight.

Use **All materials** to filter by the full material name. You can combine it with search and **Out of stock**. Select **Details** or a thumbnail to view the brand, material, color, code and stock counts without opening the editor. The gallery shows photos you or your agent attach. If you see **No sample images yet**, add photos through **Edit filament** or ask your agent to attach them. The open details view refreshes automatically. Browse photos using the thumbnails, arrows or left and right arrow keys.

Select **Add images** when adding or editing a product. Matching spools share one gallery, including future restocks. The first image is the cover. New images appear at the end. Removing a photo detaches it from the gallery and keeps the file on disk. Forge3D copies JPEG, PNG or WebP files up to 16 MiB and 25 megapixels each. Each selection accepts up to 16 files totaling at most 64 MiB.

Use the trash icon on a spool row to delete just that spool. To delete an entire product, open **Details** and select **Delete filament**. Review the scope before confirming. Deleting the last spool removes the product from the inventory. Forge3D excludes deleted spools from stock and purchase totals, reserves their IDs and keeps their records and images on disk. Use **Mark empty** to retain a used-up spool in the list.

You can also ask an agent with image and local file access to manage stock. For example, "Add the two spools from this receipt. Use the separate photo of my test print as the sample image." The agent reads the receipt and calls the inventory tools. Only the image you choose for the product needs to be saved with the inventory.

## Try the CLI with a temporary library

In PowerShell, create the temporary directory with `$demo = New-Item -ItemType Directory (Join-Path $env:TEMP ([guid]::NewGuid()))` and skip the `mktemp` line. Use `.\forge3d.exe` in place of `./forge3d`.

Run these commands from the directory containing the standalone CLI. Replace the download path below with an existing 3MF file. The first import copies it into `001.Sample/originals/` in the temporary library. The file in Downloads stays intact.

```sh
demo=$(mktemp -d)
./forge3d --root "$demo" model import --name Sample "$HOME/Downloads/Sample.3mf"
./forge3d --root "$demo" library scan --dry-run --json
./forge3d --root "$demo" model list --query Sample
./forge3d --root "$demo" model get 001 --json
```

These commands assume the original is named `Sample.3mf`. If yours has a different name, use the `files[].path` value returned by `model get` for `--source`. Run the following commands in the same terminal to create a copy, refresh the index and inspect the updated file list.

```sh
./forge3d --root "$demo" file fork 001 --source "originals/Sample.3mf" --target "working/Color test.3mf"
./forge3d --root "$demo" library scan
./forge3d --root "$demo" model get 001 --json
```

The CLI and MCP server work while the desktop app is closed. Explicit import, fork and update commands can write files even when the app is in preview mode. Use `library scan --dry-run` to preview a scan or `library scan` to build or refresh the index. Run `./forge3d --help` to list commands and `./forge3d model update --help` for options on a particular command.

## Library layout and backups

Each model occupies a directory directly under the library root. Its name starts with at least three digits and a period, as in `034.Stormbreaker`. Keep leading zeros when referring to a model by number.

| Location within a model directory | Purpose |
| --- | --- |
| The model directory itself and `originals/` | Original projects |
| `working/` | Working copies |
| Other subdirectories | Projects appear under Other projects |
| Images and videos anywhere in the model directory, including `assets/` | Attachments |
| `assets/` | Files added from the app and other supported attachments |
| `model.yaml` | Model metadata, the preferred file, fork origins, and working file notes |

Use forward slashes for paths inside a model, such as `working/Color test.3mf`, in YAML, the CLI and MCP on both platforms. Windows skips reparse points such as junctions and rejects reserved names and alternate data streams. The first Windows edit creates a hidden `.forge3d-write.lock` file at the library root. It can stay there after the program exits.

Back up each model directory, including its `model.yaml`. Forge3D reads the model name and source URL from this file. If the name is missing, it uses the directory name without the numeric prefix. Run `library rebuild` to regenerate the SQLite index.

Back up the entire `Filaments/` folder in the workspace. For both `~/Forge3D` and `~/Forge3D/Models`, this is `~/Forge3D/Filaments/`. Other libraries use `<library root>/Filaments/`. Forge3D creates a UUID v7 directory per product on first use. Its `filament.yaml` holds the product details and a list of spools with individual status, price and last weighing. Sample images live alongside it. Rebuilding the SQLite index leaves this folder intact.

```text
Forge3D/
  Models/
    034.Stormbreaker/
  Filaments/
    019bbb25-e800-7950-bc4c-cca6ac5712a2/
      filament.yaml
      sample.jpg
```

If you have an older `filaments.yaml` and no `Filaments/` folder, the first successful inventory write converts all products and copies their images. The old files stay in place as a backup. Use the new folder for subsequent backups.

## Set up Codex and Claude Code

Open **Library settings → Set up agents**. Check the workspace, model library, **Bundled CLI** path and proposed file changes. Choose **Apply changes** to write the setup files.

Forge3D configures both clients with the absolute path to the CLI next to the desktop executable and passes the selected library as `--root`. Agents can keep working on that library even after you quit the app or switch libraries.

You can also run setup with a standalone CLI. In that case the configurations point to the CLI that ran these commands.

```sh
./forge3d agent init --dry-run
./forge3d agent init
```

Start a new agent session in the displayed workspace and review any prompts to trust the directory or approve MCP. For a library at `~/Forge3D/Models`, start in `~/Forge3D`. Other libraries use the library directory itself. Setup works before indexing and leaves model files untouched.

| Workspace file | What Forge3D adds |
| --- | --- |
| `AGENTS.md` | English instructions for finding and editing models, recording changes and managing filament inventory |
| `CLAUDE.md` | An `@AGENTS.md` import so both clients share the same instructions |
| `.codex/config.toml` | The project-level `forge3d` MCP server for Codex |
| `.mcp.json` | The project-level `forge3d` MCP server for Claude Code |

An agent with local file access can inspect a 3MF directly. For edits, the guide tells it to create a new working copy with the MCP tool `fork_file`, edit only that copy with local scripts or modeling tools, and reopen it to verify the changes and slicer settings. The agent then calls `get_model` for the latest revision and `set_file_notes` to record the changes on that copy. The original and model-wide notes stay intact.

Repeat setup to restore missing files. By default, matching files stay unchanged and Forge3D skips conflicting instructions or server settings.

After upgrading Forge3D or moving the executable or library, select **Force update** in the setup dialog. Check the new paths and choose **Apply changes**. The CLI supports the same operation.

```sh
./forge3d agent init --force --dry-run
./forge3d agent init --force
```

Force mode rewrites the workspace files in place, even when they already match. It replaces the section between `<!-- forge3d:begin -->` and `<!-- forge3d:end -->` in `AGENTS.md` and the entire `forge3d` entry in both MCP configurations. **Custom edits inside those sections are lost.** Keep personal instructions outside the markers. Other servers and instructions are preserved. The `CLAUDE.md` import is added only if missing. Invalid configurations, ambiguous markers and linked files are still skipped.

## Configure MCP manually

For manual setup, Codex can launch the MCP server over standard input and output. Replace `command` with the absolute path to your binary and add this entry to your local Codex configuration. It uses your existing library settings. On Windows use a TOML literal string such as `command = 'C:\Tools\forge3d.exe'`.

```toml
[mcp_servers.forge3d]
command = "/Applications/Forge3D.app/Contents/MacOS/forge3d"
args = ["mcp"]
```

## Desktop, CLI and MCP capabilities

All three use the same Rust core and local data. The desktop app calls Rust through Tauri IPC. Build the index before editing models or inventory in the app. Preview, agent setup, CLI commands and MCP tools work without a pre-existing index.

| Action | Desktop | CLI subcommand | MCP tool |
| --- | --- | --- | --- |
| Preview or apply agent setup | Library settings → Set up agents | `agent init`, optionally `--dry-run` | — |
| Scan or preview | Build index or refresh | `library scan`, optionally `--dry-run` | `scan_library` with `dry_run: true` for preview |
| Rebuild the index | Library settings → Rebuild index | `library rebuild` | — |
| Search or get details | Library | `model list`, `model get` | `search_models`, `get_model` |
| Edit metadata or set a preferred file | Model details | `model update`, `model prefer` | `update_model`, `set_preferred_file` |
| Import local projects | Import model | `model import` | — |
| Fork a project | Fork | `file fork` | `fork_file` |
| Set or clear working file notes | Working file details | `file notes` | `set_file_notes` |
| Open or reveal a file | Slicer or file manager | `file open`, `file reveal` | `open_file`, `reveal_file` |
| Move a working file to the system trash | Delete working file | — | — |
| Add originals, attach files or save a copy of an attachment | Model details | — | — |
| Preview images or play videos | Model details | — | — |
| List or search filament products | Filaments | — | `list_filaments` |
| Add or restock spools | Filaments | — | `add_filaments` |
| Update a spool or its shared product details | Filaments | — | `update_filament` |
| View a sample image | Filament details | — | Read a path from `images[]` relative to `root` |
| Delete a product or spool | Filaments | — | `delete_filament` |

### Manage filament through MCP

`list_filaments` returns each product once in `products[]`, with its `product_id`, specifications, ordered `images[]` and individual `spools[]`. The optional `image` field holds the first photo for compatibility. Image indices start at zero. Use `query` to search brand, material, color or code, and `material` to match the full material name ignoring case. The optional `status` filter keeps only matching spools and omits products with no matches.

Use the latest inventory `revision` for writes. In `update_filament`, set `id` to the product's `product_id` string for shared details or the numeric `spools[].id` for one spool's price, status or measurement.

To add spools, send `brand`, `material`, `color`, `quantity` (1–100) and optionally a filament `code` (a string of up to 80 characters, such as `"00123"`) and per-spool `price`. Send only changed fields when editing a spool. Valid `status` values are `unopened`, `in_use` and `empty`. Omitted fields stay unchanged. Send `"measurement":{"grams":245,"date":"2025-03-19"}` to record a weighing. Send `null` for `code`, `measurement` or `price` to clear it. On `METADATA_CONFLICT`, reload the inventory before retrying.

To append photos, pass `image_paths` to `add_filaments` or `update_filament`. Use regular local files with absolute paths or paths relative to the workspace `root` returned by `list_filaments`. On update, `remove_image_indices` detaches the specified zero-based positions before appending new photos. The singular `image_path` replaces just the cover. Send `"remove_image":true` alone with the revision and target to detach the cover.

For `delete_filament`, pass `revision` and `id`. A numeric spool ID removes one spool. A product ID removes all its spools, including those omitted by a status filter.

### Edit models through the CLI and MCP

To update metadata, file notes, or the preferred file, include the `revision` returned by the model details request. If you receive `METADATA_CONFLICT`, reload the details and merge your changes.

For MCP, call `get_model` and find the working file by its relative `path`. Its optional `files[].notes` field describes the changes to that copy. Call `set_file_notes` with `number`, `path`, `revision`, and `notes`. Pass `""` to clear the notes. The response contains the updated model and revision. The top-level `notes` field belongs to the whole model and is edited with `update_model`.

For the CLI, copy the current revision from `forge3d model get 034 --json` and use `forge3d file notes 034 --path "working/Color test.3mf" --revision "<revision>" --notes "Changed the handle to blue PETG"`.

To select OrcaSlicer, use `--slicer orca` with `file open` or `file fork --after open`. For example, `forge3d file open 034 --path "working/Color test.3mf" --slicer orca` opens an existing copy. The corresponding MCP tools accept `"slicer": "orca"` or `"slicer": "bambu"` (default).

For a fork, supply `source` and `target` paths relative to the model directory. The optional `after` parameter defaults to `none` and also accepts `open` or `reveal`. Choose another filename if you receive `TARGET_EXISTS`. When `created` is `true`, the copy already exists at the returned `path`. If the application failed to open, retry only the open action.

Omitting `path` when opening a project selects the preferred working copy. If it is unset or missing, Forge3D returns `NO_PREFERRED_FILE`. Omitting `path` when revealing a file opens the model directory in Finder or File Explorer.

## Development and testing

Shared operations live in `crates/core/`, CLI and MCP in `crates/cli/`, the desktop shell in `crates/desktop/` and the Vue interface in `ui/`. Rebuild and relaunch the app after interface changes.

On macOS run `make test` and `make smoke`. On either platform, build the desktop app as described above before running these Rust checks.

```sh
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
```

On either platform, run `node ui/desktop.mjs smoke` to exercise both languages and Rust operations against a temporary library. If Chromium is missing, run `npx --no-install playwright-core install chromium` from `ui/` first.

Run `node ui/desktop.mjs native` in a desktop session to check the system WebView, model gallery and Agent setup in an isolated window. Pass a local MP4 file as the last argument to also test video playback and seeking. The test copies the video into its temporary library.

Use an isolated temporary library for write tests. To check external saves manually, edit a working copy in the temporary library. Saving over the same file should leave the file count unchanged. Saving under a new name should add an entry. Finally, rebuild the index and check that the preferred file and fork origins are still present.
