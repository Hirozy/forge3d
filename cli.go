package main

import (
	"context"
	"flag"
	"fmt"
	"io"
	"os"
	"os/signal"
	"strings"
	"syscall"
)

const usage = `Forge3D · 本地 3MF 模型库

用法  forge3d [--root 模型目录] <命令> [--json]

  serve [--port 7331]                 本地网页，仅监听 127.0.0.1
  mcp                                 启动 stdio MCP 服务
  library scan [--dry-run]            建立或刷新索引，--dry-run 只预览
  library rebuild                     重建可再生的索引
  library import-org [--apply]        预览清单导入，--apply 确认写入
  model list [--query 文本] [--category 分类] [--favorite]
  model get 编号
  model update 编号 --revision 摘要 [--name 名称] [--url 链接] [--author 作者]
               [--category 分类] [--tags 逗号分隔] [--favorite=true|false]
               [--notes 备注] [--cover 相对路径]
  model prefer 编号 --revision 摘要 (--path 工作文件 | --clear)
  model import --name 名称 [--url 链接] 原件.3mf [更多原件…]
  file fork 编号 --source 相对路径 --target working/副本.3mf [--after none|open|reveal]
  file open 编号 [--path 工作文件]       用 Bambu Studio 打开，省略时仅使用推荐文件
  file reveal 编号 [--path 相对路径]     在 Finder 定位，省略时打开模型目录

编号保留前导零。revision 取自 model get。
serve 和 mcp 的默认工作目录为 ` + defaultDir + `，模型库可通过 --root 或配置文件另行指定。
`

