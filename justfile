# dedupd development recipes. Run `just` to list them.

# Where xcodebuild puts what it builds for the app (not committed).
derived := "build/DerivedData"
# Every xcodebuild call for the app starts like this.
xcb := "xcodebuild -scheme Dedupd -destination 'platform=macOS,arch=arm64' -derivedDataPath " + derived
# Which UI tests run: all, or some, each as -only-testing:DedupdUITests/<class>/<test>.
uitests := env("DEDUPD_UITESTS", "-only-testing:DedupdUITests")

default:
    @just --list --unsorted

# ---------------------------------------------------------------- Rust

# Build the dedupd binary (target/release/dedupd)
build:
    cargo build --release

# Run all Rust tests
test:
    cargo test --workspace

# Clippy with warnings as errors
lint:
    cargo clippy --workspace --all-targets -- -D warnings

# Format the Rust code
fmt:
    cargo fmt --all

# The Rust gate: formatting, clippy and tests, and the build with Hugging Face as its only source
check:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test --workspace
    cargo clippy --workspace --all-targets --no-default-features -- -D warnings
    cargo test -p dedupd-api -p dedupd-core --no-default-features

# Re-record the control API answers the app's contract tests read, and the
# app profiles' answers the canned daemon gives
fixtures:
    DEDUPD_UPDATE_FIXTURES=1 cargo test -p dedupd-server --test frontends control_api_answers_match_the_recorded_ones
    DEDUPD_UPDATE_FIXTURES=1 cargo test -p dedupd-core --test canned_profiles
    DEDUPD_UPDATE_FIXTURES=1 cargo test -p dedupd --test commands the_recorded_example_of_the_

# Copy the version in Cargo.toml to the app
sync-version:
    #!/usr/bin/env bash
    set -euo pipefail
    VERSION=$(grep '^version' Cargo.toml | head -1 | sed 's/.*"\(.*\)".*/\1/')
    printf '// Synced from Cargo.toml\nMARKETING_VERSION = %s\nCURRENT_PROJECT_VERSION = %s\n' "$VERSION" "$VERSION" > macos-app/Version.xcconfig
    echo "Updated: macos-app/Version.xcconfig ($VERSION)"

# ---------------------------------------------------------------- macOS app

# Build the Rust client for the app and refresh its Swift bindings
app-bindings:
    sh macos-app/scripts/build-rust-client.sh

# Generate macos-app/Dedupd.xcodeproj from project.yml
app-gen:
    cd macos-app && xcodegen generate

# Lint the Swift code
app-lint:
    cd macos-app && swiftlint lint --config .swiftlint.yml --strict

# Build the app
app-build: app-gen
    cd macos-app && {{xcb}} -quiet build

# Run the app's unit tests, the control API contract tests among them
app-unit: app-gen
    cd macos-app && {{xcb}} -only-testing:DedupdTests test

# Run the app's UI tests against canned daemons (takes over the screen for a minute)
app-uitest *settings: app-gen
    cd macos-app && rm -rf build/UITestResults.xcresult && {{xcb}} {{uitests}} -resultBundlePath build/UITestResults.xcresult {{settings}} test

# Run all the app's tests: unit and UI
app-test: app-gen
    cd macos-app && rm -rf build/UITestResults.xcresult && {{xcb}} -resultBundlePath build/UITestResults.xcresult test

# The app gate: lint, build and unit tests
app-check: app-lint app-build app-unit

# Export the pictures the UI tests took to macos-app/build/screenshots
app-screenshots:
    #!/usr/bin/env bash
    set -euo pipefail
    cd macos-app
    RESULT_BUNDLE="build/UITestResults.xcresult"
    OUT_DIR="build/screenshots"
    if [ ! -d "$RESULT_BUNDLE" ]; then
        echo "No test results found. Run 'just app-uitest' first."
        exit 1
    fi
    rm -rf "$OUT_DIR" && mkdir -p "$OUT_DIR"
    xcrun xcresulttool export attachments --path "$RESULT_BUNDLE" --output-path "$OUT_DIR" > /dev/null
    python3 - "$OUT_DIR" <<'PY'
    import json, os, shutil, sys
    out = sys.argv[1]
    with open(os.path.join(out, "manifest.json")) as f:
        tests = json.load(f)
    for test in tests:
        for attachment in test.get("attachments", []):
            source = os.path.join(out, attachment.get("exportedFileName", ""))
            name = attachment.get("suggestedHumanReadableName", "")
            # The pictures the tests name start with a number; the rest is
            # what Xcode records by itself.
            if os.path.exists(source) and name[:1].isdigit():
                shutil.move(source, os.path.join(out, name.split("_")[0] + ".png"))
            elif os.path.isfile(source):
                os.remove(source)
    PY
    echo "Screenshots saved to macos-app/$OUT_DIR"

# End to end against a running daemon: the app finds a model, downloads it and lists it. Use a daemon with a scratch home.
app-live address home model="bartowski/SmolLM2-135M-Instruct-GGUF:Q4_K_M": app-gen
    cd macos-app && rm -rf build/LiveResults.xcresult && TEST_RUNNER_DEDUPD_LIVE_ADDRESS={{address}} TEST_RUNNER_DEDUPD_LIVE_HOME={{home}} TEST_RUNNER_DEDUPD_LIVE_MODEL={{model}} {{xcb}} -only-testing:DedupdUITests/DedupdUITests/testLiveDaemonDownloadsAModel -resultBundlePath build/LiveResults.xcresult test

# Build the app and start it in place of the one that runs; it appears in the menu bar
app-run: app-build
    sh macos-app/scripts/quit-app.sh
    open macos-app/{{derived}}/Build/Products/Debug/Dedupd.app

# A fast round trip: build, put the app into /Applications, bring the installed daemon to the same build, open the app
app-install: app-build
    sh macos-app/scripts/dev-install.sh macos-app/{{derived}}/Build/Products/Debug/Dedupd.app

# Start the app's window on a canned daemon (running, downloading or notRunning), on one of its screens
app-preview fixture="running" pane="library": app-build
    open -n macos-app/{{derived}}/Build/Products/Debug/Dedupd.app --args -uiTestFixture {{fixture}} -pane {{pane}}

# A release build signed with Developer ID, in a disk image, without sending it to Apple; `just app-package huggingface` leaves the other model sources out
app-package sources="all": app-gen
    DEDUPD_SOURCES={{sources}} sh macos-app/scripts/release.sh --skip-notary

# The release: the last version check, sign with Developer ID, have Apple notarise it, and leave macos-app/build/release/dedupd-<version>.dmg and the signed appcast.xml
app-release: app-gen
    sh macos-app/scripts/release.sh

# The last version check alone: is the version ready to be released? Builds nothing
app-release-check:
    sh macos-app/scripts/release.sh --check

# Publish what app-release made: tag v<version>, push the tag, and make the GitHub release with the disk image and the feed (installed copies then offer it)
app-publish:
    sh macos-app/scripts/publish.sh

# Release on GitHub's machines: the last version check, then tag v<version> here and push it (the workflow signs, has Apple notarise, and leaves a draft release to publish)
release-tag:
    sh macos-app/scripts/release.sh --check
    v=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1) && git tag "v$v" && git push origin "v$v"

# Open the app icon in Icon Composer (macos-app/Dedupd/AppIcon.icon: the monogram and the instrument behind it, as SVG layers)
app-icon:
    open -a "/Applications/Xcode.app/Contents/Applications/Icon Composer.app" macos-app/Dedupd/AppIcon.icon
