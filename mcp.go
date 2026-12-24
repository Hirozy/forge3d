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
		DryRun bool `json:"dry_run,omitempty" jsonschema:"true 只预览；false 建立或刷新本地索引"`
	}
	type modelArgs struct {
		Number string `json:"number" jsonschema:"模型编号，保留前导零，例如 034"`
	}
	type updateArgs struct {
		modelArgs
		Patch
	}
	type preferArgs struct {
		modelArgs
		Revision string `json:"revision"`
		Path     string `json:"path" jsonschema:"工作文件的相对路径，传空字符串清除推荐"`
	}
	type forkArgs struct {
		modelArgs
		ForkRequest
	}
	type fileArgs struct {
		modelArgs
		Path string `json:"path,omitempty"`
	}
	registerTool(s, "scan_library", "重新扫描模型库。dry_run=true 时不写文件。", func(a scanArgs) (any, error) {
		return Scan(root, !a.DryRun)
	})
	registerTool(s, "search_models", "按名称、编号、作者或标签检索，可以按分类和收藏筛选。", func(q searchInput) (any, error) {
		return search(root, q)
	})
	registerTool(s, "get_model", "返回模型详情、文件相对路径、来源、推荐文件和 revision。", func(a modelArgs) (any, error) {
		return details(root, a.Number)
	})
	registerTool(s, "update_model", "仅更新提供的字段，需要 get_model 的 revision。使用空字符串或空数组清空对应字段。", func(a updateArgs) (any, error) {
		return Update(root, a.Number, a.Patch)
	})
	registerTool(s, "set_preferred_file", "设置或清除推荐工作文件，需要 get_model 的 revision。", func(a preferArgs) (any, error) {
		return Update(root, a.Number, Patch{Revision: a.Revision, Preferred: &a.Path})
	})
	registerTool(s, "fork_file", "复制已保存的工程到 working/ 下的新路径，不覆盖文件。after 默认为 none，可选 open 或 reveal。created=true 时不可重复复制。", func(a forkArgs) (any, error) {
		return Fork(root, a.Number, a.ForkRequest)
	})
	registerTool(s, "open_file", "用 Bambu Studio 打开工作文件。省略 path 时仅尝试推荐文件。", func(a fileArgs) (any, error) {
		return launchResult(root, a.Number, a.Path, "open")
	})
	registerTool(s, "reveal_file", "在 Finder 中定位指定文件。省略 path 打开模型目录。", func(a fileArgs) (any, error) {
		return launchResult(root, a.Number, a.Path, "reveal")
	})
	return s
}
