package main

import (
	"context"

	"github.com/modelcontextprotocol/go-sdk/mcp"
)

func serveMCP(ctx context.Context, root string) error {
	return newMCP(root).Run(ctx, &mcp.StdioTransport{})
}

// The SDK validates the typed inputs. Structured errors have the same shape
// as CLI and HTTP errors, including the suggested path after a conflict.
func registerTool[T any](s *mcp.Server, name, description string, fn func(T) (any, error)) {
	mcp.AddTool(s, &mcp.Tool{Name: name, Description: description},
		func(_ context.Context, _ *mcp.CallToolRequest, input T) (*mcp.CallToolResult, any, error) {
			value, err := fn(input)
			if err != nil {
				return &mcp.CallToolResult{IsError: true}, asAppError(err), nil
			}
			return nil, value, nil
		})
}

func newMCP(root string) *mcp.Server {
	s := mcp.NewServer(&mcp.Implementation{Name: "forge3d", Version: "0.1.0"}, nil)
	type scanArgs struct {
		DryRun bool `json:"dry_run,omitempty" jsonschema:"Set to true to preview or false to build or refresh the local index."`
	}
	type modelArgs struct {
		Number string `json:"number" jsonschema:"Model number, including leading zeros, for example 034."`
	}
	type updateArgs struct {
		modelArgs
		Patch
	}
	type preferArgs struct {
		modelArgs
		Revision string `json:"revision"`
		Path     string `json:"path" jsonschema:"Relative working file path. Pass an empty string to clear the preference."`
	}
	type forkArgs struct {
		modelArgs
		ForkRequest
	}
	type fileArgs struct {
		modelArgs
		Path string `json:"path,omitempty"`
	}
	registerTool(s, "scan_library", "Scan the library. Set dry_run=true to preview without writing files.", func(a scanArgs) (any, error) {
		return Scan(root, !a.DryRun)
	})
	registerTool(s, "search_models", "Search by name, number, author, or tag. Filter by category or favorites.", func(q searchInput) (any, error) {
		return search(root, q)
	})
	registerTool(s, "get_model", "Get model details, relative file paths, sources, preferred file, and revision.", func(a modelArgs) (any, error) {
		return details(root, a.Number)
	})
	registerTool(s, "update_model", "Update only the supplied fields using the revision from get_model. Use empty strings or arrays to clear fields.", func(a updateArgs) (any, error) {
		return Update(root, a.Number, a.Patch)
	})
	registerTool(s, "set_preferred_file", "Set or clear the preferred working file using the revision from get_model.", func(a preferArgs) (any, error) {
		return Update(root, a.Number, Patch{Revision: a.Revision, Preferred: &a.Path})
	})
	registerTool(s, "fork_file", "Copy a saved project to a new path in working/ without overwriting. The after action defaults to none and also accepts open or reveal. Do not retry when created=true.", func(a forkArgs) (any, error) {
		return Fork(root, a.Number, a.ForkRequest)
	})
	registerTool(s, "open_file", "Open a working file in Bambu Studio. Omit path to open the preferred file only.", func(a fileArgs) (any, error) {
		return launchResult(root, a.Number, a.Path, "open")
	})
	registerTool(s, "reveal_file", "Reveal a file in Finder. Omit path to open the model folder.", func(a fileArgs) (any, error) {
		return launchResult(root, a.Number, a.Path, "reveal")
	})
	return s
}
