# Forge3D

[English](README.md) · **简体中文**

Forge3D 在 macOS 和 Windows 上管理本地 3MF 模型库。通过封面或名称找到模型后，可以在 Finder 或文件资源管理器中定位文件，也可以用 Bambu Studio 或 OrcaSlicer 编辑工作文件。想保留当前版本时，先用 Fork 创建独立副本。

## 安装与启动

- **macOS** 打开 `.dmg` 或解压 `.zip`，将 `Forge3D.app` 拖入「应用程序」，再从那里启动。
- **Windows** 运行 NSIS 安装程序（`.exe`），从「开始」菜单打开 Forge3D。

如果界面为英文，点击侧边栏底部的「中文」即可切换。点击「切换模型库」，选择直接包含模型目录的文件夹，或选择一个空文件夹开始建库。Forge3D 将所选路径写入配置文件的 `root`。切换模型库不会移动文件。

**未建索引的模型库会以只读预览模式打开。** 确认目录后，在侧边栏选择「建立索引」。此操作创建 `.forge3d/library.db`，不移动原件，也不批量生成 `model.yaml`。图库窗口处于前台且没有打开弹窗或待保存的修改时，图库会自动刷新。如果直接发起编辑或导入，可选择「建立索引并继续」。Forge3D 会重新核对操作对象，发现变化时会停止操作。

