#!/usr/bin/env bash
# Prints the version in Cargo.toml, and checks that it fits what is built.
#
# Usage: scripts/version.sh [tag that is built] [true for a test version]
set -euo pipefail
version="$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)"
[ -n "$version" ] || { echo "Cargo.toml has no version" >&2; exit 1; }
if [ -n "${1:-}" ] && [ "$1" != "v$version" ]; then
  echo "The tag is $1, but Cargo.toml says $version" >&2
  exit 1
fi
if [ "${2:-}" = true ] && ! [[ "$version" =~ -test\.[0-9]+$ ]]; then
  echo "Cargo.toml says $version, which is not a test version" >&2
  exit 1
fi
echo "$version"
