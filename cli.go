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

const usage = `Forge3D · Local 3MF library

Usage  forge3d [--root DIRECTORY] COMMAND [--json]

  serve [--port 7331]                 Serve the web app on 127.0.0.1
  mcp                                 Run the MCP server over stdio
  library scan [--dry-run]            Build or refresh the index. Use --dry-run to preview.
  library rebuild                     Rebuild the index from disk
  library import-org [--apply]        Preview the Org import. Use --apply to save.
  model list [--query TEXT] [--category CATEGORY] [--favorite]
  model get NUMBER
  model update NUMBER --revision REVISION [--name NAME] [--url URL] [--author AUTHOR]
               [--category CATEGORY] [--tags TAG,TAG] [--favorite=true|false]
               [--notes TEXT] [--cover RELATIVE_PATH]
  model prefer NUMBER --revision REVISION (--path WORKING_FILE | --clear)
  model import --name NAME [--url URL] ORIGINAL.3mf [MORE_FILES...]
  file fork NUMBER --source RELATIVE_PATH --target working/copy.3mf [--after none|open|reveal]
  file open NUMBER [--path WORKING_FILE]   Open in Bambu Studio. Defaults to the preferred file.
  file reveal NUMBER [--path RELATIVE_PATH]  Show in Finder. Defaults to the model folder.

Keep leading zeros in model numbers. Get the current revision with model get.
The default working directory for serve and mcp is ` + defaultDir + `.
Use --root or the configuration file to select another library.
`

func argumentError(format string, args ...any) *AppError {
	return &AppError{Code: "INVALID_ARGUMENT", Message: fmt.Sprintf(format, args...)}
}

func run(args []string, out io.Writer) error {
	globals := flag.NewFlagSet("forge3d", flag.ContinueOnError)
	globals.SetOutput(io.Discard)
	rootFlag := globals.String("root", "", "")
	jsonMode := globals.Bool("json", false, "")
	if err := globals.Parse(args); err != nil && err != flag.ErrHelp {
		return argumentError("%v", err)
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
		return argumentError("Unknown command %s. See forge3d --help.", command)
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
		return argumentError("%v", err)
	}
	if needsNumber && n == "" {
		return argumentError("Specify a model number, for example 034.")
	}
	if fs.NArg() > 0 && command != "model import" {
		return argumentError("Unexpected argument %s.", fs.Arg(0))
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
			return argumentError("Choose either --dry-run or --apply.")
		}
		result, err = ImportOrg(root, !apply)
	case "model list":
		result, err = search(root, q)
	case "model get":
		result, err = details(root, n)
	case "model update", "model prefer":
		if command == "model prefer" {
			if clear == (path != "") {
				return argumentError("Specify either --path or --clear.")
			}
			patch.Preferred = &path
		}
		if revision == "" {
			return argumentError("Pass the revision from model get with --revision.")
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
			return fmt.Errorf("expected true or false")
		}
		fav := v == "true"
		p.Favorite = &fav
		return nil
	})
}
