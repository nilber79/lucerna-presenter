#!/usr/bin/env bash
# Puts a system's download on the Releases page. Each system calls this for
# itself when it is done, so the first one makes the release and the others
# add to it.
#
# Usage: scripts/publish.sh <tag> <commit> <notes file> <file>...
# Needs GH_TOKEN. GitHub refuses (403) when the workflow file was changed on
# the branch after the build started: don't push while a build runs.
set -euo pipefail
tag="$1" commit="$2" notes="$3"
shift 3

there() { gh release view "$tag" > /dev/null 2>&1; }
if ! there; then
  # Another system may be making it at this very moment.
  gh release create "$tag" --target "$commit" --prerelease \
    --title "Lucerna Presenter $tag" --notes-file "$notes" || { sleep 5; there; }
fi
gh release upload "$tag" --clobber "$@"
gh release edit "$tag" --title "Lucerna Presenter $tag" --notes-file "$notes"
