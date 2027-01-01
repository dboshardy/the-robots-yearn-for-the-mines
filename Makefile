# The Robots Yearn for the Mines: development tasks. Run `make help`.
#
# Variables:
#   GODOT    Godot 4.7 executable. Default: found by tools/find-godot.sh
#            (PATH, then the usual install folders). To set it once, put
#            GODOT=/path/to/godot in a file named local.mk next to this one.
#   PROFILE  debug or release (default: debug)
#   ARGS     extra game arguments for run/shot, e.g. ARGS="--wave=5000"
#   CARGO    cargo executable (default: cargo)
#
# Windows: run make from Git Bash (installed by `make setup`). Tools installed
# after the terminal was opened are not on its PATH yet; the defaults below
# fall back to their usual install folders.

# Personal settings (GODOT, CARGO, ...), not committed.
-include local.mk

PROFILE ?= debug
ARGS    ?=

ifeq ($(OS),Windows_NT)
  # Recipes need a POSIX shell (cp, mkdir -p, test). Without one, make runs
  # commands directly and fails with "CreateProcess ... cannot find the file".
  ifneq ($(shell sh -c "echo yes"),yes)
    $(error No POSIX shell found. Run make from Git Bash, or run tools/setup-windows.ps1 first)
  endif
  WIN_HOME  := $(subst \,/,$(USERPROFILE))
  CARGO_FALLBACK := $(wildcard $(WIN_HOME)/.cargo/bin/cargo.exe)
  ifeq ($(shell sh -c "command -v cargo"),)
    CARGO ?= $(or $(CARGO_FALLBACK),cargo)
  endif
endif

ifeq ($(origin GODOT),undefined)
  GODOT := $(or $(shell sh tools/find-godot.sh),godot)
endif
CARGO   ?= cargo

ifeq ($(PROFILE),release)
  CARGO_PROFILE_FLAG := --release
else
  CARGO_PROFILE_FLAG :=
endif

ifeq ($(OS),Windows_NT)
  LIB := godot_bridge.dll
else
  UNAME_S := $(shell uname -s)
  ifeq ($(UNAME_S),Darwin)
    LIB := libgodot_bridge.dylib
  else
    LIB := libgodot_bridge.so
  endif
endif

LIB_SRC := target/$(PROFILE)/$(LIB)
LIB_DST := game/bin/$(LIB)

# Screenshots on a machine without a display (Linux CI, containers) need a
# virtual X server and the OpenGL renderer.
ifneq ($(DISPLAY),)
  SHOT_PREFIX :=
  SHOT_RENDER :=
else ifeq ($(UNAME_S),Linux)
  SHOT_PREFIX := xvfb-run -a -s "-screen 0 1600x900x24"
  SHOT_RENDER := --rendering-driver opengl3 --rendering-method gl_compatibility
endif

.DEFAULT_GOAL := help
.PHONY: help setup doctor build release test lint fmt fmt-check bench budget import run edit showcase shot smoke ci clean

help: ## List targets
	@grep -E '^[a-zA-Z_-]+:.*?## ' $(MAKEFILE_LIST) | awk 'BEGIN {FS = ":.*?## "}; {printf "  %-10s %s\n", $$1, $$2}'

setup: ## Install Rust, Godot and build tools (Windows: winget, macOS: Homebrew)
ifeq ($(OS),Windows_NT)
	powershell -ExecutionPolicy Bypass -File tools/setup-windows.ps1
else ifeq ($(UNAME_S),Darwin)
	@command -v brew >/dev/null || { echo "Homebrew not found: install from https://brew.sh"; exit 1; }
	command -v rustup >/dev/null || brew install rustup
	rustup default stable
	rustup component add rustfmt clippy
	brew install --cask godot
else
	@command -v rustup >/dev/null || { echo "Install Rust: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"; exit 1; }
	rustup default stable
	rustup component add rustfmt clippy
	@command -v "$(GODOT)" >/dev/null || echo "Install Godot 4.7 from https://godotengine.org/download/linux/ and put it on PATH as 'godot', or pass GODOT=/path/to/godot"
endif

doctor: ## Check that the required tools are installed
	@"$(CARGO)" --version || (echo "Rust not found ($(CARGO)). Install it (make setup, or https://rustup.rs), open a new terminal, or pass CARGO=/path/to/cargo" && exit 1)
	@$(check_godot)
	@echo "Godot: $(GODOT)"
	@"$(GODOT)" --version

