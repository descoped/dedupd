#!/bin/sh
# Put the dedupd command inside the app.
#
# The app installs, updates, starts and stops the daemon by running the
# `dedupd` it carries (`dedupd daemon install` copies that binary to the daemon's
# home folder and registers the launchd agent). Xcode runs this after it has
# compiled the app and before it signs the bundle, so the command is sealed
# into the app's signature.
#
# Writes: <app>/Contents/Helpers/dedupd
set -eu

# The unit tests never start the command inside the app, so the analysis run on GitHub (sonar.yml) leaves it out
# and saves the optimised build of the whole daemon. Nothing that is released or installed sets this.
if [ "${DEDUPD_SKIP_DAEMON:-}" = 1 ]; then
  echo "note: DEDUPD_SKIP_DAEMON is set, so the dedupd command is not put into the app"
  exit 0
fi

app=$(cd "$(dirname "$0")/.." && pwd)
root=$(cd "$app/.." && pwd)

# Xcode runs scripts with a minimal PATH that has neither rustup nor Homebrew.
PATH="$HOME/.cargo/bin:/opt/homebrew/bin:/opt/homebrew/opt/rustup/bin:/usr/local/bin:$PATH"
export PATH
if ! command -v cargo >/dev/null 2>&1; then
  echo "error: cargo not found. Install Rust from https://rustup.rs and build again." >&2
  exit 1
fi

cd "$root"
# DEDUPD_SOURCES can leave a model source out, as in the client (sources.sh).
sources=$(sh "$app/scripts/sources.sh" cargo)
# shellcheck disable=SC2086 # separate arguments, or none
cargo build --quiet --release -p dedupd $sources

target=${CARGO_TARGET_DIR:-$root/target}
helpers="$TARGET_BUILD_DIR/$CONTENTS_FOLDER_PATH/Helpers"
mkdir -p "$helpers"
# A new file in place of the old one, never written over: macOS kills a program
# whose file changes under it, and a trial daemon may run from here.
rm -f "$helpers/dedupd"
cp "$target/release/dedupd" "$helpers/dedupd"

# A command inside a signed app needs a signature of its own, with the
# hardened runtime so that the app can be notarised. Without a signing
# identity (a build with signing turned off) it gets an ad-hoc one.
identity=${EXPANDED_CODE_SIGN_IDENTITY:-}
[ -n "$identity" ] || identity=-

# A release build also needs a signed time from Apple's server, or Apple
# refuses to notarise it. Other builds skip it, so they work without a network.
timestamp=--timestamp=none
if [ "${CONFIGURATION:-}" = Release ] && [ "$identity" != - ]; then
  timestamp=--timestamp
fi
codesign --force --sign "$identity" --options runtime "$timestamp" \
  --identifier io.descoped.dedupd.daemon "$helpers/dedupd"
