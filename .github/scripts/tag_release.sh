#!/usr/bin/env bash
# Tags the commit a crate version was published from as `vVERSION`, unless
# that tag exists already. Used by the publish workflow after `cargo publish`;
# tested by test_tag_release.py.
#
# Environment:
#   NAME, VERSION  the crate and version
#   PUBLISHED      "true" if this run just published it from HEAD
#   CRATE_URL      where to download the published .crate (tests override it)
#
# A version published in this run was published from HEAD. Otherwise (a
# re-run after a failed tag push, or a later push to `release`) the commit
# comes from the crate itself: `cargo publish` records the commit it
# packaged in `.cargo_vcs_info.json`. That holds whatever the merge style,
# and never mistakes a later commit for the published one.
set -euo pipefail

tag="v$VERSION"
if git ls-remote --exit-code --tags origin "refs/tags/$tag" >/dev/null; then
  echo "$tag already exists; nothing to do."
  exit 0
fi

if [ "${PUBLISHED:-false}" = true ]; then
  commit=$(git rev-parse HEAD)
else
  url=${CRATE_URL:-https://static.crates.io/crates/$NAME/$NAME-$VERSION.crate}
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  if ! curl -sSfL --max-time 60 \
    -A 'liquid-glass publish workflow (github.com/edsonayllon/liquid-glass)' \
    -o "$tmp/crate" "$url"; then
    # Fail, so the run shows red and a re-run can tag it.
    echo "::error::Couldn't download $url to find the commit $NAME $VERSION was published from."
    exit 1
  fi
  info=$(tar -xzOf "$tmp/crate" "$NAME-$VERSION/.cargo_vcs_info.json" 2>/dev/null || true)
  [ -n "$info" ] || info='{}'
  commit=$(jq -r '.git.sha1 // empty' <<<"$info")
  if [ "$(jq -r '.git.dirty // false' <<<"$info")" = true ]; then
    echo "::warning::$NAME $VERSION was published from uncommitted changes on top of $commit, so $tag wasn't created."
    exit 0
  fi
fi

if [ -z "$commit" ]; then
  echo "::warning::$NAME $VERSION doesn't record the commit it was published from, so $tag wasn't created."
  exit 0
fi
if ! git cat-file -e "$commit^{commit}" 2>/dev/null; then
  echo "::warning::$NAME $VERSION was published from $commit, which isn't in this repository, so $tag wasn't created."
  exit 0
fi

git tag "$tag" "$commit"
git push origin "$tag"
echo "Tagged $commit as $tag."