build: ## Build the Godot extension and copy it into game/bin
	@command -v "$(CARGO)" >/dev/null || { echo "cargo not found ($(CARGO)). Run 'make doctor'."; exit 1; }
	$(CARGO) build -p godot-bridge $(CARGO_PROFILE_FLAG)
	@mkdir -p game/bin
	cp $(LIB_SRC) $(LIB_DST)

release: ## Build the extension with optimizations
	$(MAKE) build PROFILE=release

test: ## Run the automated tests
	$(CARGO) test --workspace

lint: ## Run clippy
	$(CARGO) clippy --workspace --all-targets -- -D warnings

fmt: ## Format Rust code
	$(CARGO) fmt --all

fmt-check: ## Fail if Rust code is not formatted
	$(CARGO) fmt --all -- --check

budget: ## What one large ore deposit pays for, from the tuning file; ARGS="medium" or "large" for other map sizes
	@$(CARGO) run -q -p game-core --example ore_budget -- $(ARGS)

bench: ## Time the game tick at 5k and 20k drones, 1 thread vs all threads
	$(CARGO) bench -p game-core

# The first headless import crashes on exit with godot-rust after the import
# has finished. A second import exits cleanly. The leading '-' lets make
# continue past the first crash.
define godot_import
	@$(check_godot)
	-"$(GODOT)" --headless --path game --import
	@test -f game/.godot/extension_list.cfg || { echo "Godot import failed: game/.godot/extension_list.cfg missing"; exit 1; }
	"$(GODOT)" --headless --path game --import
endef

# Stops with instructions when GODOT is not an executable.
check_godot = test -f "$(GODOT)" || command -v "$(GODOT)" >/dev/null 2>&1 || { \
	echo "Godot not found (GODOT=$(GODOT))."; \
	echo "Install Godot 4.7 (make setup), or tell make where it is, either:"; \
	echo "  make run GODOT=\"/c/path/to/Godot_v4.7-stable_win64.exe\""; \
	echo "or once, in a file named local.mk in the repository folder:"; \
	echo "  GODOT=/c/path/to/Godot_v4.7-stable_win64.exe"; \
	exit 1; }

import: build ## Import Godot assets headless (first run, or after adding assets)
	$(godot_import)

# Godot registers GDExtensions during import. Without it the game cannot see
# the Battle class, so import on first run.
game/.godot/extension_list.cfg:
	$(godot_import)

# Godot reads class names (class_name) from this cache when the game runs,
# so re-import whenever a script changes (new classes after a pull).
CLASS_CACHE := game/.godot/global_script_class_cache.cfg
$(CLASS_CACHE): $(wildcard game/scripts/*.gd) | game/.godot/extension_list.cfg
	"$(GODOT)" --headless --path game --import
	@touch $(CLASS_CACHE)

run: release game/.godot/extension_list.cfg $(CLASS_CACHE) ## Build (optimized), then run the game
	@$(check_godot)
	"$(GODOT)" --path game -- $(ARGS)

showcase: build game/.godot/extension_list.cfg $(CLASS_CACHE) ## Model showcase: Gatling gun firing in every damage state
	@$(check_godot)
	"$(GODOT)" --path game res://showcase.tscn -- $(ARGS)

edit: build game/.godot/extension_list.cfg $(CLASS_CACHE) ## Build, then open the project in the Godot editor
	@$(check_godot)
	"$(GODOT)" --editor --path game

shot: build game/.godot/extension_list.cfg $(CLASS_CACHE) ## Screenshot after 4,000 drones walk for 6 s (shots/shot.png)
	@mkdir -p shots
	$(SHOT_PREFIX) "$(GODOT)" --path game $(SHOT_RENDER) -- --wave=4000 --ticks=120 --shot=$(CURDIR)/shots/shot.png $(ARGS)

smoke: build game/.godot/extension_list.cfg $(CLASS_CACHE) ## Run the game headless for 60 ticks with 4,000 drones and print stats
	"$(GODOT)" --headless --path game -- --smoke --wave=4000 --ticks=60

mission-sim: ## Play the first mission headless at full speed (about 30 s), print the course of the battle
	$(CARGO) test --release -p game-core --test mission_sim -- --ignored --nocapture --test-threads=1

ci: fmt-check lint test build ## What CI runs

clean: ## Remove build output
	$(CARGO) clean
	rm -rf game/bin game/.godot shots
