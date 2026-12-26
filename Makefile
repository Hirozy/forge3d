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

# The GPUI experiment has its own workspace, lockfile and build outputs.
.PHONY: gpui gpui-release gpui-test gpui-smoke
GPUI_MANIFEST := experiments/gpui/Cargo.toml
GPUI_OUT := $(CARGO_TARGET_DIR)/gpui
GPUI_ARGS = --manifest-path $(GPUI_MANIFEST) --locked --target-dir "$(GPUI_OUT)"

gpui:
	$(CARGO) build $(GPUI_ARGS)
	@if [ "$$(uname -s)" = Darwin ]; then sh experiments/gpui/macos.sh "$(GPUI_OUT)/debug"; fi

gpui-release:
	$(CARGO) build $(GPUI_ARGS) --release
	@if [ "$$(uname -s)" = Darwin ]; then \
		sh experiments/gpui/macos.sh "$(GPUI_OUT)/release" && \
		ditto -c -k --sequesterRsrc --keepParent "$(GPUI_OUT)/release/Forge3D GPUI.app" \
			"$(GPUI_OUT)/release/Forge3D-GPUI-macOS.zip"; \
	fi

gpui-test:
	$(CARGO) fmt --manifest-path $(GPUI_MANIFEST) --all -- --check
	$(CARGO) test $(GPUI_ARGS)
	$(CARGO) clippy $(GPUI_ARGS) --all-targets -- -D warnings

# The smoke binary drives the UI and must never replace the regular app.
gpui-smoke: GPUI_OUT := $(CARGO_TARGET_DIR)/gpui/smoke
gpui-smoke:
	$(CARGO) build $(GPUI_ARGS) --features smoke
	python3 experiments/gpui/smoke.py "$(GPUI_OUT)/debug/forge3d-gpui"
