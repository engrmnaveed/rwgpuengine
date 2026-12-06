#!/bin/sh
# Fetches the photographs of levels 1 to 3 (piece E9) into DIR, outside the repository, and checks
# each against the SHA-256 in assets.tsv. Data files only (JPEG), from Poly Haven, all CC0.
#
#   realism/fetch.sh DIR       then   ow realism pack DIR
#
# Poly Haven's API asks for a User-Agent that names the tool; nothing about the person is sent.
set -eu
dir=${1:?usage: fetch.sh DIR}
here=$(cd "$(dirname "$0")" && pwd)
if command -v sha256sum >/dev/null 2>&1; then sum="sha256sum"; else sum="shasum -a 256"; fi
grep -v '^#' "$here/assets.tsv" | tail -n +2 | while IFS="$(printf '\t')" read -r asset map url sha bytes licence page authors metres; do
  out="$dir/polyhaven/$asset/${url##*/}"
  mkdir -p "$dir/polyhaven/$asset"
  if [ ! -f "$out" ] || [ "$($sum "$out" | cut -d' ' -f1)" != "$sha" ]; then
    curl -fsS --retry 6 --retry-all-errors --retry-delay 2 -A "rwgpuengine-study/0.1" -o "$out" "$url"
  fi
  got=$($sum "$out" | cut -d' ' -f1)
  if [ "$got" != "$sha" ]; then
    echo "SHA-256 differs for $url: $got" >&2
    exit 1
  fi
  echo "ok $asset $map $bytes bytes ($licence, $page)"
done
echo "now: ow realism pack $dir"
