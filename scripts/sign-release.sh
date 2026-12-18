#!/usr/bin/env bash
# Signs a release's SHA256SUMS with Beckon's release key, and publishes the release.
#
#   scripts/sign-release.sh v2.1.0            shows what it is about to vouch for, asks, signs, uploads, publishes
#   scripts/sign-release.sh v2.1.0 --yes      does not ask before signing (the key's password is still asked for)
#   scripts/sign-release.sh v2.1.0 --key FILE signs with the key in FILE (default: $BECKON_RELEASE_KEY, or
#                                             ~/.minisign/beckon-release.key)
#   scripts/sign-release.sh v2.1.0 --no-attestation-check   signs although some files have no build attestation
#
# Why this exists. The checksums of a release are published next to the files they vouch for, so anyone who can
# change the files on GitHub can change the checksums to match. Beckon's updater and install.sh therefore install
# only from a SHA256SUMS that carries a signature by the release key, which is kept off GitHub: this script is
# the one place that key is used, on your computer. The Release workflow leaves each release as a draft, which
# nobody can download and no copy of Beckon can see; this signs it and makes it public. See docs/code-signing.md.
#
# Needs: gh (logged in as the owner), minisign, sha256sum or shasum.
set -euo pipefail

say()  { printf '\033[36m==>\033[0m %s\n' "$*"; }
die()  { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

tag="" yes=0 attestations=1
key="${BECKON_RELEASE_KEY:-$HOME/.minisign/beckon-release.key}"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --yes|-y) yes=1 ;;
    --no-attestation-check) attestations=0 ;;
    --key) [ "$#" -ge 2 ] || die "--key needs a file"; key="$2"; shift ;;
    -h|--help) sed -n '2,/^[^#]/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
    -*) die "unknown option $1" ;;
    *) [ -z "$tag" ] || die "give one release only"; tag="$1" ;;
  esac
  shift
done
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || die "give a release like v2.1.0 or v2.1.0-alpha.1 (see --help)"

root="$(git rev-parse --show-toplevel)"
cd "$root"
pub=crates/beckon-update/release-key.pub
if grep -q PLACEHOLDER "$pub"; then
  die "$pub is still the placeholder, so nothing signed now could ever be trusted. Make the real key first: docs/code-signing.md"
fi
command -v gh > /dev/null || die "gh is needed (https://cli.github.com)"
command -v minisign > /dev/null || die "minisign is needed (for example: sudo apt install minisign, or brew install minisign)"
if command -v sha256sum > /dev/null; then sha() { sha256sum "$@"; }
elif command -v shasum > /dev/null; then sha() { shasum -a 256 "$@"; }
else die "sha256sum or shasum is needed"; fi
[ -f "$key" ] || die "the release key is not at $key. Put it there, or say where it is with --key FILE (docs/code-signing.md)"

repo="$(gh repo view --json nameWithOwner --jq .nameWithOwner)"
login="$(gh api user --jq .login)"
[ "$login" = "${repo%%/*}" ] || die "gh is logged in as '$login', but $repo belongs to '${repo%%/*}'. Run: gh auth switch --user ${repo%%/*}"
draft="$(gh release view "$tag" --repo "$repo" --json isDraft --jq .isDraft)" || die "there is no release $tag on $repo (the Release workflow makes it)"

work="$(mktemp -d)"
cleanup() { if [ -n "${work:-}" ] && [ -d "$work" ]; then rm -r -- "$work"; fi; }
trap cleanup EXIT

say "Fetching what $tag has, to check it before vouching for it"
mkdir "$work/release"
gh release download "$tag" --repo "$repo" --dir "$work/release" --pattern '*'
cd "$work/release"
[ -f SHA256SUMS ] || die "$tag has no SHA256SUMS"
rm -f SHA256SUMS.minisig   # a signature already there is replaced, and is not one of the files that are vouched for

# Everything listed is there and matches, and everything there is listed: the signature will cover exactly this.
sha -c --strict SHA256SUMS > "$work/check.txt" 2>&1 || { cat "$work/check.txt" >&2; die "some file on the release does not match SHA256SUMS: do not sign it"; }
count=0
for file in *; do
  [ "$file" = SHA256SUMS ] && continue
  grep -q "^[0-9a-f]\{64\}  \*\{0,1\}$file\$" SHA256SUMS || die "$file is on the release but not in SHA256SUMS: do not sign it"
  count=$((count + 1))
done
echo "    $count files, each matching its checksum, and nothing on the release that is not listed"

# That the files are what this repository's Release workflow built, not something put there afterwards.
if [ "$attestations" = 1 ]; then
  bad=0
  for file in *; do
    [ "$file" = SHA256SUMS ] && continue
    gh attestation verify "$file" --repo "$repo" > /dev/null 2>&1 || { echo "    no valid build attestation: $file" >&2; bad=$((bad + 1)); }
  done
  [ "$bad" = 0 ] || die "$bad of $count files have no valid build attestation from $repo (they can take a minute to appear, or gh may be too old; --no-attestation-check skips this). Do not sign what you cannot account for"
  echo "    every file has a valid build attestation from $repo's workflow"
fi

commit="$(git -C "$root" rev-parse --verify -q "$tag^{commit}" || true)"
echo
echo "    $tag is ${commit:-a tag that is not here (git fetch --tags)}"
echo "    You are about to vouch, for every Beckon that updates itself, for exactly these files:"
sed 's/^\([0-9a-f]\{12\}\)[0-9a-f]*  /    \1…  /' SHA256SUMS
echo
if [ "$yes" = 0 ]; then
  read -r -p "Sign $tag with the key in $key? [y/N] " reply
  [[ "$reply" =~ ^[Yy]$ ]] || die "stopped; nothing was signed"
fi

say "Signing (the key's password is asked for next)"
# The plain form of a minisign signature (-l), which is what the program, install.sh and OpenSSL can all check.
minisign -S -l -s "$key" -m SHA256SUMS -x SHA256SUMS.minisig -t "beckon $tag"
# With the key that the program carries, not whatever key was used: a signature by any other would be refused by
# every copy of Beckon, and it is better to find that out here.
minisign -V -p "$root/$pub" -m SHA256SUMS -x SHA256SUMS.minisig > /dev/null \
  || die "that key is not the one in $pub, which is the one Beckon trusts: nothing was uploaded"
echo "    the signature checks out with $pub"

say "Uploading the signature"
gh release upload "$tag" SHA256SUMS.minisig --repo "$repo" --clobber
if [ "$draft" = true ]; then
  say "Publishing $tag"
  gh release edit "$tag" --repo "$repo" --draft=false
else
  echo "    $tag was already public; it now has its signature"
fi

# What anyone downloading it gets, checked the way they will check it.
say "Checking what GitHub now serves"
mkdir "$work/served"
for attempt in 1 2 3 4 5 6; do
  rm -f "$work/served"/*
  if gh release download "$tag" --repo "$repo" --dir "$work/served" --pattern 'SHA256SUMS*' 2> /dev/null \
     && minisign -V -p "$root/$pub" -m "$work/served/SHA256SUMS" -x "$work/served/SHA256SUMS.minisig" > /dev/null 2>&1; then
    echo "    SHA256SUMS and SHA256SUMS.minisig of $tag verify with Beckon's release key"
    exit 0
  fi
  [ "$attempt" = 6 ] || { echo "    (not there yet; trying again)"; sleep 5; }
done
die "the published signature does not verify. Look at https://github.com/$repo/releases/tag/$tag"
