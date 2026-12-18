#!/bin/sh
# Installs Beckon on Linux, the way that suits the system:
#
#   curl -fsSL https://beckon.omsingh.me/install.sh | sh
#
# On Debian, Ubuntu, Mint and the like it installs the .deb with apt; on Fedora and openSUSE the .rpm; on Arch and
# Manjaro the Arch package. Those are system packages: they put Beckon in the applications menu, set up the
# permission it needs to type (/dev/uinput), and are removed with the system's own tools. Anywhere else it unpacks
# the download into your home folder (~/.local), which needs no password at all.
#
# It downloads from this project's GitHub releases, checks the file against the release's SHA256SUMS, checks that
# list against the signature Beckon's author put on it (with a key that is not kept on GitHub, and is written into
# this script, which comes from beckon.omsingh.me), and says what it is about to do before it does it. Read it
# first if you like: it is this file, https://beckon.omsingh.me/install.sh, or
# https://github.com/omsingh02/beckon/blob/main/website/install.sh.
#
# Options, after `sh -s --` when piping:
#   --user           install into ~/.local with no password, even where a package would do
#   --version TAG    a particular release, such as v2.0.0 (the newest signed one with a Linux download is the default)
#   --uninstall      remove Beckon again, however it was installed
#   --help           this text
set -eu

REPO="${BECKON_REPO:-omsingh02/beckon}"
# The list of releases is the releases feed, an ordinary page of github.com. (GitHub's programming interface would also
# do, but it allows an address only 60 requests an hour, which a campus or a mobile network shares between thousands.)
FEED="${BECKON_FEED:-https://github.com/$REPO/releases.atom}"
DOWNLOADS="${BECKON_DOWNLOADS:-https://github.com/$REPO/releases/download}"
# The key that signs every release's SHA256SUMS: the second line of a minisign public key file. It is also carried by
# the program (crates/beckon-update/release-key.pub), which checks its own updates with it: keep the two the same.
# It is not read from the environment, the network or a release: a key that could be supplied from outside would let
# whoever supplied it sign what they liked.
RELEASE_KEY="RWQBNRYsHCxiyBjLenvaa//Q5+e5MeRObalxIcJfjYHTs2gpL2hRZ6Ut"

if [ -t 1 ]; then
    BOLD="$(printf '\033[1m')"; RED="$(printf '\033[31m')"; YELLOW="$(printf '\033[33m')"; OFF="$(printf '\033[0m')"
else
    BOLD="" RED="" YELLOW="" OFF=""
fi
say()  { printf '%s==>%s %s\n' "$BOLD" "$OFF" "$*"; }
note() { printf '    %s\n' "$*"; }
warn() { printf '%swarning:%s %s\n' "$YELLOW" "$OFF" "$*" >&2; }
die()  { printf '%serror:%s %s\n' "$RED" "$OFF" "$*" >&2; exit 1; }

usage() {
    cat <<'TEXT'
Installs Beckon on Linux.

  curl -fsSL https://beckon.omsingh.me/install.sh | sh
  curl -fsSL https://beckon.omsingh.me/install.sh | sh -s -- --user

Options:
  --user           install into ~/.local with no password, even where a package would do
  --version TAG    a particular release, such as v2.0.0 (the newest signed one with a Linux download is the default)
  --uninstall      remove Beckon again, however it was installed
  --help           this text

Only releases signed with Beckon's release key are installed.
TEXT
}

mode=install
force_user=0
want=""
while [ "$#" -gt 0 ]; do
    case "$1" in
        --user) force_user=1 ;;
        --uninstall) mode=uninstall ;;
        --version)
            [ "$#" -ge 2 ] || die "--version needs a release, such as v2.0.0"
            want="$2"; shift
            printf '%s' "$want" | grep -Eq '^v?[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$' || die "that is not a release number (try v2.0.0)" ;;
        --help|-h) usage; exit 0 ;;
        *) die "unknown option $1 (see --help)" ;;
    esac
    shift
done

# --- What this is running on ---------------------------------------------------------------
[ "$(uname -s)" = Linux ] || die "this installer is for Linux. Windows and macOS have their own downloads: https://beckon.omsingh.me/#download"
case "$(uname -m)" in
    x86_64|amd64) ;;
    *) die "Beckon is built for 64-bit Intel and AMD processors ($(uname -m) is something else). You can build it from source: https://github.com/$REPO#building-from-source" ;;
esac
if ldd --version 2>&1 | grep -qi musl; then
    die "Beckon needs the GNU C library (glibc), and this system (Alpine, for example) uses musl."
