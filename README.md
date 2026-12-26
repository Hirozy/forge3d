# Forge3D

**English** · [简体中文](README.zh-CN.md)

Forge3D manages a local library of 3MF models on macOS and Windows. Find a model by cover or name, reveal it in Finder or File Explorer, and edit working copies in Bambu Studio or OrcaSlicer. Use **Fork** to keep the current version and start an independent copy.

## Install and run

- **macOS** — Open the `.dmg` or extract the `.zip`, drag `Forge3D.app` into Applications and launch it from there.
- **Windows** — Run the NSIS installer (`.exe`) and open Forge3D from the Start menu.

If the app opens in Chinese, select **English** at the bottom of the sidebar. Select **Open library** and choose the folder directly containing your model directories, or an empty folder to start a new library. Forge3D saves the selected path as `root` in the configuration file. Switching libraries leaves files in place.

**An unindexed library opens in read-only preview mode.** Check the directory before selecting **Build index** in the sidebar. This creates `.forge3d/library.db` without moving originals or generating `model.yaml` files for every model. The gallery refreshes automatically while the window is active and no dialog or unsaved edits are pending. If you start an edit or import first, confirm **Build index and continue**. Forge3D checks the selection again and stops if the target changed.

The same application can serve Codex and Claude Code over MCP without opening a window. Use the robot icon next to **Open library** to [set up agents](#set-up-codex-and-claude-code).

### Upgrading Forge3D

**Breaking MCP change.** Tools that target a model now require its UUID string in `id`. Spool IDs and print plate numbers are unchanged. Update scripts to use the ID returned by [`search_models`](#edit-models-through-mcp). In **Set up agents**, select **Force update Forge3D-managed sections** to update the workspace guide. Review the paths before applying. Restart the Forge3D MCP server and refresh the client's tool list.

If you're upgrading from 0.2.x, open the desktop app directly. Forge3D no longer starts a web server or exposes an HTTP API. Your configuration and filament inventory carry over. Check the [model metadata requirements](#library-layout-and-backups) before editing existing models. Language, layout and recent history saved in your browser do not transfer to the app.

### Library and slicer settings

| | macOS | Windows |
| --- | --- | --- |
| Default workspace | `~/Forge3D` | `%USERPROFILE%\Forge3D` |
| Optional configuration | `~/.config/forge3d/config.yaml` | `%USERPROFILE%\.config\forge3d\config.yaml` |
| Desktop preferences | `~/.config/forge3d/desktop.json` | `%USERPROFILE%\.config\forge3d\desktop.json` |
| Default editor lookup | Launch Services by app name | Registry, then standard installation folders |

The library folder must exist. Forge3D uses the folder specified by `--root` first, then `root` in the configuration file, then the default workspace. If the configuration cannot be read, correct the file indicated in the window and click **Retry**. Launching the desktop app again activates its existing window. MCP clients always start separate processes.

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

Install stable Rust with rustup. Run the following commands from the project root. The desktop interface and MCP use the same executable.

On **macOS**, install Xcode with the Metal toolchain.

| Command | Result |
| --- | --- |
| `make build` or `make desktop` | Build the optimized app at `target/release/Forge3D.app`. |
| `make build debug` | Build `target/debug/Forge3D.app`. |
| `make build release` or `make package` | Build the optimized app and package it as a DMG and a ZIP. |
| `make clean` | Remove the Cargo target directory, including generated packages. |

The archives are `target/release/bundle/dmg/Forge3D_<version>_<arch>.dmg` and `target/release/bundle/zip/Forge3D_<version>_<arch>.zip`. Both contain `Forge3D.app`. If you set `CARGO_TARGET_DIR`, builds and cleanup use that directory in place of `target/`.

On **Windows**, use the MSVC Rust toolchain and install Visual Studio Build Tools with the **Desktop development with C++** workload and a Windows SDK.

```powershell
cargo build --release --locked
.\target\release\forge3d.exe
```

To build a per-user installer, install NSIS 3 and run the following command after the release build.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package-windows.ps1
```

The installer is `target/release/bundle/nsis/Forge3D_<version>_<arch>-setup.exe`. On x86-64, `<arch>` is `x64`.

## Browse the library

The app starts in your system language when supported. Use the controls at the bottom of the sidebar to change the language or theme. Forge3D remembers those choices, the layout, sort order, last successful Fork action and window position and size.

Search by name, UUID, author, category, tag or relative file path. You can combine a category, favorites, videos and file status. Filter for working copies, originals only or items that need review. Switch between standard thumbnails, large thumbnails and a list, and sort by name in either direction or by last modification. **Recently opened** lists models successfully opened in a slicer from this desktop app, newest first, separately for each library.

Click a model for a read-only preview. Choose **View details**, double-click the card or press `Enter` to edit. **Back to library** or `Esc` returns to the same selection and scroll position. Save or discard any pending notes first.

With the gallery focused, use the arrow keys to move between models. On macOS, use `⌘F` or `⌘K` to search, `⌘S` to save notes on the detail page, `⌘B` to toggle the sidebar and `⌘I` to toggle the preview panel. On Windows, use `Ctrl` in place of `⌘`.

## Edit a working copy

After building the index, select **Import model** or drop 3MF files into the gallery. Enter a model name and import one or more 3MF files for the same model (1 GiB total). Forge3D creates a [model directory](#library-layout-and-backups) and copies the originals into its `originals/` folder.

1. Open the model's detail page. Files are grouped into original models, working copies, videos, images, other projects and other attachments. Select a project to see its preview and actions. Check filenames carefully because projects with different settings can have identical previews.
2. Select **Fork** on an original or a working copy and name the new file. Choose **Open in Bambu Studio**, **Open in OrcaSlicer**, the file manager, or **Create copy only**. Confirm with **Create copy**.
3. To reopen a working copy, select it and choose **Bambu Studio** or **OrcaSlicer**. Save in the slicer with `⌘S` on macOS or `Ctrl+S` on Windows. If you use **Save As** in the same model's `working/` directory, the new file appears in the list on refresh. If you pinned a preferred working copy, use the open menu on the card or list row to send it directly to either slicer.

Click the preview to browse embedded photos, print plates and attached images. Use the thumbnail strip or arrow keys, then press `Esc` to return. On the detail page you can also edit model information, toggle favorites, choose a cover or pin a preferred working copy. Select a 3MF to see its embedded title, author and plate count. Click the plate count to browse that project's plates separately. **Automatic cover** clears a custom cover even if the file is missing or unreadable.

Forge3D sends only working copies to either slicer. File permissions stay unchanged, so you can still overwrite an original if you open it directly from Finder or File Explorer. **Fork copies only what you have saved to disk.** To keep the current version, fork it before overwriting the working copy. Forge3D has no automatic snapshots or rollback.

## Record changes to a working file

The first line of each working copy’s notes appears under its filename. On the detail page, click **Add notes** or **Edit notes** beside the copy. Forge3D focuses **Working file notes** and shows the file path above the editor. Describe what changed, such as “Enlarged the mounting holes by 0.2 mm and switched to PETG.” Click **Save notes**. To remove the notes, clear the field and save. Return to the model overview to edit **Model notes** separately.

Each working copy has its own notes in `model.yaml`. Saving the project in a slicer keeps its notes. A new fork starts with empty notes. Deleting the file through Forge3D clears its notes, even if you later restore the 3MF from the system trash.

## Delete a working file

Close the project in your slicer first. On the detail page, select the working copy and click its trash icon. Check the relative path and confirm **Move to Trash** on macOS or **Move to Recycle Bin** on Windows. Only the selected 3MF working copy moves to the trash. Originals, attachments and other copies stay in place.

If the file supplied the model cover or was the preferred file, Forge3D clears that setting. Restoring the file from the system trash does not restore those settings. If the file changes before confirmation, reopen its details and check it again.

macOS requires `/usr/bin/trash`. On Windows the library must be on a local fixed drive with a working Recycle Bin. If recycling fails, Forge3D reports the error and never retries with permanent deletion.

## Add originals to an existing model

When a designer publishes an update or a separate part, open the model's detail page and select **Originals** beside **Files**. Choose or drop one or more `.3mf` files, then select **Add originals**. Each file can be up to 1 GiB.

Forge3D checks each file and copies it into the current model's `originals/` folder. The model's metadata, preferred working copy and existing files stay unchanged. If a name is taken, enter a new name and submit again. Only failed files are retried. Use **Fork** to create an editable copy.

## Attach a print video or other files

Open the model's detail page and select **Assets** beside **Files**. Choose or drop one or more files, then select **Add files**. Each file can be up to 4 GiB. Forge3D copies each attachment in chunks and saves it as one complete file in the model's `assets/` folder. The projects and `model.yaml` stay unchanged. Resolve any filename conflicts and submit again to retry only the failed files.

**Images** and **Videos** have separate page controls. Each shows a single thumbnail with file details or a grid of up to two rows per page. Click a thumbnail to open a popup. Press `Esc` to close it. Your selected project and draft notes stay in place.

- In **Images**, use the thumbnail strip or left and right arrow keys to browse image attachments. You can set the displayed photo as the model cover.
- In **Videos**, press `Space` to pause or resume and use the timeline to seek. You can also open a video from the read-only preview panel. Use the speaker button to mute or unmute an audio track. Playback uses AVFoundation on macOS and MediaPlayer on Windows. Format and sound support depend on installed system codecs. Non-fragmented H.264 MP4 files can fall back to silent playback.

| File type | Supported extensions | What you can do |
| --- | --- | --- |
| Print videos | MP4, MOV, M4V, WebM | Thumbnails, playback, seeking and audio when supported by the system |
| Photos | JPG, JPEG, PNG, GIF, WebP, BMP | Preview supported images up to 16 MiB and select a cover |
| Other video and photo formats | AVI, MKV, HEIC, HEIF | Save a copy or reveal the file |
| Documents and archives | PDF, TXT, MD, ZIP | Save a copy or reveal the file |
| Design and print files | STL, STEP, STP, OBJ, DXF, IGES, IGS, PLY, F3D, SCAD, GCODE | Save a copy or reveal the file |

In the photo or video viewer on the detail page, choose **Save as…** to copy an attachment to a new location. Choose a filename that is still available. You can also reveal the original in the file manager. For 3MF files, use **Add originals** on the model page or **Import model** to create a separate model.

## Manage filament and spools

Open **Filaments** and select **Add filament**. Enter the brand, material, color and quantity. You can add up to 100 matching spools at once. Each starts sealed and gets its own number. Select an existing product and choose **Restock** to add spools with its specifications and photos. You can enter an optional price per spool.

The optional **Product code** preserves leading zeros and letter case. Different codes identify separate products even if brand, material and color match. Search by any of these fields and combine the material filter with **Out of stock**. **Out of stock** matches products whose spools are all empty. The MCP filter `status=empty` returns individual empty spools, even when there is other stock.

Select a product to see its specifications, samples and individual spools. The pencil beside the product name edits shared details for all its spools. Editing keeps the same product directory. Forge3D rejects changes that would merge two products.

- **Spools** — Select **Open** when you start using a spool and **Empty** when you finish it. Empty spools appear in gray at the bottom and remain editable. Stock counts include sealed spools and spools in use. Purchase totals include recorded prices for empty spools too. Use one currency throughout the library.
- **Weighing** — Edit the spool and enter the net filament weight in whole grams, excluding the empty spool. Changing the weight sets the date to today. Adjust it to the actual weighing date if needed, or clear the weight and save to remove the reading. Slicing and printing never change stock or estimate remaining weight.
- **Photos** — Select **Add photos** in the product details or **Add samples** when adding a filament. Use thumbnails or the left and right arrow keys to browse. When editing shared details, preview new photos, undo individual selections or mark multiple photos for removal. The first image is the cover and new images appear at the end. Removing a photo detaches it from every matching spool and keeps the file on disk. Select up to 16 JPEG, PNG or WebP files at once, up to 16 MiB and 25 megapixels each and 64 MiB total. If an agent changes the inventory during an edit, review your draft before discarding it and reloading the latest inventory.

Use the trash icon on a spool row to delete just that spool. To delete an entire product, select **Delete filament** in the details. Review the scope before confirming. Deleting the last spool removes the product from inventory. Forge3D excludes deleted spools from stock and purchase totals, reserves their IDs and keeps their records and images on disk. Use **Empty** to retain a used-up spool in the list.

You can also ask an agent with image and local file access to manage stock. For example, "Add the two spools from this receipt. Use the separate photo of my test print as the sample image." The agent reads the receipt and calls the inventory tools. Only the image you choose for the product needs to be saved with the inventory.

## Library layout and backups

Each import creates a folder under the library root using the display name. Forge3D converts path separators and characters such as `:` and `?` to their full-width equivalents in the folder name. It replaces control characters with underscores, trims trailing spaces and periods, and adds an underscore before Windows device names or names starting with `.` or `~`. Long folder names are shortened to fit 255 UTF-8 bytes.

If the folder already exists or the workspace reserves that name, Forge3D adds ` (2)`, ` (3)` and so on. For example, two imports named `Car 1:64` create `Car 1：64/` and `Car 1：64 (2)/`. Both keep the same display name.

Each model has a stable, unique UUID in the `id` field of `model.yaml`. Forge3D discovers existing models by looking for this file in each top-level directory. Directories without it are skipped. Directory names stay the same when you scan the library or edit the display name. Models with a missing, invalid or duplicate ID are read-only.

| Location within a model directory | Purpose |
| --- | --- |
| The model directory itself and `originals/` | Original projects |
| `working/` | Working copies |
| Other subdirectories | Projects appear under Other projects |
| Images and videos anywhere in the model directory, including `assets/` | Attachments |
| `assets/` | Files added from the app and other supported attachments |
| `model.yaml` | Model metadata, the preferred file, fork origins, and working file notes |

Use forward slashes for paths inside a model, such as `working/Color test.3mf`, in YAML and MCP on both platforms. Windows skips reparse points such as junctions and rejects reserved names and alternate data streams. The first Windows edit creates a hidden `.forge3d-write.lock` file at the library root. It can stay there after the program exits.

Back up each model directory, including its `model.yaml`. Forge3D reads the model name and source URL from this file. If the name is missing, it uses the directory name. To regenerate the SQLite index, select **Rebuild index** at the bottom of the sidebar.

Back up the entire `Filaments/` folder in the workspace. For both `~/Forge3D` and `~/Forge3D/Models`, this is `~/Forge3D/Filaments/`. Other libraries use `<library root>/Filaments/`. Forge3D creates a UUID v7 directory per product on first use. Its `filament.yaml` holds the product details and a list of spools with individual status, price and last weighing. Sample images live alongside it. Rebuilding the SQLite index leaves this folder intact.

```text
Forge3D/
  Models/
    Stormbreaker/
      model.yaml
      originals/
      working/
  Filaments/
    019bbb25-e800-7950-bc4c-cca6ac5712a2/
      filament.yaml
      sample.jpg
```

If you have an older `filaments.yaml` and no `Filaments/` folder, the first successful inventory write converts all products and copies their images. The old files stay in place as a backup. Use the new folder for subsequent backups.

## Set up Codex and Claude Code

Click the robot icon (**Set up agents**) next to **Open library** in the sidebar. Check the workspace, model library, application path and proposed file changes. Choose **Apply changes** to write the setup files.

Forge3D saves the absolute path to the running application and the selected library in both clients’ configurations. Each client starts its own copy of Forge3D in MCP mode, passing the library as `--root`. Agents can keep working on that library even after you close the window or switch libraries.

Start a new agent session in the displayed workspace and review any prompts to trust the directory or approve MCP. For a library at `~/Forge3D/Models`, start in `~/Forge3D`. Other libraries use the library directory itself. Setup works before indexing and leaves model files untouched.

| Workspace file | What Forge3D adds |
| --- | --- |
| `AGENTS.md` | English instructions for finding and editing models, recording changes and managing filament inventory |
| `CLAUDE.md` | An `@AGENTS.md` import so both clients share the same instructions |
| `.codex/config.toml` | The project-level `forge3d` MCP server for Codex |
| `.mcp.json` | The project-level `forge3d` MCP server for Claude Code |

An agent with local file access can inspect a 3MF directly. For edits, the guide tells it to create a new working copy with the MCP tool `fork_file`, edit only that copy with local scripts or modeling tools, and reopen it to verify the changes and slicer settings. The agent then calls `get_model` for the latest revision and `set_file_notes` to record the changes on that copy. The original and model-wide notes stay intact.

Repeat setup to restore missing files. By default, matching files stay unchanged and Forge3D skips conflicting instructions or server settings.

After upgrading Forge3D or moving the executable or library, select **Force update Forge3D-managed sections** in the setup dialog. Check the new paths and choose **Apply changes**.

Force mode rewrites the workspace files in place, even when they already match. It replaces the section between `<!-- forge3d:begin -->` and `<!-- forge3d:end -->` in `AGENTS.md` and the entire `forge3d` entry in both MCP configurations. **Custom edits inside those sections are lost.** Keep personal instructions outside the markers. Other servers and instructions are preserved. The `CLAUDE.md` import is added only if missing. Invalid configurations, ambiguous markers and linked files are still skipped.

## Configure MCP manually

For manual setup in Codex, set `command` to the absolute path of the Forge3D application executable and `--root` to the library folder. On Windows, use a TOML literal string for each path, such as `command = 'C:\Apps\Forge3D\forge3d.exe'`. Codex communicates with Forge3D over standard input and output.

```toml
[mcp_servers.forge3d]
command = "/Applications/Forge3D.app/Contents/MacOS/forge3d"
args = ["--root", "/Users/alex/Forge3D/Models", "mcp"]
```

## Desktop and MCP capabilities

The GPUI desktop app and MCP tools share the same Rust core and local data. The app requires an index to edit models or inventory. Preview and agent setup work before indexing. MCP tools can also read and write files without an index.

| Action | Desktop | MCP tool |
| --- | --- | --- |
| Preview or apply agent setup | Sidebar → Set up agents | — |
| Scan or preview | Build index or refresh | `scan_library` with `dry_run: true` for preview |
| Rebuild the index | Sidebar → Rebuild index | — |
| Search or get details | Library | `search_models`, `get_model` |
| Edit metadata or set a preferred file | Model details | `update_model`, `set_preferred_file` |
| Import local projects | Import model | — |
| Fork a project | Fork | `fork_file` |
| Set or clear working file notes | Working file notes | `set_file_notes` |
| Open or reveal a file | Slicer or file manager | `open_file`, `reveal_file` |
| Move a working file to the system trash | Working copy → Trash icon | — |
| Add originals, attach files or save a copy of an attachment | Model details | — |
| Preview images or play videos | Model details | — |
| List or search filament products | Filaments | `list_filaments` |
| Add or restock spools | Filaments | `add_filaments` |
| Update a spool or its shared product details | Filaments | `update_filament` |
| View a sample image | Filament details | Read a path from `images[]` relative to `root` |
| Delete a product or spool | Filaments | `delete_filament` |

### Manage filament through MCP

`list_filaments` returns each product once in `products[]`, with its `product_id`, specifications, ordered `images[]` and individual `spools[]`. The optional `image` field holds the first photo for compatibility. Image indices start at zero. Use `query` to search brand, material, color or code, and `material` to match the full material name ignoring case. The optional `status` filter keeps only matching spools and omits products with no matches.

Use the latest inventory `revision` for writes. In `update_filament`, set `id` to the product's `product_id` string for shared details or the numeric `spools[].id` for one spool's price, status or measurement.

To add spools, send `brand`, `material`, `color`, `quantity` (1–100) and optionally a filament `code` (a string of up to 80 characters, such as `"00123"`) and per-spool `price`. Send only changed fields when editing a spool. Valid `status` values are `unopened`, `in_use` and `empty`. Omitted fields stay unchanged. Send `"measurement":{"grams":245,"date":"2025-03-19"}` to record a weighing. Send `null` for `code`, `measurement` or `price` to clear it. On `METADATA_CONFLICT`, reload the inventory before retrying.

To append photos, pass `image_paths` to `add_filaments` or `update_filament`. Use regular local files with absolute paths or paths relative to the workspace `root` returned by `list_filaments`. On update, `remove_image_indices` detaches the specified zero-based positions before appending new photos. The singular `image_path` replaces just the cover. Send `"remove_image":true` alone with the revision and target to detach the cover.

For `delete_filament`, pass `revision` and `id`. A numeric spool ID removes one spool. A product ID removes all its spools, including those omitted by a status filter.

### Edit models through MCP

Call `search_models` first. Its `query` can include a relative file path such as `working/Variant.3mf`. You can combine it with `category` and `favorite`.

Pass the selected model's `models[].id` UUID string as `id` to `get_model`, `update_model`, `set_preferred_file`, `set_file_notes`, `fork_file`, `open_file` and `reveal_file`. If names repeat, check the returned `dir` and files to identify the right model.

To update metadata, file notes, or the preferred file, include the `revision` returned by the model details request. If you receive `METADATA_CONFLICT`, reload the details and merge your changes.

Call `get_model` and find the working file by its relative `path`. Its optional `files[].notes` field describes the changes to that copy. Call `set_file_notes` with `id`, `path`, `revision`, and `notes`. Pass `""` to clear the notes. The response contains the updated model and revision. The top-level `notes` field belongs to the whole model and is edited with `update_model`.

To open a working copy in OrcaSlicer, pass `"slicer": "orca"` to `open_file` or to `fork_file` with `"after": "open"`. The default is Bambu Studio (`"slicer": "bambu"`).

For a fork, supply `source` and `target` paths relative to the model directory. The optional `after` parameter defaults to `none` and also accepts `open` or `reveal`. Choose another filename if you receive `TARGET_EXISTS`. When `created` is `true`, the copy already exists at the returned `path`. If the application failed to open, retry only the open action.

Omitting `path` when opening a project selects the preferred working copy. If it is unset or missing, Forge3D returns `NO_PREFERRED_FILE`. Omitting `path` when revealing a file opens the model directory in Finder or File Explorer.

## Development and testing

Shared operations live in `crates/core/`. The GPUI desktop interface and MCP server live in `crates/desktop/`. Rebuild and relaunch the app after interface changes.

On macOS, run `make test` for the Rust checks and `make smoke` to verify MCP and native window edits against the same disposable library. The window test requires a desktop session, Python 3 and FFmpeg with libx264 and AAC. On Windows, build the test executable in its own directory and run the same test.

```powershell
cargo build --locked -p forge3d
cargo build --locked -p forge3d --features smoke --target-dir target/smoke
python -B crates/desktop/smoke.py target/smoke/debug/forge3d.exe target/debug/forge3d.exe
```

Run these Rust checks on either platform.

```sh
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p forge3d --all-targets --features smoke -- -D warnings
```

For manual testing, generate a temporary library with `python3 crates/desktop/fixtures.py`. Pass its printed path to the app using `--root`, for example `target/debug/Forge3D.app/Contents/MacOS/forge3d --root "/path/to/test-library"` on macOS or `.\target\release\forge3d.exe --root 'C:\Temp\Forge3D-Test'` on Windows.

Test writes only in a temporary library. To check external saves, edit a working copy and save it. The file count should stay unchanged. Save under a new name to add an entry. Rebuild the index and check that the preferred file and fork origins are still present.
