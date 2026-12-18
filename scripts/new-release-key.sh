#!/usr/bin/env bash
# Makes Beckon's release key, and puts its public half where the program and the install script read it.
#
#   scripts/new-release-key.sh                 the secret key goes to ~/.minisign/beckon-release.key
#   scripts/new-release-key.sh --key FILE      ... or to FILE
#
# It asks for a password for the secret key: choose one you will not lose, and keep the key (and a copy of it) off
# GitHub and off any computer you do not control: whoever has it and the password can sign a Beckon update that
# every copy installs. Run this once; docs/code-signing.md says what to do with the result. It will not overwrite a
# secret key that is already there.
#
# Needs: minisign.
set -euo pipefail

say() { printf '\033[36m==>\033[0m %s\n' "$*"; }
die() { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

key="${BECKON_RELEASE_KEY:-$HOME/.minisign/beckon-release.key}"
while [ "$#" -gt 0 ]; do
  case "$1" in
    --key) [ "$#" -ge 2 ] || die "--key needs a file"; key="$2"; shift ;;
    -h|--help) sed -n '2,/^[^#]/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) die "unknown option $1 (see --help)" ;;
  esac
  shift
done

command -v minisign > /dev/null || die "minisign is needed (for example: sudo apt install minisign, or brew install minisign)"
cd "$(git rev-parse --show-toplevel)"
pub=crates/beckon-update/release-key.pub
script=website/install.sh
[ ! -e "$key" ] || die "there is already a secret key at $key; this will not replace it. Move it away first if you really mean to start again (copies of Beckon that carry the old public key will not trust the new one: see docs/code-signing.md, \"Changing the key\")"
mkdir -p "$(dirname "$key")"

say "Making the key (you will be asked for a password, twice)"
tmp="$(mktemp -d)"
trap 'rm -r -- "$tmp"' EXIT
# minisign 2 makes a post-quantum SLH-DSA key unless told to make an Ed25519 one, and the program and install.sh
# check Ed25519 only (earlier versions of minisign have no such option and make Ed25519 keys).
ed25519=()
help="$(minisign -h 2>&1 || true)"
case "$help" in *"use an Ed25519 key"*) ed25519=(-E) ;; esac
minisign -G ${ed25519[@]+"${ed25519[@]}"} -p "$tmp/release-key.pub" -s "$key"
cp "$tmp/release-key.pub" "$pub"
line="$(sed -n 2p "$pub")"
[ -n "$line" ] || die "minisign wrote no public key"
case "$line" in RW*) ;; *) die "that is not an Ed25519 key (the program checks only those); the secret key at $key must not be used" ;; esac

# The same key, word for word, in the install script: a test (cargo test -p beckon-update) fails if the two differ.
sed -i.bak "s|^RELEASE_KEY=.*|RELEASE_KEY=\"$line\"|" "$script" && rm -f "$script.bak"
grep -q "^RELEASE_KEY=\"$line\"\$" "$script" || die "could not put the key into $script"

say "Done"
echo "    secret key:  $key   (keep it, and a copy of it, safe and off GitHub; never commit it)"
echo "    public key:  $pub"
echo "                 $script"
echo "    $(sed -n 1p "$pub")"
echo
echo "Commit the two public files, run: cargo test -p beckon-update, and release as usual (scripts/release.sh)."