fi

have() { command -v "$1" > /dev/null 2>&1; }
if have curl; then
    fetch() { curl -fsSL --retry 2 -o "$2" "$1"; }
    fetch_text() { curl -fsSL --retry 2 "$1"; }
    exists() { curl -fsIL "$1" > /dev/null 2>&1; }
elif have wget; then
    fetch() { wget -q -O "$2" "$1"; }
    fetch_text() { wget -q -O - "$1"; }
    exists() { wget -q --spider "$1" > /dev/null 2>&1; }
else
    die "this needs curl or wget to download Beckon: install one (for example: sudo apt install curl) and run it again"
fi

# Whether $2, a release's SHA256SUMS.minisig, is the release key's signature of exactly $1, the SHA256SUMS next to
# it. The list of checksums on a release page vouches for the files on it only as far as the page can be trusted:
# whoever can change the files there can change the list to match. So the list is believed only with a signature
# from the key above. Returns 0 if it is, 1 if it is not, 2 if there is nothing here to check it with.
signed_by_release_key() {
    if have minisign; then
        # Any failure is "not signed by the key", including a file that is no signature at all (which it reports as 2).
        minisign -V -m "$1" -x "$2" -P "$RELEASE_KEY" > /dev/null 2>&1 || return 1
        return 0
    fi
    # Without minisign, OpenSSL 3 or newer (Arch already ships 4) can do it: Beckon signs in minisign's plain form, which is ordinary Ed25519
    # over the file. The key is `Ed`, its id (8 bytes) and the key (32); the signature `Ed`, the id, and 64 bytes.
    have openssl && openssl version 2> /dev/null | grep -q -E '^OpenSSL ([3-9]|[1-9][0-9])\.' || return 2   # not LibreSSL
    have od && have tail && have head || return 2
    key="$tmp/release-key.raw"; sig="$tmp/sums-sig.raw"
    printf '%s' "$RELEASE_KEY" | openssl base64 -d -A > "$key" 2> /dev/null || return 1
    sed -n 2p "$2" | tr -d '\r ' | openssl base64 -d -A > "$sig" 2> /dev/null || return 1
    [ "$(wc -c < "$key" | tr -d ' ')" = 42 ] && [ "$(wc -c < "$sig" | tr -d ' ')" = 74 ] || return 1
    # The same kind of signature (`Ed`, not the pre-hashed `ED`) and the same key id: these ten bytes.
    [ "$(od -An -tx1 -N10 "$key" | tr -d ' \n')" = "$(od -An -tx1 -N10 "$sig" | tr -d ' \n')" ] || return 1
    # The key in the form OpenSSL reads: the fixed header of an Ed25519 public key, then the 32 bytes.
    { printf '\060\052\060\005\006\003\053\145\160\003\041\000'; tail -c 32 "$key"; } > "$tmp/release-key.der"
    tail -c 64 "$sig" > "$tmp/sums.sig"
    openssl pkeyutl -verify -pubin -inkey "$tmp/release-key.der" -keyform DER -rawin -in "$1" -sigfile "$tmp/sums.sig" > /dev/null 2>&1 || return 1
}

# Who may change the system: root, or someone who can ask for it with sudo.
as_root=""
can_root=1
if [ "$(id -u)" -ne 0 ]; then
    if have sudo; then as_root="sudo"; elif have doas; then as_root="doas"; else can_root=0; fi
fi

# What to tell the person about the password: only when one will be asked for (not for root).
asks=""
if [ -n "$as_root" ]; then asks=" (it asks for your password)"; fi

# The way to install: a package of this system's kind, or the plain download in ~/.local.
method=tarball
manager=""
if [ "$force_user" = 0 ] && [ "$can_root" = 1 ]; then
    if have apt-get && have dpkg; then method=deb; manager=apt-get
    elif have dnf; then method=rpm; manager=dnf
    elif have zypper; then method=rpm; manager=zypper
    elif have yum; then method=rpm; manager=yum
    elif have pacman; then method=arch; manager=pacman
    fi
fi

# --- Taking Beckon away -------------------------------------------------------------------
# A package of this system, and/or an install in the home folder: either, or both, can be there.
packaged=""
if have dpkg-query && [ "$(dpkg-query -W -f='${Status}' beckon 2> /dev/null)" = "install ok installed" ]; then packaged=deb
elif have rpm && rpm -q beckon > /dev/null 2>&1; then packaged=rpm
elif have pacman && pacman -Q beckon > /dev/null 2>&1; then packaged=arch
fi
in_home=0
if [ -x "${HOME:-/nonexistent}/.local/bin/beckon" ]; then in_home=1; fi

