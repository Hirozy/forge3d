# Forge3D

[English](README.md) · **简体中文**

Forge3D 在 Mac 上管理本地 3MF 模型库。按封面、名称或编号找到模型后，可以在 Finder 中定位文件，或用 Bambu Studio 编辑工作文件。想保留当前版本时，先用 Fork 创建独立副本。

## 安装与启动

模型库目录必须存在。程序依次采用 `--root`、`~/.config/forge3d/config.yaml` 中的 `root` 和默认目录 `~/Forge3D`。需要创建默认目录时，运行 `mkdir -p "$HOME/Forge3D"`。例如，模型存放在 `~/Forge3D/Models` 时，可在配置文件中填写 `root: ~/Forge3D/Models`，也可运行 `./forge3d --root "$HOME/Forge3D/Models" serve`。启动时不会改写配置或迁移文件。

已有 `forge3d` 可执行文件时，直接在它所在的目录运行 `./forge3d serve`。从源码构建需要 macOS 命令行开发工具、通过 rustup 安装的稳定版 Rust、Node.js 22.12 及以上版本和 npm。在项目根目录运行以下命令。

```sh
make build
./forge3d serve
```

打开[本机图库](http://127.0.0.1:7331/)。服务只监听本机回环地址。端口被占用时可改用 `./forge3d serve --port 7332`。在终端按 `Ctrl+C` 停止服务。

项目通过 [rust-toolchain.toml](rust-toolchain.toml) 选择稳定版 Rust。Cargo 会在需要时运行 `npm ci` 安装前端依赖，再用 Vite 构建 Vue 界面。也可以直接运行 `cargo build --release --locked`，生成的文件位于 `target/release/forge3d`。

构建后的 `forge3d` 已包含网页资源和 SQLite，无需单独启动前端。若要从任意目录运行，可将它复制到 `PATH` 中的目录，例如 `~/.local/bin/`，然后运行 `forge3d serve`。

`forge3d serve` 和 `forge3d mcp` 默认以 `~/Forge3D` 为工作目录。如果该目录不存在，进程沿用启动时所在的目录。CLI 导入文件的相对路径始终以调用命令时的目录为准。

**首次打开未建索引的库时，网页仅预览。** 确认目录后再选择「建立索引」。此操作创建 `.forge3d/library.db`，不移动原件，也不批量生成 `model.yaml`。已有索引的库会自动刷新。

## 界面语言

首次打开网页时，若浏览器的首选语言是中文，界面显示简体中文。其他语言或未设置首选语言时，界面显示英文。可在网页右上角切换语言，选择只保存在当前浏览器中。

命令行（CLI）的帮助、提示和错误信息始终使用英文。切换界面语言不会翻译模型名称、文件名或路径。

## 从原件开始编辑

空库建好索引后，选择「导入模型」，填写模型名称并选取一个或多个本机 3MF 文件。Forge3D 分配下一个编号，将原件复制到新模型的 `originals/` 目录。已有模型可按名称、编号、作者或标签搜索，也可按分类和收藏筛选。

1. 在图库中打开模型，查看原始文件和工作文件。封面和打印盘预览来自工程内嵌图片，参数不同的工程也可能显示相同的图片，请核对文件名。
2. 对原件或已有工作文件执行 Fork，输入副本文件名。可以在创建后打开 Bambu Studio、在 Finder 中显示副本，或仅创建文件。
3. 在 Bambu Studio 中编辑并按 `⌘S` 保存。网页会自动刷新。另存到同一模型的 `working/` 目录后，新文件也会出现在列表中。

点击工程缩略图可查看各打印盘的预览图。工程中有作者提供的展示图时，也可在模型详情页浏览。将常用的工作文件设为推荐文件后，可从图库直接打开它。

Forge3D 只把工作文件交给 Bambu Studio 编辑，不修改原件的系统权限。通过 Finder 自行打开原件后仍可覆盖它。**Fork 只复制已经保存到磁盘的内容。** 覆盖工作文件前若要保留旧版，请先创建副本。程序没有自动快照或回滚功能。

## 用临时库试用命令行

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
| `working/` 和已有的 `X2D/` | 工作文件 |
| 其他子目录 | 工程归入「其他工程」 |
| 模型目录及其子目录（包括 `assets/`）中的图片和视频 | 附件 |
| `model.yaml` | 按需保存人工信息、推荐文件和 Fork 来源 |

备份时保留整个模型目录及库根目录中的 `3D打印模型列表.org`。程序只读 Org 清单。`library import-org` 先预览，添加 `--apply` 后才把清单中的名称和来源链接补到各模型的 YAML 文件中。已有字段即使手动清空也会保留。SQLite 索引可以通过 `library rebuild` 重建。

## 接入 MCP 和 HTTP API

Codex 可通过标准输入输出启动 MCP 服务。将示例中的 `command` 换成可执行文件的绝对路径，再添加到本机 Codex 配置中。以下配置沿用本机的模型库设置。

```toml
[mcp_servers.forge3d]
command = "/Users/yourname/Projects/forge3d/forge3d"
args = ["mcp"]
```

网页服务的 HTTP 接口以 `/api/v1` 为前缀。`POST` 和 `PATCH` 请求需要带上 `X-Forge3D: 1` 请求头，浏览器请求须同源。若要接收中文警告和错误信息，使用 `Accept-Language: zh-CN`。若要接收英文信息，使用 `Accept-Language: en`。表中的 `{n}` 为模型编号。

| 用途 | MCP 工具 | HTTP 接口 |
| --- | --- | --- |
| 扫描或预览 | `scan_library` | `POST /scan`，预览传 `{"dry_run":true}` |
| 搜索、查看详情 | `search_models`、`get_model` | `GET /models?query=034`、`GET /models/{n}` |
| 编辑、设置推荐 | `update_model`、`set_preferred_file` | `PATCH /models/{n}` |
| 创建副本 | `fork_file` | `POST /models/{n}/fork` |
| 打开、定位 | `open_file`、`reveal_file` | `POST /models/{n}/open`、`POST /models/{n}/reveal` |
| 重建索引 | — | `POST /scan`，传 `{"rebuild":true}` |
| 导入清单 | — | `POST /import-org`，默认预览，传 `{"dry_run":false}` 写入 |
| 导入本机工程 | — | `POST /models/import`，使用 `multipart/form-data` 提交 `name`、`files` 和可选的 `url` |
| 查看图片和视频 | — | `GET /models/{n}/image`、`GET /models/{n}/video` |

通过 HTTP 导入文件、写入清单信息、更新模型或创建副本前，须先建立索引。查看图片或视频时，查询参数 `path` 使用模型内的相对路径。图片还需指定 `kind`，可选 `cover`（封面）、`plate`（打印盘）、`picture`（作者展示图）或 `asset`（图片附件）。用 `plate` 参数指定盘号或从 1 开始的展示图序号。

更新模型信息或推荐文件时，传回详情中的 `revision`。遇到 `METADATA_CONFLICT` 时，重新读取详情并合并修改。

Fork 使用模型内的相对路径 `source` 和 `target`。可选参数 `after` 默认为 `none`，也可传 `open` 或 `reveal`。收到 `TARGET_EXISTS` 时另选文件名。若结果中 `created` 为 `true`，副本已保存在返回的 `path`，打开失败时只需重试打开。

打开工程时省略 `path`，程序只尝试打开推荐工作文件。若未指定推荐文件或文件已缺失，程序返回 `NO_PREFERRED_FILE`。在 Finder 中定位时省略 `path`，程序会打开模型目录。

## 开发与验证

运行 `make test` 检查 Rust 代码格式、执行单元测试和集成测试，并运行 Clippy 静态检查。前端源码有改动时，Cargo 会自动检查前端类型并构建网页。要单独构建前端，可运行 `make ui`。文件写入测试使用临时目录，调用 macOS 应用的测试使用替身。修改前端后重新执行 `make build`，再重启服务，让可执行文件使用最新的网页资源。

运行 `make smoke` 可在临时库中使用无头 Chromium 验证中英文界面的桌面和手机布局。测试会检查切换语言和保存偏好设置的效果，并验证搜索、建索引、Fork、另存为、编辑信息、收藏和导入流程。测试会自行启动本机服务，结束后关闭并清理临时库。若缺少对应的 Chromium，先运行 `make build`，再运行 `web/node_modules/.bin/playwright-core install chromium`。

要验证外部保存，可在上述临时库中修改副本，检查保存后文件数是否保持不变，再另存为新文件并确认列表新增一项。最后重建索引，检查推荐文件及副本来源是否保留。
