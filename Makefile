.PHONY: build test smoke ui

CARGO ?= cargo
CARGO_TARGET_DIR ?= target

# Cargo builds and embeds the UI whenever the web sources change.
build:
	$(CARGO) build --release --locked --target-dir "$(CARGO_TARGET_DIR)"
	install -m 755 "$(CARGO_TARGET_DIR)/release/forge3d" ./forge3d

test:
	$(CARGO) fmt --all -- --check
	$(CARGO) test --locked
	$(CARGO) clippy --locked --all-targets -- -D warnings

smoke: build
	node web/smoke.mjs

web/node_modules/.package-lock.json: web/package-lock.json web/package.json
	npm --prefix web ci --no-audit --no-fund

ui: web/node_modules/.package-lock.json
	npm --prefix web run build