if [ "$mode" = uninstall ]; then
    [ -n "$packaged" ] || [ "$in_home" = 1 ] || die "Beckon does not seem to be installed (no package, and no ~/.local/bin/beckon)"
    case "$packaged" in
        deb) say "Removing the Beckon package$asks"; $as_root apt-get remove -y beckon ;;
        rpm)
            say "Removing the Beckon package$asks"
            if have dnf; then $as_root dnf remove -y beckon
            elif have zypper; then $as_root zypper --non-interactive remove beckon
            else $as_root yum remove -y beckon; fi ;;
        arch) say "Removing the Beckon package$asks"; $as_root pacman -R --noconfirm beckon ;;
    esac
    if [ "$in_home" = 0 ]; then
        say "Beckon is removed. Your paired phones are kept in ~/.config/beckon; delete that folder to forget them."
        exit 0
    fi
    # The copy in the home folder is taken away by the download's own script, which knows what it put where.
    method=tarball
fi

# --- Which release -------------------------------------------------------------------------
tag=""
if [ -n "$want" ]; then
    case "$want" in v*) tag="$want" ;; *) tag="v$want" ;; esac
else
    say "Looking for the newest Beckon release"
    listing="$(fetch_text "$FEED")" || die "could not reach GitHub to see the releases (is the network up?)"
    stable=""
    preview=""
    # Newest first. A release counts only if it has the Linux download and the signature that vouches for it (the
    # earliest releases have no signature, and are not installed by this script). A stable one is preferred; while there is
    # none (Beckon's 2.0 releases are still alphas), the newest pre-release will do. (A release is a pre-release
    # when its number has a hyphen: 2.0.0-alpha.4. The links inside a release's notes are written with &quot;, so
    # only the link that is the release's own matches.)
    for candidate in $(printf '%s' "$listing" | grep -o 'releases/tag/v[0-9][0-9A-Za-z.+-]*"' | sed 's|releases/tag/||; s|"$||'); do
        exists "$DOWNLOADS/$candidate/beckon-$candidate-linux-x86_64.tar.gz" || continue
        exists "$DOWNLOADS/$candidate/SHA256SUMS.minisig" || continue
        case "$candidate" in
            *-*) [ -n "$preview" ] || preview="$candidate" ;;
            *) stable="$candidate"; break ;;
        esac
    done
    tag="${stable:-$preview}"
    [ -n "$tag" ] || die "no signed Beckon release with a Linux download was found: see https://github.com/$REPO/releases"
fi
version="${tag#v}"

# --- Downloading, and checking what arrived ------------------------------------------------
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
chmod 755 "$tmp"   # so that apt, which downloads as its own user, can read what is in it

case "$method" in
    deb) asset="beckon-$tag-linux-x86_64.deb" ;;
    rpm) asset="beckon-$tag-linux-x86_64.rpm" ;;
    arch) asset="beckon-$tag-linux-x86_64.pkg.tar.zst" ;;
    *) asset="beckon-$tag-linux-x86_64.tar.gz" ;;
esac
# Beckon releases before the packages existed have only the plain download.
if [ "$mode" = install ] && [ "$method" != tarball ] && ! exists "$DOWNLOADS/$tag/$asset"; then
    warn "$tag has no $method package, so it is installed in your home folder instead"
    method=tarball
    asset="beckon-$tag-linux-x86_64.tar.gz"
fi

if [ "$mode" = install ]; then
    say "Beckon $version for Linux"
    case "$method" in
        tarball) note "It will be unpacked into ~/.local (your home folder): no password needed." ;;
        *)
            note "It will be installed with $manager as a system package$asks,"
            note "and it sets up the permission Beckon needs to type on this computer." ;;
    esac
fi

if [ "$method" = tarball ] && ! have bash; then
    die "unpacking into your home folder needs bash, which is not installed"
fi

say "Checking who published $tag"
fetch "$DOWNLOADS/$tag/SHA256SUMS" "$tmp/SHA256SUMS" || die "could not download the checksums for $tag"
fetch "$DOWNLOADS/$tag/SHA256SUMS.minisig" "$tmp/SHA256SUMS.minisig" ||
    die "$tag has no signature (SHA256SUMS.minisig), so nothing in it can be trusted: not installing it. Releases from before Beckon was signed cannot be installed with this script; if you trust one, download it by hand from https://github.com/$REPO/releases"
