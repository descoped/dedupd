#!/bin/sh
# Which model sources a build has (DEDUPD_SOURCES), for the scripts that run
# cargo and for release.sh.
#
# DEDUPD_SOURCES is a list of sources with commas between them, such as
# `huggingface`. Unset, empty or `all` is every source. Hugging Face is in
# every build. Each other source is a cargo feature of the same name, and one
# that is not listed is not compiled in.
#
# usage: sources.sh cargo      the arguments for cargo; nothing for every source
#        sources.sh left-out   the sources this build does not have, one a line
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
# The sources that can be left out are the default features of dedupd-api.
optional=$(sed -n 's/^default = \[\(.*\)\]$/\1/p' "$root/crates/dedupd-api/Cargo.toml" | tr -d '" ' | tr ',' ' ')
[ -n "$optional" ] || { echo "error: crates/dedupd-api/Cargo.toml lists no default features" >&2; exit 1; }

chosen=$(printf %s "${DEDUPD_SOURCES:-all}" | tr -d ' ' | tr ',' ' ')
[ "$chosen" != all ] || chosen="huggingface $optional"
for source in $chosen; do
  case " huggingface $optional " in
    *" $source "*) ;;
    *) echo "error: DEDUPD_SOURCES names $source; the sources are huggingface $optional" >&2; exit 2 ;;
  esac
done

case " $chosen " in
  *" huggingface "*) ;;
  *) echo "error: DEDUPD_SOURCES leaves huggingface out, which every build has" >&2; exit 2 ;;
esac

features=
left_out=
for source in $optional; do
  case " $chosen " in
    *" $source "*) features="$features --features $source" ;;
    *) left_out="$left_out $source" ;;
  esac
done
case "${1:-}" in
  cargo) [ -z "$left_out" ] || echo "--no-default-features$features" ;;
  left-out) for source in $left_out; do echo "$source"; done ;;
  *) echo "usage: sources.sh cargo | left-out" >&2; exit 2 ;;
esac
