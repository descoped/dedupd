#!/bin/sh
# Make the app's release: a disk image that opens on any Mac without a warning.
#
# The app is distributed outside the App Store. For macOS to open it without
# complaint it has to be signed with the team's Developer ID certificate and
# notarised: Apple's service scans it and issues a ticket, which is then
# stapled to the app and to the disk image so that the check also passes on a
# Mac that is offline.
#
# Steps: a last version check, archive a Release build, check its signatures
# and its version, have Apple notarise the app, staple it, put it in a disk
# image, sign that, have Apple notarise the image, staple it, ask macOS
# whether it would open both, and write the signed update feed (appcast.xml)
# that installed copies read to offer the new version.
#
# The last version check refuses a release before anything is built when:
#   - the version in Cargo.toml is not three numbers (0.3.0; no -rc suffix,
#     which a build number cannot carry);
#   - it is not greater than the latest published release on GitHub;
#   - the tag v<version> exists already;
#   - the working tree has changes, or HEAD is not on origin/main;
#   - there are no release notes in macos-app/release-notes/<version>.md, or the
#     notes of an earlier tagged version differ from what its tag holds;
#   - the app has no update key, or it is not the one in the keychain.
# After the build it checks that the app's version and build number are that
# version.
#
# Needs, on this Mac:
#   - the "Developer ID Application" certificate with its private key in the
#     keychain;
#   - a notary credential stored in the keychain under the name in
#     DEDUPD_NOTARY_PROFILE (default: dedupd-notary), made once with
#     `xcrun notarytool store-credentials`;
#   - the update key: its private half in the keychain (Sparkle's
#     generate_keys), its public half as SPARKLE_PUBLIC_KEY in
#     Developer.xcconfig;
#   - gh, signed in, to ask GitHub for the latest release.
#
# On a build machine without those keychain items (the release workflow,
# .github/workflows/release.yml), these take their place:
#   DEDUPD_NOTARY_KEY, DEDUPD_NOTARY_KEY_ID, DEDUPD_NOTARY_ISSUER
#                   the App Store Connect API key (.p8 file), its id and its
#                   issuer, for notarytool;
#   SPARKLE_KEY_FILE
#                   a file holding the update key's private half, as
#                   `generate_keys -x` writes it;
#   DEDUPD_RELEASE_TAG
#                   the tag the release is made for (v<version>), pushed
#                   already: it must name this commit, where a local release
#                   refuses a tag that exists.
#
# Usage: release.sh [--skip-notary | --check]
#   --skip-notary   stop short of Apple: the image is signed but not
#                   notarised, and is named so that nobody ships it. The
#                   version check only warns, and the feed is written only
#                   when the update key is there.
#   --check         run the last version check only, and build nothing. On a
#                   Mac without the update key it leaves that part to the
#                   release workflow, which has the key.
#
# Writes: macos-app/build/release/dedupd-<version>.dmg and appcast.xml.
# A release made on this Mac is published with `just app-publish`, after the
# owner has looked at both. The release workflow (`just release-tag`) leaves a
# draft release that the owner publishes on GitHub.
set -eu

app_dir=$(cd "$(dirname "$0")/.." && pwd)
identity="Developer ID Application"
profile=${DEDUPD_NOTARY_PROFILE:-dedupd-notary}
notary_key=${DEDUPD_NOTARY_KEY:-}
sparkle_key=${SPARKLE_KEY_FILE:-}
release_tag=${DEDUPD_RELEASE_TAG:-}
notarise=yes
check_only=no
case "${1:-}" in
  --skip-notary) notarise=no ;;
  --check) check_only=yes ;;
  "") ;;
  *) echo "usage: release.sh [--skip-notary | --check]" >&2; exit 2 ;;
