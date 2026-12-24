.PHONY: build test smoke ui
build: ui
	go build -trimpath -o forge3d .

web/node_modules/.package-lock.json: web/package-lock.json web/package.json
	npm --prefix web ci --no-audit --no-fund

ui: web/node_modules/.package-lock.json
	npm --prefix web run build

test: ui
	go test -race ./...
	go vet ./...

smoke: build
	node web/smoke.mjs
