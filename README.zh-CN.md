# Forge3D

[English](README.md) · **简体中文**

Forge3D 在 macOS 和 Windows 上管理本地 3MF 模型库。按封面、名称或编号找到模型后，可以在 Finder 或文件资源管理器中定位文件，也可以用 Bambu Studio 或 OrcaSlicer 编辑工作文件。想保留当前版本时，先用 Fork 创建独立副本。

## 安装与启动

可执行文件已包含网页资源和 SQLite。在可执行文件所在的目录打开终端，按系统选择以下命令。第一条命令会在默认模型库目录不存在时创建它。

**macOS**

```sh
mkdir -p "$HOME/Forge3D"
./forge3d serve
```

**Windows PowerShell**

```powershell
New-Item -ItemType Directory -Force "$env:USERPROFILE\Forge3D" | Out-Null
.\forge3d.exe serve
```

打开终端中 **Web UI** 一栏显示的地址，默认为 [http://127.0.0.1:7331/](http://127.0.0.1:7331/)。服务只监听本机回环地址。端口被占用时，可在启动命令末尾加上 `--port 0` 自动选择空闲端口。启动时还会显示版本号、模型库目录、模型数、项目数和索引状态。按 `Ctrl+C` 停止服务。

**首次打开未建索引的库时，网页仅预览。** 确认目录后再选择「建立索引」。此操作创建 `.forge3d/library.db`，不移动原件，也不批量生成 `model.yaml`。已有索引的库会自动刷新。

### 模型库与切片软件设置

| 设置 | macOS | Windows |
| --- | --- | --- |
| 默认工作目录 | `~/Forge3D` | `%USERPROFILE%\Forge3D` |
| 配置文件（可选） | `~/.config/forge3d/config.yaml` | `%USERPROFILE%\.config\forge3d\config.yaml` |
| 自动查找切片软件 | 由系统按应用名查找 | 先查注册表，再查常用安装目录 |

模型库目录必须存在。程序依次采用 `--root`、配置文件中的 `root` 和默认工作目录。`serve` 和 `mcp` 启动时会进入默认工作目录。如果目录不存在，进程沿用启动时所在的目录。CLI 导入文件的相对路径以调用命令时的目录为准。启动时不会改写配置或迁移文件。

Forge3D 会分别查找两款切片软件。需要手动指定时，在 `config.yaml` 中填写对应的应用路径即可。以下是 macOS 配置示例，各项均可省略。

```yaml
root: ~/Forge3D/Models
bambu_studio: /Applications/BambuStudio.app
orca_slicer: /Applications/OrcaSlicer.app
```

Windows 版也会检查 [OrcaSlicer 的个人和全局安装目录](https://github.com/OrcaSlicer/OrcaSlicer/blob/main/packaging/windows/orca-slicer.nsi#L68-L81)。如果安装在其他位置，请填写 `.exe` 文件的完整路径，并用单引号包裹。

```yaml
bambu_studio: 'D:\Apps\Bambu Studio\bambu-studio.exe'
orca_slicer: 'D:\Apps\OrcaSlicer\orca-slicer.exe'
```

两个系统都可在配置中用 `~` 指代用户主目录。手动指定的路径优先。如果路径无效，请修正或删除这一项，再打开已有副本。

### 从源码构建

两个系统都需要通过 rustup 安装稳定版 Rust，并安装 Node.js 22.12 或更高版本和 npm。macOS 需要命令行开发工具。Windows 使用 MSVC 版 Rust，还需要安装 Visual Studio 生成工具，勾选「使用 C++ 的桌面开发」和 Windows SDK。

在项目根目录运行 `cargo build --release --locked`。Cargo 会按需运行 `npm ci` 安装前端依赖，再用 Vite 构建 Vue 界面。生成的可执行文件位于 `target/release/`，可复制到常用目录或 `PATH` 中的目录。macOS 也可以运行 `make build`，构建后会自动把程序复制到项目根目录。

## 界面语言

首次打开网页时，若浏览器的首选语言是中文，界面显示简体中文。其他语言或未设置首选语言时，界面显示英文。可在网页右上角切换语言，选择只保存在当前浏览器中。

命令行（CLI）的帮助、提示和错误信息始终使用英文。切换界面语言不会翻译模型名称、文件名或路径。

默认情况下，CLI 将错误和建议以纯文本写入标准错误输出（stderr）。脚本可加上 `--json`，从 stderr 读取 JSON 格式的错误，包括参数解析错误。命令失败时返回非零退出码。

`forge3d serve` 将启动信息写入 stderr，标准输出（stdout）保持为空。脚本可运行 `forge3d serve --port 0 --json`，服务就绪时从 stderr 读取一行 JSON。取出 `ready` 事件中的 `url` 即可获得实际访问地址。该事件还包含 `version`、`root`、`indexed`、`models` 和 `projects`。

## Shell 自动补全

确保 `forge3d` 在 `PATH` 中，执行对应命令即可在当前终端启用 Tab 补全。要在每次启动时自动加载，将同一条命令加入对应的配置文件。

| Shell | 启用命令 | 配置文件 |
| --- | --- | --- |
| Zsh | `source <(forge3d completion zsh)` | `~/.zshrc`，放在 `compinit` 之后 |
| Bash | `source <(forge3d completion bash)` | `~/.bashrc` |
| Fish | `forge3d completion fish \| source` | `~/.config/fish/config.fish` |
| PowerShell | `forge3d completion powershell \| Out-String \| Invoke-Expression` | `$PROFILE` |

如果 Zsh 提示找不到 `compdef`，请先运行 `autoload -Uz compinit && compinit`，再加载补全脚本。输入 `forge3d file fo` 后按 Tab，即可补全为 `forge3d file fork`。

`forge3d completion <shell>`（也可用 `completions`）从 CLI 命令定义生成脚本，还支持 `elvish`。生成脚本无需模型库。如果将脚本保存到文件，升级 Forge3D 后请重新生成。

## 从原件开始编辑

空库建好索引后，选择「导入模型」，填写模型名称并选取一个或多个本机 3MF 文件。Forge3D 分配下一个编号，将原件复制到新模型的 `originals/` 目录。已有模型可按名称、编号、作者或标签搜索，也可按分类和收藏筛选。

1. 在图库中打开模型，查看原始文件和工作文件。封面和打印盘预览来自工程内嵌图片，参数不同的工程也可能显示相同的图片，请核对文件名。
2. 对原件或已有工作文件执行 Fork，输入副本文件名。可以选用 Bambu Studio 或 OrcaSlicer 打开副本，也可以在文件管理器中显示副本，或仅创建文件。浏览器会记住上次选择。
3. 再次编辑时，点击工作文件旁的「Bambu Studio」或「OrcaSlicer」。macOS 按 `⌘S` 保存，Windows 按 `Ctrl+S` 保存。网页会自动刷新。另存到同一模型的 `working/` 目录后，新文件也会出现在列表中。

点击工程缩略图可查看各打印盘的预览图。工程中有作者提供的展示图时，也可在模型详情页浏览。将常用的工作文件设为推荐文件后，可从图库直接打开它。

无论选择哪款切片软件，Forge3D 都只会用它打开工作副本。图库的「打开推荐」默认使用 Bambu Studio。Forge3D 不修改原件的系统权限。通过 Finder 或文件资源管理器自行打开原件后仍可覆盖它。**Fork 只复制已经保存到磁盘的内容。** 覆盖工作文件前若要保留旧版，请先创建副本。程序没有自动快照或回滚功能。

## 记录工作文件的改动

点击工作文件名或旁边的「…」，选择「添加文件备注」，写下这份副本改了什么，例如「安装孔扩大 0.2 mm，耗材改为 PETG」。文件列表显示前两行，点击备注可查看全文或编辑。清空内容并保存即可移除备注。

每个工作文件都有独立的备注，保存在 `model.yaml` 中。在切片软件中保存同一文件后，备注仍会保留。新 Fork 的副本从空备注开始。通过 Forge3D 删除工作文件时，备注也会清除，之后从系统废纸篓或回收站还原 3MF 时无法恢复备注。

## 删除工作文件

先在切片软件中关闭工程。在模型详情页点击工作文件名或旁边的「…」，选择「删除工作文件」。核对相对路径后，在 macOS 上点击「移到废纸篓」，在 Windows 上点击「移到回收站」。此操作只会移走选中的 3MF 工作文件，原始文件、附件和其他副本都保留。

如果该文件是推荐文件或指定封面，Forge3D 会清除相应设置。从系统废纸篓或回收站还原文件后，需要重新设置。若文件在确认前发生变化，请重新打开文件信息并核对。

macOS 需要系统工具 `/usr/bin/trash`。Windows 上的模型库须位于支持回收站的本地固定磁盘。系统回收失败时，Forge3D 会提示错误，不会改为永久删除。

## 向已有模型追加原始文件

作者发布新版或补充零件后，打开模型详情页，在「原始文件」区点击「追加原始文件」。选择或拖入一个或多个 `.3mf` 文件，再点击「追加」。单个文件最大 1 GiB。

Forge3D 逐个检查文件，将通过检查的原件复制到当前模型的 `originals/` 目录。模型编号、模型信息、推荐工作文件和已有文件都保持不变。如果 `originals/` 中已有同名文件，在弹窗中输入新文件名，再点「重试」。已成功追加的文件不会重复上传。点击新原件的缩略图可查看预览，需要编辑时用 Fork 创建工作副本。

## 添加打印视频等附件

打开模型详情页，在「附件」区点击「添加附件」。选择或拖入一个或多个文件，点击「上传」。每个文件最大 4 GiB。Forge3D 在传输过程中分块写入磁盘，每个附件最终都保存为当前模型 `assets/` 目录下的一个完整文件。原有工程和 `model.yaml` 保持不变。

每段可预览的视频都有独立的播放按钮。遇到重名时，在上传窗口输入新文件名，再点「重试」。已有文件不会被覆盖，上传成功的文件也不会重复提交。

| 类型 | 支持的扩展名 | 可用操作 |
| --- | --- | --- |
| 打印视频 | MP4、MOV、M4V、WebM | 浏览器支持相应编码时，可播放和拖动进度条 |
| 照片 | JPG、JPEG、PNG、GIF、WebP、BMP | 预览不超过 16 MiB 的图片，指定封面 |
| 其他视频和照片 | AVI、MKV、HEIC、HEIF | 下载或在文件管理器中定位 |
| 文档和压缩包 | PDF、TXT、MD、ZIP | 下载或在文件管理器中定位 |
| 设计和打印文件 | STL、STEP、STP、OBJ、DXF、IGES、IGS、PLY、F3D、SCAD、GCODE | 下载或在文件管理器中定位 |

在图片和视频预览窗口中也可以下载或定位原文件。添加 3MF 工程时，可在已有模型中选择「追加原始文件」，也可通过「导入模型」创建独立模型。

## 管理耗材和料卷

打开「耗材库」，点击「耗材入库」，填写品牌、材质、颜色和数量。同款耗材一次最多入库 100 卷，每卷都有独立编号，初始状态为「未开封」。每款耗材只占一行，按状态显示卷数。点击「补货」只需填数量和可选的购入价，新料卷会沿用同款的规格和示例图。

「耗材编码」为选填项，用于标识产品。可以按编码搜索，补货时会自动带入。编码保留前导零和字母大小写。品牌、材质和颜色相同但编码不同的耗材会分行显示。

点击「补货」旁的铅笔图标，可以编辑同款耗材共享的品牌、材质、颜色、编码和示例图。修改这些信息时，所有料卷同步更新，产品目录保持不变。购买不同款式时，请单独入库。如果修改后会与另一款已有耗材重复，Forge3D 会提示核对，避免合并库存。

展开一款耗材后，每卷单独显示一行。可以在对应行点击「开封」或「标记耗尽」。已耗尽的料卷会移到该款耗材的列表末尾，整行置灰，仍可编辑。库存只统计未开封和使用中的料卷。点击「已无库存」可以找出已经用完的耗材。每卷购入价可以留空。填写时请统一币种，购入金额会合计所有已填价格，包括已耗尽的料卷。

点击每行右侧的铅笔图标，可以修改该卷的购入价、状态和称重记录。需要称重时，扣除空盘重量，按整克填写耗材净重和称重日期。Forge3D 只保留最近一次实测记录，清空净重并保存即可移除。切片和打印不会自动扣减库存，也不会推算剩余克数。

在「全部耗材类型」中选择完整的材质名称，可同时使用搜索和「已无库存」筛选。点击「详情」或缩略图即可查看品牌、材质、颜色、编码和各状态的卷数。图库只展示你或 Agent 关联的图片。如果看到「暂无示例图」，可以在「编辑耗材」中添加图片，或让 Agent 关联你提供的图片。已打开的详情页会自动刷新。通过缩略图、切换按钮或键盘左右方向键浏览图片。

入库或编辑耗材时，点击「添加图片」可一次选择多张耗材照片或打印色卡。同款耗材共用图库，补货时自动沿用。第一张图片为封面，新图追加到末尾。移除图片后，磁盘上的副本仍会保留。支持 JPEG、PNG 和 WebP，每张不超过 16 MiB、2500 万像素。每次最多上传 16 张，合计不超过 64 MiB。

点击料卷行右侧的垃圾桶可删除单卷。在「耗材详情」中点击「删除耗材」可删除整款。确认前请核对删除范围。删除最后一卷后，该款耗材会从库存中移除。已删除的料卷不计入库存和购入金额，编号不再分配，记录和图片仍保留在磁盘上。用完的料卷可选择「标记耗尽」保留在列表中。

也可以让能读图并访问本地文件的 Agent 管理库存。例如「把订单里的两卷耗材入库，用我另外发的打印色卡作为示例图」。Agent 负责识别订单并调用库存工具，只有指定的示例图需要存入耗材库。

## 用临时库试用命令行

在 PowerShell 中，先用 `$demo = New-Item -ItemType Directory (Join-Path $env:TEMP ([guid]::NewGuid()))` 创建临时目录，跳过示例中的 `mktemp` 命令，并把 `./forge3d` 换成 `.\forge3d.exe`。

将下方示例路径换成本机已有的 3MF 文件。首次导入会把原件复制到临时库中的 `001.样例/originals/`，下载目录中的原件保持不变。

```sh
demo=$(mktemp -d)
./forge3d --root "$demo" model import --name 样例 "$HOME/Downloads/样例.3mf"
./forge3d --root "$demo" library scan --dry-run --json
./forge3d --root "$demo" model list --query 样例
./forge3d --root "$demo" model get 001 --json
```

以下命令假设原件名为 `样例.3mf`。若文件名不同，用 `model get` 返回的 `files[].path` 替换 `--source` 的值。在同一终端运行后，打开[临时库](http://127.0.0.1:7332/)检查副本。

```sh
./forge3d --root "$demo" file fork 001 --source "originals/样例.3mf" --target "working/配色试验.3mf"
./forge3d --root "$demo" library scan
./forge3d --root "$demo" serve --port 7332
```

CLI 和 MCP 无须启动网页。即使网页处于预览模式，显式调用导入、Fork 或更新命令也会写文件。`library scan --dry-run` 只预览，`library scan` 建立或刷新索引。运行 `./forge3d --help` 查看命令列表。要了解某条命令的选项，可在命令后加 `--help`，例如 `./forge3d model update --help`。

## 目录与备份

库根目录下的模型目录名以至少三位数字和英文句点开头，例如 `034.暴风战斧`。编号保留前导零。

| 模型目录内的位置 | 用途 |
| --- | --- |
| 根目录和 `originals/` | 原始工程 |
| `working/` | 工作文件 |
| 其他子目录 | 工程归入「其他工程」 |
| 模型目录及其子目录（包括 `assets/`）中的图片和视频 | 附件 |
| `assets/` | 网页上传的文件和其他受支持的附件 |
| `model.yaml` | 保存模型信息、推荐文件、Fork 来源和工作文件备注 |

在两个系统上，YAML、CLI、MCP 和 HTTP 中的模型内路径都用正斜杠分隔，例如 `working/配色试验.3mf`。Windows 会跳过目录联接等重解析点，拒绝保留设备名和备用数据流。首次在 Windows 上编辑模型库时，程序会在库根目录创建隐藏文件 `.forge3d-write.lock`，用于协调多个进程的写入。退出后可保留该文件。

备份时保留每个模型的完整目录，包括 `model.yaml`。Forge3D 从该文件读取模型名称和来源链接。未设置名称时，程序使用去掉编号前缀的目录名。运行 `library rebuild` 可重建 SQLite 索引。

请完整备份工作目录下的 `Filaments/`。模型库位于 `~/Forge3D` 或 `~/Forge3D/Models` 时，耗材都存放在 `~/Forge3D/Filaments/`。其他模型库使用 `<模型库根目录>/Filaments/`。每款耗材首次入库时，Forge3D 会创建一个以 UUID v7 命名的目录。其中的 `filament.yaml` 保存产品信息和料卷列表，逐卷记录状态、购入价和最近一次实测重量。可选的示例图保存在同一目录。重建 SQLite 索引不会改动耗材目录。

```text
Forge3D/
  Models/
    034.Stormbreaker/
  Filaments/
    019bbb25-e800-7950-bc4c-cca6ac5712a2/
      filament.yaml
      sample.jpg
```

如果已有旧版 `filaments.yaml` 且还没有 `Filaments/` 目录，首次成功写入库存时会自动转换所有耗材并复制示例图。旧文件留在原处作为备份。此后请备份新目录。

## 初始化 Codex 和 Claude Code

打开「模型库设置」→「初始化 Agent」，核对工作目录、模型库、程序路径和待修改的文件。点击「确认初始化」后才会写入。也可通过命令行先预览，再初始化。

```sh
./forge3d agent init --dry-run
./forge3d agent init
```

在页面显示的工作目录里启动新会话，按客户端提示确认目录信任和 MCP 授权。模型库位于 `~/Forge3D/Models` 时，从 `~/Forge3D` 启动 Agent。其他模型库直接使用模型库目录。初始化无须先建索引，也不会修改模型文件。

| 工作目录中的文件 | Forge3D 添加的内容 |
| --- | --- |
| `AGENTS.md` | 英文操作说明，涵盖查找和编辑模型、记录改动及管理耗材库存 |
| `CLAUDE.md` | 通过 `@AGENTS.md` 引用同一份说明 |
| `.codex/config.toml` | Codex 的项目级 `forge3d` MCP 服务配置 |
| `.mcp.json` | Claude Code 的项目级 `forge3d` MCP 服务配置 |

有本地文件访问权限的 Agent 可以直接读取和分析 3MF。需要修改时，指南要求 Agent 先通过 MCP 的 `fork_file` 创建工作副本，再用本地脚本或建模工具直接编辑这份副本。保存后，Agent 会重新打开文件，核对改动和切片设置，再调用 `get_model` 获取最新版本号，通过 `set_file_notes` 将改动记在这份副本上。原件和模型的整体备注保持不变。

重复初始化可以补齐缺失的文件。默认情况下，内容相同的文件保持不变，遇到操作说明或同名 MCP 服务配置冲突时会跳过对应文件。

升级 Forge3D、移动程序或模型库后，可以在初始化窗口勾选「强制更新」，核对新路径，再点击「确认初始化」。命令行也支持先预览，再强制更新。

```sh
./forge3d agent init --force --dry-run
./forge3d agent init --force
```

强制更新会在原目录重写文件，即使内容相同也会写入。更新范围包括 `AGENTS.md` 中 `<!-- forge3d:begin -->` 和 `<!-- forge3d:end -->` 之间的说明，以及两份 MCP 配置中的整个 `forge3d` 条目。**这些位置的手动修改会被覆盖。** 请将个人说明写在标记之外。其他说明和 MCP 服务都会保留，`CLAUDE.md` 中缺少引用时才会补上。配置格式错误、标记不完整或重复、文件存在链接时仍会跳过。

## 接入 MCP 和 HTTP API

如需手动配置，Codex 可通过标准输入输出启动 MCP 服务。将示例中的 `command` 换成可执行文件的绝对路径，再添加到本机 Codex 配置中。以下配置沿用本机的模型库设置。在 Windows 上可用单引号包裹路径，例如 `command = 'C:\Tools\forge3d.exe'`。

```toml
[mcp_servers.forge3d]
command = "/Users/yourname/Projects/forge3d/forge3d"
args = ["mcp"]
```

网页服务的 HTTP 接口以 `/api/v1` 为前缀。`POST` 和 `PATCH` 请求需要带上 `X-Forge3D: 1` 请求头，浏览器请求须同源。若要接收中文警告和错误信息，使用 `Accept-Language: zh-CN`。若要接收英文信息，使用 `Accept-Language: en`。表中的 `{n}` 为模型编号。

| 用途 | MCP 工具 | HTTP 接口 |
| --- | --- | --- |
| 预览或初始化 Agent | — | 先用 `GET /agent/init` 预览，再通过 `POST /agent/init` 提交预览返回的 `revision`。强制更新时，预览需带上 `?force=true`，提交时在请求体中加上 `"force": true`。 |
| 扫描或预览 | `scan_library` | `POST /scan`，预览传 `{"dry_run":true}` |
| 搜索、查看详情 | `search_models`、`get_model` | `GET /models?query=034`、`GET /models/{n}` |
| 编辑、设置推荐 | `update_model`、`set_preferred_file` | `PATCH /models/{n}` |
| 创建副本 | `fork_file` | `POST /models/{n}/fork` |
| 设置或清空工作文件备注 | `set_file_notes` | `POST /models/{n}/file-notes` |
| 将工作文件移到系统废纸篓或回收站 | — | `POST /models/{n}/trash` |
| 打开、定位 | `open_file`、`reveal_file` | `POST /models/{n}/open`、`POST /models/{n}/reveal` |
| 重建索引 | — | `POST /scan`，传 `{"rebuild":true}` |
| 查看或搜索耗材 | `list_filaments` | `GET /filaments` 返回全部库存 |
| 批量入库同款耗材 | `add_filaments` | `POST /filaments` |
| 更新单卷耗材或同款共享信息 | `update_filament` | `PATCH /filaments/{id}` |
| 查看耗材示例图 | 以 `root` 为根目录读取 `images[]` 中的路径 | `GET /filaments/{id}/image?index=0` |
| 删除整款耗材或单卷 | `delete_filament` | `DELETE /filaments/{id}` |
| 导入本机工程 | — | `POST /models/import`，使用 `multipart/form-data` 提交 `name`、`files` 和可选的 `url` |
| 追加原始文件 | — | `POST /models/{n}/originals`，使用 `multipart/form-data` 的 `file` 字段，每次提交一个 3MF 原件 |
| 上传附件 | — | `POST /models/{n}/assets`，使用 `multipart/form-data` 的 `file` 字段，每次提交一个文件 |
| 下载附件 | — | `GET /models/{n}/download?path=assets/print.mp4` |
| 查看图片和视频 | — | `GET /models/{n}/image`、`GET /models/{n}/video` |

通过 HTTP 导入工程、上传附件、更新模型、创建副本或删除工作文件前，须先建立索引。下载附件、查看图片或视频时，查询参数 `path` 使用模型内的相对路径。图片还需指定 `kind`，可选 `cover`（封面）、`plate`（打印盘）、`picture`（作者展示图）或 `asset`（图片附件）。用 `plate` 参数指定盘号或从 1 开始的展示图序号。

Web 和 MCP 的库存结果按款返回，`products[]` 中每款耗材只出现一次，包含 `product_id`、规格、有序图库 `images[]` 和料卷列表 `spools[]`。为兼容旧版，`image` 仍返回第一张图片。图片序号从 0 开始，省略时返回封面。调用 `list_filaments` 时，可用 `query` 搜索品牌、材质、颜色或编码，用 `material` 匹配完整的材质名称，忽略大小写。指定 `status` 时，只返回符合该状态的料卷，省略没有匹配料卷的款式。

写入时传回最新的库存 `revision`。使用 `update_filament` 或 HTTP PATCH 时，修改共享资料请将 `id` 设为耗材的 `product_id` 字符串。修改单卷的购入价、状态或称重时，使用数字编号 `spools[].id`。MCP 无须启动网页或建立索引。通过 HTTP 修改库存前须先建立索引，并传入 `GET /filaments` 返回的 `revision`。

入库时传入 `brand`、`material`、`color`、`quantity`（1 至 100），还可填写耗材编码 `code`（最多 80 个字符的字符串，如 `"00123"`）和每卷购入价 `price`。更新单卷时只传入要修改的字段。`status` 可取 `unopened`、`in_use` 或 `empty`。称重时可传 `"measurement":{"grams":245,"date":"2025-03-19"}`。将 `code`、`measurement` 或 `price` 设为 `null` 可清空对应记录。遇到 `METADATA_CONFLICT` 时请重新读取库存并核对后再试。

通过 MCP 追加图片时，给 `add_filaments` 或 `update_filament` 传入 `image_paths`，填写本地普通文件的绝对路径，或相对于 `list_filaments` 返回的工作目录 `root` 的路径。HTTP 只接受文件上传。使用 `multipart/form-data`，将 JSON 放入 `data` 字段，每张图片单独使用一个 `images` 字段。更新时可用 `remove_image_indices` 指定要移除的图片序号，从 0 开始，先移除再追加。MCP 的 `image_path` 或 HTTP 的 `image` 仅替换封面。移除封面时，除版本和目标外仅传入 `"remove_image":true`。

调用 `delete_filament` 时传入 `revision` 和 `id`。使用 HTTP DELETE 时，在 JSON 请求体中传入 `revision`。使用数字料卷编号只删除单卷。使用耗材的 `product_id` 会删除该款全部料卷，包括被状态筛选隐藏的料卷。

调用 `/trash` 时，将文件的 `path`、`modified`、`size` 和模型的 `revision` 放入 JSON 请求体。收到 `FILE_CHANGED` 或 `METADATA_CONFLICT` 时，重新读取详情并请用户确认。成功响应中若有警告，说明文件已移走，请按提示处理，避免重复提交。

更新模型信息、文件备注或推荐文件时，传回详情中的 `revision`。遇到 `METADATA_CONFLICT` 时，重新读取详情并合并修改。

通过 MCP 调用 `get_model`，按相对路径 `path` 找到工作文件。可选字段 `files[].notes` 记录这份副本的改动。调用 `set_file_notes` 时传入 `number`、`path`、`revision` 和 `notes`，将 `notes` 设为 `""` 即可清空。成功后返回更新后的模型和新版本号。顶层 `notes` 是整个模型的备注，由 `update_model` 更新。

HTTP 接口使用相同字段，模型编号放在 URL 中。使用 CLI 时，先从 `forge3d model get 034 --json` 复制当前的 `revision`，再执行 `forge3d file notes 034 --path "working/配色试验.3mf" --revision "<revision>" --notes "手柄改为蓝色 PETG"`。

要指定 OrcaSlicer，在 `file open` 或 `file fork --after open` 命令中加上 `--slicer orca`。例如，`forge3d file open 034 --path "working/配色试验.3mf" --slicer orca` 会打开已有副本。对应的 HTTP 和 MCP 接口接受 `"slicer": "orca"` 或 `"slicer": "bambu"`，默认使用 Bambu Studio。

Fork 使用模型内的相对路径 `source` 和 `target`。可选参数 `after` 默认为 `none`，也可传 `open` 或 `reveal`。收到 `TARGET_EXISTS` 时另选文件名。若结果中 `created` 为 `true`，副本已保存在返回的 `path`，打开失败时只需重试打开。

打开工程时省略 `path`，程序只尝试打开推荐工作文件。若未指定推荐文件或文件已缺失，程序返回 `NO_PREFERRED_FILE`。定位文件时省略 `path`，程序会打开模型目录。

## 开发与验证

两个系统都可运行 `cargo fmt --all -- --check`、`cargo test --locked` 和 `cargo clippy --locked --all-targets -- -D warnings`。macOS 也可直接运行 `make test`。文件写入测试使用临时目录，桌面操作测试检查启动参数，不打开真实应用。修改前端后请重新构建程序并重启服务。

把发布版可执行文件复制到项目根目录，运行 `node web/smoke.mjs`，即可在无头 Chromium 中验证中英文网页的桌面和手机布局。macOS 也可运行 `make smoke`。若缺少浏览器，先在 `web/` 目录运行 `npx --no-install playwright-core install chromium`。测试会自行启动本机服务，验证语言切换、搜索、建索引、Fork、另存为、编辑信息、收藏和导入，结束后清理临时库。

要验证外部保存，可在上述临时库中修改副本，检查保存后文件数是否保持不变，再另存为新文件并确认列表新增一项。最后重建索引，检查推荐文件及副本来源是否保留。