esac
# The model sources this build does without (DEDUPD_SOURCES, sources.sh). The
# public release has them all.
left_out=$(sh "$app_dir/scripts/sources.sh" left-out)
if [ -n "$left_out" ] && [ "$notarise" = yes ]; then
  echo "error: DEDUPD_SOURCES leaves a source out, and the release has them all; use just app-package" >&2
  exit 2
fi
repo=descoped/dedupd
sparkle=$app_dir/build/DerivedData/SourcePackages/artifacts/sparkle/Sparkle/bin

out=$app_dir/build/release
archive=$out/Dedupd.xcarchive
app=$out/Dedupd.app

fail() {
  echo "error: $*" >&2
  exit 1
}

step() {
  printf '\n== %s\n' "$*"
}

# notarytool with the team's credential: the API key when one is given, else
# the keychain profile.
notarytool() {
  if [ -n "$notary_key" ]; then
    xcrun notarytool "$@" --key "$notary_key" --key-id "${DEDUPD_NOTARY_KEY_ID:?}" \
      --issuer "${DEDUPD_NOTARY_ISSUER:?}"
  else
    xcrun notarytool "$@" --keychain-profile "$profile"
  fi
}

# The public half of the update key that signs this release: from the key file
# when one is given, else from the keychain.
sparkle_public_key() {
  if [ -n "$sparkle_key" ]; then
    swift "$app_dir/scripts/sparkle-public-key.swift" "$sparkle_key"
  else
    "$sparkle/generate_keys" -p 2>/dev/null
  fi
}

# A refusal of a real release; for a package that is only checked, a warning.
# With --check every refusal is listed, and the check fails at its end.
refused=no
refuse() {
  if [ "$check_only" = yes ]; then
    echo "refused: $*" >&2
    refused=yes
    return 0
  fi
  if [ "$notarise" = yes ]; then
    fail "$*"
  fi
  echo "warning: $* (a real release would stop here)" >&2
}

# Whether version $1 is greater than version $2, by the numbers between the
# dots.
greater() {
  [ "$1" != "$2" ] && [ "$(printf '%s\n%s\n' "$1" "$2" | sort -t. -k1,1n -k2,2n -k3,3n | tail -1)" = "$1" ]
}

step "The last version check"
cd "$app_dir/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
echo "Cargo.toml says $version."
echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' ||
  fail "the version \"$version\" is not three numbers such as 0.3.0; a build number cannot carry anything else."
latest=$(gh release view --repo "$repo" --json tagName --jq .tagName 2>/dev/null | sed 's/^v//') ||
  latest=""
if [ -z "$latest" ]; then
  refuse "GitHub did not say which release is the latest (is gh signed in?)."
elif ! greater "$version" "$latest"; then
  refuse "$version is not greater than the latest release, $latest. Raise the version in Cargo.toml first."
else
  echo "The latest release is $latest; $version is greater."
fi
if [ -n "$release_tag" ]; then
  # The workflow builds a tag that was pushed: it must be this version's, and
  # name this commit.
  [ "$release_tag" = "v$version" ] || refuse "the tag $release_tag is not v$version, the version in Cargo.toml."
  [ "$(git rev-parse "$release_tag^{commit}" 2>/dev/null)" = "$(git rev-parse HEAD)" ] ||
    refuse "the tag $release_tag does not name the commit being built."
elif git rev-parse -q --verify "refs/tags/v$version" >/dev/null ||
  git ls-remote --exit-code --tags origin "refs/tags/v$version" >/dev/null 2>&1; then
  refuse "the tag v$version exists already."
fi
if [ -n "$(git status --porcelain)" ]; then
  refuse "the working tree has changes; a release is built from a commit."
fi
git fetch -q origin main 2>/dev/null || true
# Every tag, so the notes of each version that is out are compared (a tag pushed from CI or another Mac).
git fetch -q --tags origin 2>/dev/null || true
git merge-base --is-ancestor HEAD origin/main 2>/dev/null ||
  refuse "HEAD is not on origin/main; a release is built from main."
