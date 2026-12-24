package main

import (
	"embed"
	"io/fs"
)

//go:embed web/dist
var assets embed.FS

func webFiles() fs.FS {
	sub, err := fs.Sub(assets, "web/dist")
	if err != nil {
		panic(err)
	}
	return sub
}
