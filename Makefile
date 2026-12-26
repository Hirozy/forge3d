.PHONY: build desktop release debug clean package test smoke ui

CARGO ?= cargo
CARGO_TARGET_DIR ?= target

# Cargo profiles and the smoke tests share ui/dist. Finish each Make goal
# before another can regenerate or clean those assets.
.NOTPARALLEL:

# Make parses "build debug" as two goals. An explicit profile handles the
# entire build, so skip the default release executable in that case.
profile := $(sort $(filter debug release,$(MAKECMDGOALS)))
ifneq ($(word 2,$(profile)),)
$(error Choose either debug or release)
endif

ifeq ($(profile),)
build: desktop
else
build: ; @:
endif

desktop debug: ui/node_modules/.package-lock.json
	node ui/desktop.mjs build $(if $(filter debug,$@),debug,release)

release: package

clean:
	$(CARGO) clean --target-dir "$(CARGO_TARGET_DIR)"
	$(RM) -r ui/dist crates/desktop/gen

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