notes=$app_dir/release-notes/$version.md
[ -s "$notes" ] || refuse "there are no release notes in macos-app/release-notes/$version.md; the update offer shows them."
# The notes of a release that is out are part of it: the update offer and the
# GitHub release show them. Changing them later would leave the notes of a
# published release different from what its users were shown, so each tagged
# version's notes must be what the tag holds.
# v0.5.1 is tagged but was never published (0.5.2 replaced it; its release is a
# draft), so its notes were removed with it.
unpublished=" v0.5.1 "
for tag in $(git tag --list 'v[0-9]*'); do
  case "$unpublished" in *" $tag "*) continue ;; esac
  old=macos-app/release-notes/${tag#v}.md
  git cat-file -e "$tag:$old" 2>/dev/null || continue
  git diff --quiet "$tag" HEAD -- "$old" ||
    refuse "the release notes of $tag ($old) differ from what the tag holds; the notes of a release that is out are not changed. Restore it with: git checkout $tag -- $old"
done

# The update key: the app's public half (Developer.xcconfig, or a
# Local.xcconfig over it) and the private half must match, or installed
# copies could never take this release.
xcodebuild -resolvePackageDependencies -scheme Dedupd -derivedDataPath "$app_dir/build/DerivedData" \
  -project "$app_dir/Dedupd.xcodeproj" -quiet >/dev/null ||
  fail "Xcode could not fetch the Sparkle package (is this Mac online?)."
public_key=$(xcodebuild -showBuildSettings -scheme Dedupd -configuration Release \
  -project "$app_dir/Dedupd.xcodeproj" 2>/dev/null | sed -n 's/^ *SPARKLE_PUBLIC_KEY = //p' | head -1)
key_place=${sparkle_key:+in SPARKLE_KEY_FILE}
key_place=${key_place:-in the keychain}
feed=yes
if [ -z "$public_key" ]; then
  refuse "SPARKLE_PUBLIC_KEY is empty in Developer.xcconfig: a release without it could never be updated. Make the key with $sparkle/generate_keys and put the public key printed there."
  feed=no
elif ! private_half=$(sparkle_public_key); then
  if [ "$check_only" = yes ] && [ -z "$sparkle_key" ]; then
    echo "This Mac has no update key; the release workflow checks it."
  else
    refuse "there is no usable update key $key_place."
  fi
  feed=no
elif [ "$private_half" != "$public_key" ]; then
  refuse "the update key $key_place is not the one the app carries (SPARKLE_PUBLIC_KEY)."
  feed=no
else
  echo "The app carries the update key, and its private half is $key_place."
fi
if [ "$check_only" = yes ]; then
  [ "$refused" = no ] || fail "the last version check refused $version for the reasons above."
  echo "The last version check passed for $version."
  exit 0
fi
# The feed is written only for a release that goes to people: a package
# that is only checked must never leave a feed that points at its image.
[ "$notarise" = yes ] || feed=no

# Everything this needs is checked before the long build starts.
security find-identity -v -p codesigning | grep -q "\"$identity:" ||
  fail "no \"$identity\" certificate with a private key in the keychain."
if [ "$notarise" = yes ] && [ -n "$notary_key" ]; then
  notarytool history >/dev/null 2>&1 ||
    fail "Apple did not take the API key in DEDUPD_NOTARY_KEY (with its key id and issuer)."
elif [ "$notarise" = yes ]; then
  notarytool history >/dev/null 2>&1 ||
    fail "no usable notary credential named \"$profile\" in the keychain. Store one with
       xcrun notarytool store-credentials $profile --key <AuthKey.p8> --key-id <key id> --issuer <issuer id>
       or run this with --skip-notary to stop short of Apple."
fi

# What notarisation requires of a signature, checked here so that a mistake
# shows up in seconds and not after an upload.
check_signature() {
  details=$(codesign --display --verbose=4 "$1" 2>&1)
  for wanted in "Authority=$identity" "Timestamp=" "(runtime)"; do
    case $details in
      *"$wanted"*) ;;
      *) fail "$1 is not signed for release: \"$wanted\" is missing from its signature." ;;
    esac
  done
  entitlements=$(codesign --display --entitlements - --xml "$1" 2>/dev/null || true)
  case $entitlements in
    *get-task-allow*) fail "$1 carries the get-task-allow entitlement, which Apple refuses." ;;
    *) ;;
  esac
}

