# Build and run Flausch. Paths can be overridden: make apk ANDROID_HOME=… JAVA_HOME=…
# The SDK versions CI and F-Droid use, so build.rs doesn't pick whatever is newest.
include android/sdk.env
ANDROID_HOME     ?= $(HOME)/Android/Sdk
# The pinned NDK if it is installed, otherwise the newest one.
ANDROID_NDK_ROOT ?= $(or $(wildcard $(ANDROID_HOME)/ndk/$(ANDROID_NDK_VERSION)),$(lastword $(sort $(wildcard $(ANDROID_HOME)/ndk/*))))
JAVA_HOME        ?= $(HOME)/.local/opt/jdk-21
TARGET           ?= aarch64-linux-android
AVD              ?= flausch

export ANDROID_HOME ANDROID_NDK_ROOT JAVA_HOME ANDROID_PLATFORM ANDROID_BUILD_TOOLS_VERSION
export PATH := $(HOME)/.cargo/bin:$(PATH)

.PHONY: run run-mcp test check check-android deny ci apk apk-release install emulator site clean platform

run:            ## Run the app on the desktop
	cargo run

# Slint's MCP server: agents read the element tree, send input and take screenshots over
# http://127.0.0.1:$(MCP_PORT)/mcp. Desktop only (Android would need the INTERNET permission).
# SLINT_BACKEND=headless runs it without a window.
MCP_PORT ?= 8080
run-mcp:        ## Run the app on the desktop with Slint's MCP server for coding agents
	SLINT_EMIT_DEBUG_INFO=1 SLINT_MCP_PORT=$(MCP_PORT) cargo run --features slint/mcp

test:           ## Run unit tests
	cargo test

check:          ## Format check and lints
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings

check-android:  ## Lints for the Android code (platform/android.rs, android_main)
	cargo clippy --lib --target $(TARGET) -- -D warnings

deny:           ## Advisories, licenses and sources of dependencies (needs cargo-deny)
	cargo deny check

ci: check check-android test deny  ## Everything CI runs, except the APK build

apk: platform    ## Build the debug app "Flausch Dev" (target/debug/apk/flausch-dev.apk)
	cargo apk build -p flausch-dev --lib --target $(TARGET)

# Without absolute paths in the binary, the APK is the same wherever it is built (reproducible for F-Droid).
# CI and F-Droid use a minimal toolchain; with rust-src installed, rustc would write its local path instead of
# /rustc/<commit>. TZ: cargo-apk stores the ZIP timestamps in local time.
RUST_SRC    = $(shell rustc --print sysroot)/lib/rustlib/src/rust
RUST_COMMIT = $(shell rustc -vV | sed -n 's/^commit-hash: //p')
apk-release: platform  ## Build the release APK of Flausch (target/release/apk/flausch.apk)
	TZ=UTC RUSTFLAGS="--remap-path-prefix=$(CURDIR)=/build --remap-path-prefix=$${CARGO_HOME:-$$HOME/.cargo}=/cargo \
	  --remap-path-prefix=$(RUST_SRC)=/rustc/$(RUST_COMMIT)" \
	  cargo apk build --lib --release --target $(TARGET)

install: platform  ## Build, install and start "Flausch Dev" on a connected device/emulator
	cargo apk run -p flausch-dev --lib --target $(TARGET)

platform:       ## Link platforms/android-<targetSdk> to the pinned platform for cargo-apk
	@android/link-platform.sh

emulator:       ## Start the Android emulator (then: make install TARGET=x86_64-linux-android)
	$(ANDROID_HOME)/emulator/emulator -avd $(AVD)

site:           ## Build the website into target/site (deployed by .github/workflows/pages.yml)
	rm -rf target/site
	mkdir -p target/site/fonts target/site/screenshots
	cp -r website/. target/site/
	cp ui/fonts/Montez-Regular.ttf ui/fonts/Montez-LICENSE.txt target/site/fonts/
	cp fastlane/metadata/android/en-US/images/icon.png target/site/icon.png
	cp -r fastlane/metadata/android/en-US/images/phoneScreenshots target/site/screenshots/en
	cp -r fastlane/metadata/android/de-DE/images/phoneScreenshots target/site/screenshots/de

clean:
	cargo clean