checked=0
signed_by_release_key "$tmp/SHA256SUMS" "$tmp/SHA256SUMS.minisig" || checked=$?
case "$checked" in
    0) note "the release's checksums are signed with Beckon's release key" ;;
    2) die "cannot check the release's signature here: install minisign (for example: sudo apt install minisign) or OpenSSL 3 or newer, and run this again" ;;
    *) die "the signature on the release's checksums is not Beckon's: not installing it" ;;
esac

say "Downloading $asset"
fetch "$DOWNLOADS/$tag/$asset" "$tmp/$asset" || die "could not download $DOWNLOADS/$tag/$asset"
wanted="$(awk -v f="$asset" '$2 == f || $2 == "*" f { print $1 }' "$tmp/SHA256SUMS")"
[ -n "$wanted" ] || die "$asset is not in the release's SHA256SUMS"
if have sha256sum; then actual="$(sha256sum "$tmp/$asset" | awk '{ print $1 }')"
elif have shasum; then actual="$(shasum -a 256 "$tmp/$asset" | awk '{ print $1 }')"
else die "cannot check the download: neither sha256sum nor shasum is here"; fi
[ "$wanted" = "$actual" ] || die "the download does not match its checksum (expected $wanted, got $actual): not installing it"
note "the checksum matches the signed SHA256SUMS"

# The rule that lets the person at the computer use /dev/uinput, and the module it belongs to, now and at every boot.
allow_typing() {
    $as_root install -m644 "$1" /etc/udev/rules.d/60-beckon-uinput.rules || return 1
    $as_root sh -c 'modprobe uinput 2> /dev/null; echo uinput > /etc/modules-load.d/beckon.conf; udevadm control --reload-rules; udevadm trigger --subsystem-match=misc --sysname-match=uinput'
}

# --- Installing ----------------------------------------------------------------------------
if [ "$mode" = uninstall ]; then
    say "Removing Beckon from your home folder"
    tar -xzf "$tmp/$asset" -C "$tmp"
    bash "$tmp"/beckon-*/install.sh --uninstall
    exit 0
fi

case "$method" in
    deb)
        say "Installing with apt"
        $as_root apt-get install -y "$tmp/$asset" ;;
    rpm)
        say "Installing with $manager"
        case "$manager" in
            dnf) $as_root dnf install -y "$tmp/$asset" ;;
            zypper) $as_root zypper --non-interactive install --allow-unsigned-rpm "$tmp/$asset" ;;
            *) $as_root yum install -y "$tmp/$asset" ;;
        esac ;;
    arch)
        say "Installing with pacman"
        $as_root pacman -U --noconfirm "$tmp/$asset" ;;
    tarball)
        say "Unpacking into ~/.local"
        tar -xzf "$tmp/$asset" -C "$tmp"
        bash "$tmp"/beckon-*/install.sh
        # What a package does by itself: let this person use /dev/uinput, the virtual keyboard and mouse.
        if [ ! -w /dev/uinput ] && [ "$can_root" = 1 ]; then
            say "Beckon needs permission to type on this computer (/dev/uinput)"
            rules="$(ls "$tmp"/beckon-*/60-beckon-uinput.rules)"
            note "This installs a small udev rule (the file $rules is in the download)${asks:+ and needs your password}."
            answer=y
            # Asked on the terminal even when this script arrives through a pipe, if there is a terminal.
            if (: < /dev/tty) 2> /dev/null; then
                printf '    Allow it? [Y/n] ' > /dev/tty
                read -r answer < /dev/tty || answer=y
            fi
            case "$answer" in
                n|N|no|No) note "Skipped. Beckon will say what to do when it starts without that permission." ;;
                *) allow_typing "$rules" || warn "could not set up the permission; Beckon will say what to do when it starts" ;;
            esac
        elif [ ! -w /dev/uinput ]; then
            warn "Beckon cannot open /dev/uinput yet. Ask whoever runs this computer to allow it (see https://github.com/$REPO#linux)."
        fi ;;
esac

echo
say "Beckon $version is installed"
note "Open Beckon from your applications menu (or run: beckon). Its first start shows a QR code:"
note "scan it with the Beckon app on your phone (Devices, Scan QR code)."
case "$method" in
    tarball) note "If the command is not found, add ~/.local/bin to your PATH." ;;
esac
note "To remove it later: curl -fsSL https://beckon.omsingh.me/install.sh | sh -s -- --uninstall"