# Send a file to Apple, wait for the answer, and stop with Apple's own log
# when the answer is not "Accepted".
notarise() {
  log=$out/notary-$(basename "$1").log
  notarytool submit "$1" --wait 2>&1 | tee "$log"
  if ! grep -q "status: Accepted" "$log"; then
    id=$(sed -n 's/^ *id: //p' "$log" | head -1)
    if [ -n "$id" ]; then
      notarytool log "$id" >&2 || true
    fi
    fail "Apple did not accept $(basename "$1")."
  fi
}

step "Archive a Release build"
# Without this a build calls itself <version>-dev (crates/dedupd-api/build.rs).
export DEDUPD_RELEASE=1
built_from=$(git rev-parse HEAD)
rm -rf "$out"
mkdir -p "$out"
# publish.sh tags this commit, and refuses when HEAD has moved since.
echo "$built_from" >"$out/commit"
cd "$app_dir"
set --
if [ -n "$left_out" ]; then
  # The public feed holds the build with every source, and an update from it
  # would bring them back: this one does not look for updates.
  set -- SPARKLE_PUBLIC_KEY=
fi
xcodebuild -scheme Dedupd -destination 'generic/platform=macOS' -configuration Release \
  -derivedDataPath build/DerivedData -archivePath "$archive" -quiet archive "$@"
ditto "$archive/Products/Applications/Dedupd.app" "$app"
built=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
build_number=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleVersion' "$app/Contents/Info.plist")
inside=$("$app/Contents/Helpers/dedupd" --version | awk '{print $2}')
[ "$built" = "$version" ] && [ "$build_number" = "$version" ] && [ "$inside" = "$version" ] ||
  fail "the build is not one version: the app says $built (build $build_number), the dedupd inside it $inside, Cargo.toml $version."
echo "The app, its build number and the dedupd inside it are all $version."
for source in $left_out; do
  # Not its name, its addresses nor a word of its client, in any file.
  if found=$(LC_ALL=C grep -rlai -- "$source" "$app"); then
    fail "$source was to be left out, and is in: $found"
  fi
  echo "Nothing of $source is in the app or the dedupd inside it."
done

step "Sign the updater's helpers for release"
# Xcode signs Sparkle.framework when it copies it in, but not the programs
# inside it, which keep Sparkle's own ad-hoc signature; Apple notarises
# nothing that holds an ad-hoc signature. The app is not sandboxed, so the
# XPC services Sparkle offers for sandboxed apps are not used and are
# removed. The helpers, the framework and then the app are signed again,
# inside out, as Sparkle's documentation says.
sparkle_framework=$app/Contents/Frameworks/Sparkle.framework
for service in SUEnableInstallerLauncherService SUEnableDownloaderService; do
  [ "$(/usr/libexec/PlistBuddy -c "Print :$service" "$app/Contents/Info.plist" 2>/dev/null)" != true ] ||
    fail "Info.plist turns on $service, which needs the XPC services this script removes."
done
rm -rf "$sparkle_framework/Versions/B/XPCServices" "$sparkle_framework/XPCServices"
for helper in "$sparkle_framework/Versions/B/Autoupdate" "$sparkle_framework/Versions/B/Updater.app" "$sparkle_framework"; do
  codesign --force --sign "$identity" --timestamp --options runtime "$helper"
done
codesign --force --sign "$identity" --timestamp --options runtime \
  --preserve-metadata=entitlements,requirements,flags "$app"

