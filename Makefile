.PHONY: build desktop debug release package clean test smoke
.DEFAULT_GOAL := build
.NOTPARALLEL:

CARGO ?= cargo
CARGO_TARGET_DIR ?= target
PYTHON ?= python3
HOST_OS := $(shell uname -s)
BUILD = $(CARGO) build --locked --bin forge3d --target-dir "$(CARGO_TARGET_DIR)"

# "make build debug" and "make build release" each build just one profile.
profile := $(sort $(filter debug release,$(MAKECMDGOALS)))
ifneq ($(word 2,$(profile)),)
$(error Choose either debug or release)
endif

ifeq ($(profile),)
build: desktop
else
build: ; @:
endif

desktop debug:
	$(BUILD) $(if $(filter desktop,$@),--release)
ifeq ($(HOST_OS),Darwin)
	CARGO="$(CARGO)" sh scripts/package-macos.sh "$(CARGO_TARGET_DIR)/$(if $(filter desktop,$@),release,debug)"
endif

release: package
package: desktop
ifeq ($(HOST_OS),Darwin)
	sh scripts/package-macos.sh "$(CARGO_TARGET_DIR)/release" --archives
else ifeq ($(OS),Windows_NT)
	powershell -NoProfile -ExecutionPolicy Bypass -File scripts/package-windows.ps1
endif

clean:
	$(CARGO) clean --target-dir "$(CARGO_TARGET_DIR)"

test:
	$(CARGO) fmt --all -- --check
	$(CARGO) test --workspace --locked
	$(CARGO) clippy --workspace --locked --all-targets -- -D warnings
	$(CARGO) clippy --locked -p forge3d --all-targets --features smoke -- -D warnings

# Keep the automated UI driver out of the regular app and its MCP endpoint.
smoke:
	$(BUILD)
	$(CARGO) build --locked --bin forge3d --features smoke --target-dir "$(CARGO_TARGET_DIR)/smoke"
	$(PYTHON) -B crates/desktop/smoke.py "$(CARGO_TARGET_DIR)/smoke/debug/forge3d" "$(CARGO_TARGET_DIR)/debug/forge3d"

# Existing development shortcuts build the same app.
.PHONY: gpui gpui-release gpui-test gpui-smoke
gpui: debug
gpui-release: release
gpui-test: test
gpui-smoke: smoke