同一个应用还可以在不打开窗口的情况下为 Codex 和 Claude Code 提供 MCP 服务。点击「切换模型库」旁的机器人图标即可[配置 Agent](#配置-codex-和-claude-code)。

### 升级 Forge3D

**MCP 接口有不兼容变更。** 对指定模型操作时，工具的 `id` 参数现在需要传入 UUID 字符串。料卷和打印盘的编号保持不变。请将脚本改为使用 [`search_models`](#通过-mcp-修改模型) 返回的 ID。在「配置 Agent」中勾选「强制更新 Forge3D 管理的内容」，核对路径并确认写入，以更新工作目录中的 Agent 指南。然后重启 Forge3D MCP 服务并刷新客户端的工具列表。

从 0.2.x 升级时，请直接打开桌面应用。Forge3D 不再启动 Web 服务器或提供 HTTP API。原有配置和耗材库存可以继续使用。编辑已有模型前，请先核对[模型元数据要求](#目录与备份)。旧版保存在浏览器中的语言、布局和最近打开记录不会迁移。

### 模型库与切片软件设置

| 设置 | macOS | Windows |
| --- | --- | --- |
| 默认工作目录 | `~/Forge3D` | `%USERPROFILE%\Forge3D` |
| 配置文件（可选） | `~/.config/forge3d/config.yaml` | `%USERPROFILE%\.config\forge3d\config.yaml` |
| 桌面偏好 | `~/.config/forge3d/desktop.json` | `%USERPROFILE%\.config\forge3d\desktop.json` |
| 自动查找切片软件 | 由系统按应用名查找 | 先查注册表，再查常用安装目录 |

模型库目录必须存在。Forge3D 优先采用 `--root` 指定的目录，其次是配置文件中的 `root`，最后是默认工作目录。如果配置读取失败，请修正窗口提示的文件并点击「重试」。再次启动桌面应用会唤醒已有窗口，MCP 客户端仍使用各自的独立进程。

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

使用 rustup 安装稳定版 Rust。在项目根目录运行以下命令。桌面界面和 MCP 服务共用同一个可执行文件。

在 **macOS** 上安装 Xcode 和 Metal 工具链。

| 命令 | 结果 |
| --- | --- |
| `make build` 或 `make desktop` | 构建经过优化的应用 `target/release/Forge3D.app`。 |
| `make build debug` | 构建 `target/debug/Forge3D.app`。 |
| `make build release` 或 `make package` | 构建经过优化的应用，并打包为 DMG 和 ZIP。 |
| `make clean` | 清空 Cargo 构建目录，包括生成的安装包。 |

两个归档文件分别为 `target/release/bundle/dmg/Forge3D_<版本号>_<架构>.dmg` 和 `target/release/bundle/zip/Forge3D_<版本号>_<架构>.zip`，均包含 `Forge3D.app`。如果设置了 `CARGO_TARGET_DIR`，构建和清理都会使用该目录替代 `target/`。

在 **Windows** 上使用 MSVC 版 Rust，并安装 Visual Studio 生成工具，勾选「使用 C++ 的桌面开发」和 Windows SDK。

```powershell
cargo build --release --locked
.\target\release\forge3d.exe
```

如需为当前用户打包安装程序，请安装 NSIS 3，完成 Release 构建后运行以下命令。

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package-windows.ps1
```

安装程序位于 `target/release/bundle/nsis/Forge3D_<版本号>_<架构>-setup.exe`。x86-64 的架构名为 `x64`。

## 浏览模型库

首次启动时，应用根据系统语言选择简体中文或英文。侧边栏底部可以切换语言和主题。Forge3D 会记住这些选择、视图布局、排序、上次成功创建副本时选择的后续操作，以及窗口位置和大小。

可按名称、UUID、作者、分类、标签或相对文件路径搜索模型。分类、收藏、含视频和文件状态可以组合筛选。文件状态包括含工作副本、仅原件和需检查。可在标准缩略图、大缩略图和列表之间切换，按名称升序、名称降序或最近修改时间排序。「最近打开」按模型库分别记录通过桌面应用成功交给切片软件的模型，最新的排在前面。

单击模型可在右侧只读预览。点击「查看详情」、双击卡片或按 `Enter` 进入详情页编辑。点击「返回模型库」或按 `Esc` 返回，保留原来的选择和滚动位置。若有未保存的备注，请先保存或放弃修改。

焦点在图库中时，用方向键选择模型。在 macOS 上按 `⌘F` 或 `⌘K` 搜索、`⌘S` 在详情页保存备注、`⌘B` 切换侧边栏、`⌘I` 切换预览栏。Windows 上将 `⌘` 换成 `Ctrl`。

## 从原件开始编辑

建好索引后，选择「导入模型」或将 3MF 文件拖入图库。填写模型名称，导入同一模型的一个或多个 3MF 文件，总计最多 1 GiB。Forge3D 会创建[模型目录](#目录与备份)，将原件复制到其中的 `originals/` 子目录。

1. 打开模型详情页。文件按原始模型、工作副本、视频、图片、其他工程和其他附件分组。选中工程即可预览并查看可用操作。参数不同的工程也可能显示相同的图片，请核对文件名。
2. 对原件或已有工作文件执行 Fork，输入副本文件名。可以选用 Bambu Studio 或 OrcaSlicer 打开副本，也可以在文件管理器中显示副本，或仅创建副本。点击「创建副本」确认。
3. 再次编辑时，选中工作副本并点击「Bambu Studio」或「OrcaSlicer」。在切片软件中，macOS 按 `⌘S` 保存，Windows 按 `Ctrl+S` 保存。另存到同一模型的 `working/` 目录后，刷新即可看到新文件。设定推荐工作副本后，也可在模型卡片或列表行的打开菜单中直接选择切片软件。

点击预览图放大，使用缩略图条或左右方向键浏览 3MF 内嵌图片、打印盘和图片附件，按 `Esc` 返回。详情页还可以编辑模型信息、切换收藏、设置封面或将常用副本设为推荐文件。选中 3MF 可查看其中的标题、作者和打印盘数。点击打印盘数量，单独浏览该工程的打印盘。当自定义封面文件缺失或无法解码时，仍可点击「恢复自动封面」。

无论选择哪款切片软件，Forge3D 都只会用它打开工作副本。Forge3D 不修改原件的系统权限。通过 Finder 或文件资源管理器自行打开原件后仍可覆盖它。**Fork 只复制已经保存到磁盘的内容。** 覆盖工作文件前若要保留旧版，请先创建副本。程序没有自动快照或回滚功能。

## 记录工作文件的改动

工作副本的文件名下方会显示备注首行。在详情页点击副本旁的「添加备注」或「编辑备注」，光标会定位到「工作文件备注」，编辑框上方会显示对应的文件路径。写下这份副本改了什么，例如「安装孔扩大 0.2 mm，耗材改为 PETG」，然后点击「保存备注」。清空内容并保存即可移除备注。返回模型概览可单独编辑「模型备注」。

每个工作文件都有独立的备注，保存在 `model.yaml` 中。在切片软件中保存同一文件后，备注仍会保留。新 Fork 的副本从空备注开始。通过 Forge3D 删除工作文件时，备注也会清除，之后从系统废纸篓或回收站还原 3MF 时无法恢复备注。

## 删除工作文件

先在切片软件中关闭工程。在模型详情页选中工作副本，点击垃圾桶图标。核对相对路径后，在 macOS 上点击「移到废纸篓」，在 Windows 上点击「移到回收站」。此操作只会移走选中的 3MF 工作文件，原始文件、附件和其他副本都保留。

如果该文件是推荐文件或指定封面，Forge3D 会清除相应设置。从系统废纸篓或回收站还原文件后，需要重新设置。若文件在确认前发生变化，请重新打开文件信息并核对。

macOS 需要系统工具 `/usr/bin/trash`。Windows 上的模型库须位于支持回收站的本地固定磁盘。系统回收失败时，Forge3D 会提示错误，不会改为永久删除。

## 向已有模型追加原始文件

作者发布新版或补充零件后，打开模型详情页，点击「模型文件」旁的「追加原件」。选择或拖入一个或多个 `.3mf` 文件，再点击「追加原件」。单个文件最大 1 GiB。

Forge3D 逐个检查文件，将通过检查的原件复制到当前模型的 `originals/` 目录。模型信息、推荐工作文件和已有文件都保持不变。遇到重名时，在弹窗中输入新文件名并重新提交，程序只会重试失败的文件。需要编辑时用 Fork 创建工作副本。

## 添加打印视频等附件

打开模型详情页，点击「模型文件」旁的「附件」。选择或拖入一个或多个文件，点击「添加附件」。每个文件最大 4 GiB。Forge3D 分块复制到磁盘，每个附件最终都保存为当前模型 `assets/` 目录下的一个完整文件。原有工程和 `model.yaml` 保持不变。解决重名冲突后重新提交，只会重试失败的文件。

「图片」和「视频」独立翻页。只有一个文件时，缩略图旁显示文件信息。多个文件按网格排列，每页最多两行。点击缩略图打开弹窗，按 `Esc` 关闭。当前选中的工程和未保存的备注都会保留。

- 在「图片」弹窗中，用缩略图条或左右方向键浏览图片附件，还可将当前图片设为模型封面。
- 在「视频」弹窗中，按空格暂停或继续，拖动进度条可跳转。也可从右侧只读预览栏打开视频。视频有音轨时，可用扬声器按钮静音或恢复声音。macOS 使用 AVFoundation，Windows 使用 MediaPlayer，具体格式和音频支持取决于系统解码器。系统无法解码时，非分片 H.264 MP4 还可以回退到无声播放。

| 类型 | 支持的扩展名 | 可用操作 |
| --- | --- | --- |
| 打印视频 | MP4、MOV、M4V、WebM | 缩略图、播放、进度跳转及系统支持的音频 |
| 照片 | JPG、JPEG、PNG、GIF、WebP、BMP | 预览可解码且不超过 16 MiB 的图片，指定封面 |
| 其他视频和照片 | AVI、MKV、HEIC、HEIF | 另存为副本或在文件管理器中定位 |
| 文档和压缩包 | PDF、TXT、MD、ZIP | 另存为副本或在文件管理器中定位 |
| 设计和打印文件 | STL、STEP、STP、OBJ、DXF、IGES、IGS、PLY、F3D、SCAD、GCODE | 另存为副本或在文件管理器中定位 |

在详情页的图片或视频弹窗中选择「另存为…」，可将附件复制到其他位置。请选择尚未使用的文件名。也可直接在文件管理器中定位原文件。添加 3MF 工程时，可在已有模型中选择「追加原件」，也可通过「导入模型」创建独立模型。

## 管理耗材和料卷

打开「耗材库」，点击「新增耗材」，填写品牌、材质、颜色和数量。同款耗材一次最多入库 100 卷，每卷都有独立编号，初始状态为「未开封」。选中已有耗材后，点击「补货」可添加料卷，新料卷沿用同款耗材的规格和示例图。每卷单价为选填项。

「耗材编码」为选填项，保留前导零和字母大小写。品牌、材质和颜色相同但编码不同的耗材会分行显示。可按这些字段搜索，并同时按材质和「仅缺货」筛选。「仅缺货」只列出全部料卷都已用完的产品。MCP 的 `status=empty` 按卷筛选，即使同款还有库存也会返回已用完的料卷。

选中一款耗材即可查看规格、示例图和每卷的记录。点击耗材名称旁的铅笔图标可编辑同款所有料卷的共享信息，产品目录保持不变。如果修改后会与另一款已有耗材重复，Forge3D 会提示核对，避免合并库存。

- **料卷** 开始使用时点击「启用」，耗尽后点击「用完」。已用完的料卷移到列表末尾，整行置灰，仍可编辑。库存只统计未开封和使用中的料卷。请统一使用同一币种，购入合计也会计入已用完的料卷。
- **称重** 点击料卷行的铅笔图标，扣除空盘重量，按整克填写耗材净重。修改净重时日期默认更新为今天，可改为实际称重日。清空净重并保存即可移除记录。切片和打印不会自动扣减库存，也不会推算剩余克数。
- **图片** 在耗材详情中点击「添加图片」，或在新增耗材时点击「添加示例图」。通过缩略图或键盘左右方向键浏览图片。编辑共享规格时可预览新增图片、逐张撤销选择，也可以批量标记要移除的图片。第一张图片为封面，新图追加到末尾。移除图片后，同款所有料卷都不再显示该图，磁盘上的副本仍会保留。支持 JPEG、PNG 和 WebP，每张不超过 16 MiB、2500 万像素。每次最多添加 16 张，合计不超过 64 MiB。编辑期间若 Agent 更新了库存，系统会保留草稿并提示冲突。核对草稿后可放弃本次修改并重新加载最新库存。

点击料卷行的垃圾桶图标可删除单卷。在详情中点击「删除整款耗材」可删除整款。确认前请核对删除范围。删除最后一卷后，该款耗材会从库存中移除。已删除的料卷不计入库存和购入金额，编号不再分配，记录和图片仍保留在磁盘上。用完的料卷可选择「用完」保留在列表中。

也可以让能读图并访问本地文件的 Agent 管理库存。例如「把订单里的两卷耗材入库，用我另外发的打印色卡作为示例图」。Agent 负责识别订单并调用库存工具，只有指定的示例图需要存入耗材库。

## 目录与备份

导入时，Forge3D 用模型的显示名称在库根目录下新建文件夹。目录名中的路径分隔符和 `:`、`?` 等非法字符会换成全角字符，控制字符会换成下划线。程序会去掉末尾的空格和句点，在 Windows 设备名以及以 `.` 或 `~` 开头的名称前加下划线，并将过长的目录名截短至 255 个 UTF-8 字节以内。

如果目录名与已有文件、目录或工作区保留名称冲突，程序会依次追加 ` (2)`、` (3)` 等。例如，先后导入两个名为 `汽车 1:64` 的模型，会创建 `汽车 1：64/` 和 `汽车 1：64 (2)/`，两个模型的显示名称都保持不变。

每个模型的 `model.yaml` 中都有一个稳定且唯一的 UUID，保存在 `id` 字段中。Forge3D 通过这个文件识别库根目录下的已有模型，跳过没有该文件的目录。目录名可以与显示名称不同。扫描模型库或修改显示名称时，程序会保留原目录名。ID 缺失、无效或重复的模型只可读取。

| 模型目录内的位置 | 用途 |
| --- | --- |
| 根目录和 `originals/` | 原始工程 |
| `working/` | 工作文件 |
| 其他子目录 | 工程归入「其他工程」 |
| 模型目录及其子目录（包括 `assets/`）中的图片和视频 | 附件 |
| `assets/` | 通过桌面应用添加的文件和其他受支持的附件 |
| `model.yaml` | 保存模型信息、推荐文件、Fork 来源和工作文件备注 |

在两个系统上，YAML 和 MCP 中的模型内路径都用正斜杠分隔，例如 `working/配色试验.3mf`。Windows 会跳过目录联接等重解析点，拒绝保留设备名和备用数据流。首次在 Windows 上编辑模型库时，程序会在库根目录创建隐藏文件 `.forge3d-write.lock`，用于协调多个进程的写入。退出后可保留该文件。

备份时保留每个模型的完整目录，包括 `model.yaml`。Forge3D 从该文件读取模型名称和来源链接。未设置名称时，程序使用目录名。在侧边栏底部选择「重建索引」即可重新生成 SQLite 索引。

请完整备份工作目录下的 `Filaments/`。模型库位于 `~/Forge3D` 或 `~/Forge3D/Models` 时，耗材都存放在 `~/Forge3D/Filaments/`。其他模型库使用 `<模型库根目录>/Filaments/`。每款耗材首次入库时，Forge3D 会创建一个以 UUID v7 命名的目录。其中的 `filament.yaml` 保存产品信息和料卷列表，逐卷记录状态、购入价和最近一次实测重量。可选的示例图保存在同一目录。重建 SQLite 索引不会改动耗材目录。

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

如果已有旧版 `filaments.yaml` 且还没有 `Filaments/` 目录，首次成功写入库存时会自动转换所有耗材并复制示例图。旧文件留在原处作为备份。此后请备份新目录。

## 配置 Codex 和 Claude Code

点击侧边栏「切换模型库」旁的机器人图标「配置 Agent」，核对工作目录、模型库、应用路径和待修改的文件。点击「确认写入」后才会写入。

Forge3D 会将当前应用的绝对路径和所选模型库写入两个客户端的配置。客户端会以 MCP 模式启动独立的 Forge3D 进程，通过 `--root` 指定模型库。关闭桌面窗口或切换到其他模型库后，Agent 仍可操作原来的库。

在预览中显示的工作目录里启动新会话，按客户端提示确认目录信任和 MCP 授权。模型库位于 `~/Forge3D/Models` 时，从 `~/Forge3D` 启动 Agent。其他模型库直接使用模型库目录。初始化无须先建索引，也不会修改模型文件。

| 工作目录中的文件 | Forge3D 添加的内容 |
| --- | --- |
| `AGENTS.md` | 英文操作说明，涵盖查找和编辑模型、记录改动及管理耗材库存 |
| `CLAUDE.md` | 通过 `@AGENTS.md` 引用同一份说明 |
| `.codex/config.toml` | Codex 的项目级 `forge3d` MCP 服务配置 |
| `.mcp.json` | Claude Code 的项目级 `forge3d` MCP 服务配置 |

有本地文件访问权限的 Agent 可以直接读取和分析 3MF。需要修改时，指南要求 Agent 先通过 MCP 的 `fork_file` 创建工作副本，再用本地脚本或建模工具直接编辑这份副本。保存后，Agent 会重新打开文件，核对改动和切片设置，再调用 `get_model` 获取最新版本号，通过 `set_file_notes` 将改动记在这份副本上。原件和模型的整体备注保持不变。

重复初始化可以补齐缺失的文件。默认情况下，内容相同的文件保持不变，遇到操作说明或同名 MCP 服务配置冲突时会跳过对应文件。

升级 Forge3D、移动程序或模型库后，可以在配置窗口勾选「强制更新 Forge3D 管理的内容」，核对新路径，再点击「确认写入」。

强制更新会在原目录重写文件，即使内容相同也会写入。更新范围包括 `AGENTS.md` 中 `<!-- forge3d:begin -->` 和 `<!-- forge3d:end -->` 之间的说明，以及两份 MCP 配置中的整个 `forge3d` 条目。**这些位置的手动修改会被覆盖。** 请将个人说明写在标记之外。其他说明和 MCP 服务都会保留，`CLAUDE.md` 中缺少引用时才会补上。配置格式错误、标记不完整或重复、文件存在链接时仍会跳过。

## 手动配置 MCP

手动配置 Codex 时，将示例中的 `command` 换成 Forge3D 应用可执行文件的绝对路径，将 `--root` 后面的路径换成模型库目录。Windows 上可用单引号包裹路径，例如 `command = 'C:\Apps\Forge3D\forge3d.exe'`。Codex 通过标准输入输出与 Forge3D 通信。

```toml
[mcp_servers.forge3d]
command = "/Applications/Forge3D.app/Contents/MacOS/forge3d"
args = ["--root", "/Users/alex/Forge3D/Models", "mcp"]
```

## 桌面版与 MCP 的功能

GPUI 桌面应用与 MCP 工具共用 Rust 核心和同一份本地数据。在桌面应用中编辑模型或库存前须先建立索引。预览和初始化 Agent 无须先建索引。未建索引时，MCP 工具也可以读写文件。

| 用途 | 桌面版 | MCP 工具 |
| --- | --- | --- |
| 预览或初始化 Agent | 侧边栏 → 配置 Agent | — |
| 扫描或预览 | 建立索引或刷新 | `scan_library`，预览传 `dry_run: true` |
| 重建索引 | 侧边栏 → 重建索引 | — |
| 搜索、查看详情 | 模型库 | `search_models`、`get_model` |
| 编辑信息、设置推荐文件 | 模型详情 | `update_model`、`set_preferred_file` |
| 导入本机工程 | 导入模型 | — |
| 创建副本 | Fork | `fork_file` |
| 设置或清空工作文件备注 | 工作文件备注 | `set_file_notes` |
| 打开、定位 | 切片软件或文件管理器 | `open_file`、`reveal_file` |
| 将工作文件移到废纸篓或回收站 | 工作副本 → 垃圾桶图标 | — |
| 向已有模型追加原件、添加或另存附件 | 模型详情 | — |
| 预览模型图片、播放视频 | 模型详情 | — |
| 查看或搜索耗材 | 耗材库 | `list_filaments` |
| 入库、补货 | 耗材库 | `add_filaments` |
| 更新单卷耗材或同款共享信息 | 耗材库 | `update_filament` |
| 查看耗材示例图 | 耗材详情 | 以 `root` 为根目录读取 `images[]` 中的路径 |
| 删除整款耗材或单卷 | 耗材库 | `delete_filament` |

### 通过 MCP 管理耗材

`list_filaments` 按款返回库存。`products[]` 中每款耗材只出现一次，包含 `product_id`、规格、有序图库 `images[]` 和料卷列表 `spools[]`。为兼容旧版，`image` 仍返回第一张图片。图片序号从 0 开始。用 `query` 搜索品牌、材质、颜色或编码，或用 `material` 匹配完整的材质名称，忽略大小写。指定 `status` 时，只返回符合该状态的料卷，省略没有匹配料卷的款式。

写入时传回最新的库存 `revision`。调用 `update_filament` 时，修改共享资料请将 `id` 设为耗材的 `product_id` 字符串。修改单卷的购入价、状态或称重时，使用数字编号 `spools[].id`。

入库时传入 `brand`、`material`、`color`、`quantity`（1 至 100），还可填写耗材编码 `code`（最多 80 个字符的字符串，如 `"00123"`）和每卷购入价 `price`。更新单卷时只传入要修改的字段。`status` 可取 `unopened`、`in_use` 或 `empty`。称重时可传 `"measurement":{"grams":245,"date":"2025-03-19"}`。将 `code`、`measurement` 或 `price` 设为 `null` 可清空对应记录。遇到 `METADATA_CONFLICT` 时请重新读取库存并核对后再试。

通过 MCP 追加图片时，给 `add_filaments` 或 `update_filament` 传入 `image_paths`，填写本地普通文件的绝对路径，或相对于 `list_filaments` 返回的工作目录 `root` 的路径。更新时可用 `remove_image_indices` 指定要移除的图片序号，从 0 开始，先移除再追加。单数形式的 `image_path` 仅替换封面。移除封面时，除版本和目标外仅传入 `"remove_image":true`。

调用 `delete_filament` 时传入 `revision` 和 `id`。使用数字料卷编号只删除单卷。使用耗材的 `product_id` 会删除该款全部料卷，包括被状态筛选隐藏的料卷。

### 通过 MCP 修改模型

先调用 `search_models`。参数 `query` 支持模型内相对路径，例如 `working/Variant.3mf`，可同时传入 `category` 和 `favorite`。

从 `models[].id` 取得目标模型的 UUID 字符串，调用 `get_model`、`update_model`、`set_preferred_file`、`set_file_notes`、`fork_file`、`open_file` 和 `reveal_file` 时将其作为 `id` 传入。遇到同名模型时，请核对返回的 `dir` 和文件列表。

更新模型信息、文件备注或推荐文件时，传回详情中的 `revision`。遇到 `METADATA_CONFLICT` 时，重新读取详情并合并修改。

调用 `get_model`，按相对路径 `path` 找到工作文件。可选字段 `files[].notes` 记录这份副本的改动。调用 `set_file_notes` 时传入 `id`、`path`、`revision` 和 `notes`，将 `notes` 设为 `""` 即可清空。成功后返回更新后的模型和新版本号。顶层 `notes` 是整个模型的备注，由 `update_model` 更新。

要用 OrcaSlicer 打开工作副本，可在调用 `open_file` 时传入 `"slicer": "orca"`，或在调用 `fork_file` 时同时传入 `"after": "open"` 和 `"slicer": "orca"`。默认使用 Bambu Studio（`"slicer": "bambu"`）。

Fork 使用模型内的相对路径 `source` 和 `target`。可选参数 `after` 默认为 `none`，也可传 `open` 或 `reveal`。收到 `TARGET_EXISTS` 时另选文件名。若结果中 `created` 为 `true`，副本已保存在返回的 `path`，打开失败时只需重试打开。

打开工程时省略 `path`，程序只尝试打开推荐工作文件。若未指定推荐文件或文件已缺失，程序返回 `NO_PREFERRED_FILE`。定位文件时省略 `path`，程序会打开模型目录。

## 开发与验证

共享逻辑位于 `crates/core/`，GPUI 桌面界面和 MCP 服务位于 `crates/desktop/`。修改界面后，请重新构建并启动桌面应用。

在 macOS 上运行 `make test` 执行 Rust 检查，运行 `make smoke` 在同一临时库中交叉验证 MCP 和原生窗口的读写。窗口测试需要桌面环境、Python 3 和支持 libx264 和 AAC 的 FFmpeg。在 Windows 上可将测试程序构建到独立目录，再运行同一测试。

```powershell
cargo build --locked -p forge3d
cargo build --locked -p forge3d --features smoke --target-dir target/smoke
python -B crates/desktop/smoke.py target/smoke/debug/forge3d.exe target/debug/forge3d.exe
```

两种系统均可运行以下 Rust 检查。

```sh
cargo fmt --all -- --check
cargo test --locked --workspace
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked -p forge3d --all-targets --features smoke -- -D warnings
```

手动测试时，运行 `python3 crates/desktop/fixtures.py` 生成临时库，将输出的路径传给 `--root`。例如，在 macOS 上运行 `target/debug/Forge3D.app/Contents/MacOS/forge3d --root "/path/to/test-library"`，在 Windows 上运行 `.\target\release\forge3d.exe --root 'C:\Temp\Forge3D-Test'`。

请只用临时库测试写入。要验证外部保存，可在临时库中修改工作副本，检查保存后文件数是否保持不变，再另存为新文件并确认列表新增一项。最后重建索引，检查推荐文件及副本来源是否保留。