step "Check the signatures of dedupd $version"
codesign --verify --deep --strict "$app"
check_signature "$app"
check_signature "$app/Contents/Helpers/dedupd"
check_signature "$sparkle_framework"
check_signature "$sparkle_framework/Versions/B/Autoupdate"
check_signature "$sparkle_framework/Versions/B/Updater.app"
echo "The app, the dedupd command and the updater inside it are signed for release."

if [ "$notarise" = yes ]; then
  step "Have Apple notarise the app"
  ditto -c -k --keepParent "$app" "$out/Dedupd.zip"
  notarise "$out/Dedupd.zip"
  xcrun stapler staple "$app"
  rm "$out/Dedupd.zip"
  dmg=$out/dedupd-$version.dmg
else
  dmg=$out/dedupd-$version${left_out:+-without-$(printf %s "$left_out" | tr '\n' '-')}-not-notarised.dmg
fi

step "Make the disk image"
staging=$out/image
mkdir -p "$staging"
ditto "$app" "$staging/Dedupd.app"
ln -s /Applications "$staging/Applications"
# hdiutil fails now and then with "Resource busy" while Spotlight or another
# image holds a device; it is tried three times, with its own message shown.
tries=0
until hdiutil create -quiet -volname "dedupd $version" -srcfolder "$staging" -format UDZO -ov "$dmg"; do
  tries=$((tries + 1))
  [ "$tries" -lt 3 ] || fail "hdiutil could not make the disk image (see its message above)."
  echo "hdiutil failed; trying again in 5 seconds." >&2
  sleep 5
done
rm -rf "$staging"
codesign --sign "$identity" --timestamp "$dmg"

if [ "$notarise" = yes ]; then
  step "Have Apple notarise the disk image"
  notarise "$dmg"
  xcrun stapler staple "$dmg"

  step "Ask macOS whether it would open them"
  xcrun stapler validate "$app"
  xcrun stapler validate "$dmg"
  spctl --assess --type execute --verbose=2 "$app"
  spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
fi

if [ "$feed" = yes ]; then
  step "Write the signed update feed"
  # The feed of the latest release is the start, so it keeps the earlier
  # entries; the new entry points at this release's disk image.
  feed_dir=$out/feed
  rm -rf "$feed_dir"
  mkdir -p "$feed_dir"
  if [ -n "$latest" ]; then
    gh release download "v$latest" --repo "$repo" --pattern appcast.xml --dir "$feed_dir" 2>/dev/null ||
      echo "The latest release has no feed yet; this is the first entry."
  fi
  cp "$dmg" "$feed_dir/"
  [ -s "$notes" ] && cp "$notes" "$feed_dir/$(basename "$dmg" .dmg).md"
  if [ -n "$sparkle_key" ]; then
    set -- --ed-key-file "$sparkle_key"
  else
    set --
  fi
  "$sparkle/generate_appcast" "$@" --download-url-prefix "https://github.com/$repo/releases/download/v$version/" \
    --maximum-deltas 0 --embed-release-notes "$feed_dir"
  "$sparkle/sign_update" "$@" --verify "$feed_dir/appcast.xml"
  grep -q "<sparkle:version>$version</sparkle:version>" "$feed_dir/appcast.xml" ||
    fail "the feed has no entry for $version."
  grep -q "url=\"https://github.com/$repo/releases/download/v$version/dedupd-$version.dmg\"" "$feed_dir/appcast.xml" ||
    fail "the feed's entry for $version does not point at this release's disk image."
  cp "$feed_dir/appcast.xml" "$out/appcast.xml"
  echo "The feed is signed and offers $version: $out/appcast.xml"
fi

step "Done"
shasum -a 256 "$dmg"
if [ "$notarise" = no ]; then
  echo "Signed but not notarised: macOS will warn about this image on another Mac. Do not ship it."
else
  echo "Look at both, then publish with: just app-publish"
fi