func run(args []string, out io.Writer) error {
	globals := flag.NewFlagSet("forge3d", flag.ContinueOnError)
	globals.SetOutput(io.Discard)
	rootFlag := globals.String("root", "", "")
	jsonMode := globals.Bool("json", false, "")
	if err := globals.Parse(args); err != nil && err != flag.ErrHelp {
		return fail("INVALID_ARGUMENT", "%v", err)
	} else if err == flag.ErrHelp || globals.NArg() == 0 || globals.Arg(0) == "help" {
		_, e := io.WriteString(out, usage)
		return e
	}
	args = globals.Args()
	command := args[0]
	args = args[1:]
	if command == "library" || command == "model" || command == "file" {
		if len(args) == 0 || args[0] == "--help" || args[0] == "-h" {
			_, err := io.WriteString(out, usage)
			return err
		}
		command += " " + args[0]
		args = args[1:]
	}

	fs := flag.NewFlagSet(command, flag.ContinueOnError)
	fs.SetOutput(io.Discard)
	fs.BoolVar(jsonMode, "json", *jsonMode, "")
	fs.StringVar(rootFlag, "root", *rootFlag, "")
	var n string
	var err error
	var port int
	var q searchInput
	var dry, apply, clear bool
	var fork ForkRequest
	var name, url, path, revision string
	var patch Patch
	needsNumber := false
	switch command {
	case "serve":
		fs.IntVar(&port, "port", 7331, "")
	case "mcp", "library rebuild":
	case "library scan":
		fs.BoolVar(&dry, "dry-run", false, "")
	case "library import-org":
		fs.BoolVar(&apply, "apply", false, "")
		fs.BoolVar(&dry, "dry-run", false, "")
	case "model list":
		fs.StringVar(&q.Query, "query", "", "")
		fs.StringVar(&q.Category, "category", "", "")
		fs.BoolVar(&q.Favorite, "favorite", false, "")
	case "model import":
		fs.StringVar(&name, "name", "", "")
		fs.StringVar(&url, "url", "", "")
	case "model get":
		needsNumber = true
	case "model update":
		needsNumber = true
		fs.StringVar(&revision, "revision", "", "")
		patchFlags(fs, &patch)
	case "model prefer":
		needsNumber = true
		fs.StringVar(&revision, "revision", "", "")
		fs.StringVar(&path, "path", "", "")
		fs.BoolVar(&clear, "clear", false, "")
	case "file open", "file reveal":
		needsNumber = true
		fs.StringVar(&path, "path", "", "")
	case "file fork":
		needsNumber = true
		fs.StringVar(&fork.Source, "source", "", "")
		fs.StringVar(&fork.Target, "target", "", "")
		fs.StringVar(&fork.After, "after", "none", "")
	default:
		return fail("INVALID_ARGUMENT", "未知命令 %s，请查看 forge3d --help", command)
	}
	if needsNumber && len(args) > 0 && !strings.HasPrefix(args[0], "-") {
		n, args = args[0], args[1:]
	}
	// For uploads the positional input files may be followed by --json.
	if command == "model import" && len(args) > 0 && args[len(args)-1] == "--json" {
		*jsonMode = true
		args = args[:len(args)-1]
	}
	if err = fs.Parse(args); err == flag.ErrHelp {
		_, err = io.WriteString(out, usage)
		return err
	} else if err != nil {
		return fail("INVALID_ARGUMENT", "%v", err)
	}
	if needsNumber && n == "" {
		return fail("INVALID_ARGUMENT", "请指定模型编号，例如 034")
	}
	if fs.NArg() > 0 && command != "model import" {
		return fail("INVALID_ARGUMENT", "未知参数 %s", fs.Arg(0))
	}
	root, err := resolveRoot(*rootFlag)
	if err != nil {
		return err
	}

	var result any
	switch command {
	case "serve", "mcp":
		if err := enterServiceDir(); err != nil {
			return err
		}
		ctx, stop := signal.NotifyContext(context.Background(), os.Interrupt, syscall.SIGTERM)
		defer stop()
		if command == "mcp" {
			return serveMCP(ctx, root)
		}
		return serveHTTP(ctx, root, port)
	case "library scan":
		result, err = Scan(root, !dry)
	case "library rebuild":
		result, err = Rebuild(root)
	case "library import-org":
		if apply && dry {
			return fail("INVALID_ARGUMENT", "--dry-run 与 --apply 不能一起使用")
		}
		result, err = ImportOrg(root, !apply)
	case "model list":
		result, err = search(root, q)
	case "model get":
		result, err = details(root, n)
	case "model update", "model prefer":
		if command == "model prefer" {
			if clear == (path != "") {
				return fail("INVALID_ARGUMENT", "请指定 --path 或 --clear")
			}
			patch.Preferred = &path
		}
		if revision == "" {
			return fail("INVALID_ARGUMENT", "请用 --revision 提供 model get 返回的摘要")
		}
		patch.Revision = revision
		result, err = Update(root, n, patch)
	case "model import":
		result, err = ImportModel(root, name, url, fs.Args())
	case "file fork":
		result, err = Fork(root, n, fork)
	case "file open", "file reveal":
		result, err = launchResult(root, n, path, strings.TrimPrefix(command, "file "))
	}
	if err != nil {
		return err
	}
	return printResult(out, result, *jsonMode)
}

// Optional flags distinguish "leave unchanged" from explicit empty values.
func patchFlags(fs *flag.FlagSet, p *Patch) {
	for name, field := range map[string]**string{"name": &p.Name, "url": &p.URL, "author": &p.Author,
		"category": &p.Category, "notes": &p.Notes, "cover": &p.Cover} {
		fs.Func(name, "", func(v string) error { *field = &v; return nil })
	}
	fs.Func("tags", "", func(v string) error {
		tags := []string{}
		for _, s := range strings.Split(v, ",") {
			if s = strings.TrimSpace(s); s != "" {
				tags = append(tags, s)
			}
		}
		p.Tags = &tags
		return nil
	})
	fs.BoolFunc("favorite", "", func(v string) error {
		if v != "true" && v != "false" {
			return fmt.Errorf("请使用 true 或 false")
		}
		fav := v == "true"
		p.Favorite = &fav
		return nil
	})
}
