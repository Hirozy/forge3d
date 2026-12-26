.PHONY: build desktop package test smoke ui

CARGO ?= cargo
CARGO_TARGET_DIR ?= target

build:
	$(CARGO) build --release --locked -p forge3d --target-dir "$(CARGO_TARGET_DIR)"
	install -m 755 "$(CARGO_TARGET_DIR)/release/forge3d" ./forge3d

desktop: ui/node_modules/.package-lock.json
	node ui/desktop.mjs build

package: ui/node_modules/.package-lock.json
	node ui/desktop.mjs package

test: ui/node_modules/.package-lock.json
	$(CARGO) fmt --all -- --check
	$(CARGO) test --workspace --locked
	$(CARGO) clippy --workspace --locked --all-targets -- -D warnings

smoke: ui/node_modules/.package-lock.json
	node ui/desktop.mjs smoke

ui/node_modules/.package-lock.json: ui/package-lock.json ui/package.json
	npm --prefix ui ci --no-audit --no-fund

ui: ui/node_modules/.package-lock.json
	npm --prefix ui run build
