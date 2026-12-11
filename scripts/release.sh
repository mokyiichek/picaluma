#!/usr/bin/env bash
# Picaluma release helper for macOS / Linux (uses git and the GitHub CLI `gh`, signed in as
# the repo owner with `gh auth login`; no token is read or stored here).
#
#   scripts/release.sh bump 0.7.67              set the version in every file that carries it
#   scripts/release.sh tag 0.7.67               tag the committed release and push main + tag
#   scripts/release.sh publish 0.7.67 NOTES.md  wait for the tag's CI, then publish its draft
#
# The commit message should start "Picaluma 0.7.67: …" (CI then builds only the tag).
set -euo pipefail
cd "$(dirname "$0")/.."
REPO=mokyiichek/picaluma

usage() { sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'; exit 1; }
[[ $# -ge 2 ]] || usage
cmd=$1 ver=${2#v}
[[ $ver =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "version must look like 0.7.67"; exit 1; }
tag="v$ver"

case $cmd in
  bump)
    # package.json, package-lock.json (its two "version" lines at the top), tauri.conf.json,
    # Cargo.toml; Cargo.lock follows on the next cargo build.
    perl -0pi -e "s/(\"version\": \")[^\"]+/\${1}$ver/" package.json src-tauri/tauri.conf.json
    perl -0pi -e "s/\A(\{\s*\"name\": \"picaluma\",\s*\"version\": \")[^\"]+(\".*?\"\": \{\s*\"name\": \"picaluma\",\s*\"version\": \")[^\"]+/\${1}$ver\${2}$ver/s" package-lock.json
    perl -0pi -e "s/^version = \"[^\"]+\"/version = \"$ver\"/m" src-tauri/Cargo.toml
    (cd src-tauri && cargo update -p picaluma --offline >/dev/null 2>&1 || true)
    grep -m1 '"version"' package.json src-tauri/tauri.conf.json
    grep -m2 '"version"' package-lock.json
    grep -m1 '^version' src-tauri/Cargo.toml
    grep -q "^## $ver " CHANGELOG.md || echo "reminder: add '## $ver — $(date +%F)' to the top of CHANGELOG.md"
    ;;
  tag)
    [[ -z $(git status --porcelain) ]] || { echo "commit first: the tree has changes"; git status --short; exit 1; }
    [[ $(git branch --show-current) == main ]] || { echo "not on main"; exit 1; }
    grep -q "\"version\": \"$ver\"" package.json || { echo "package.json is not $ver: run bump first"; exit 1; }
    git tag "$tag"
    git push origin main "$tag"
    ;;
  publish)
    notes=${3:-}
    [[ -f $notes ]] || { echo "notes file needed: scripts/release.sh publish $ver NOTES.md"; exit 1; }
    echo "waiting for the CI run of $tag…"
    run=""
    for _ in $(seq 1 40); do
      run=$(gh run list -R $REPO --workflow build.yml --branch "$tag" --limit 1 --json databaseId -q '.[0].databaseId' 2>/dev/null || true)
      [[ -n $run ]] && break
      sleep 15
    done
    [[ -n $run ]] || { echo "no CI run found for $tag"; exit 1; }
    # "No macOS runner acquired" is GitHub capacity: `gh run rerun $run --failed`.
    # "403 required agreement is missing": Mok accepts the new Apple agreement, then rerun.
    gh run watch -R $REPO "$run" --exit-status --interval 30 || { echo "CI failed: gh run view -R $REPO $run --log-failed"; exit 1; }
    gh release edit -R $REPO "$tag" --draft=false --latest --title "Picaluma $ver" --notes-file "$notes"
    gh release view -R $REPO "$tag" --json url,assets -q '.url, (.assets[] | "  \(.name)  \(.size / 1048576 | floor) MB")'
    echo "Installed copies offer Update Now at startup and in Help › About."
    ;;
  *) usage ;;
esac
