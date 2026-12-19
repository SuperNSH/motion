#!/bin/sh
set -eu

fail() {
    printf 'supermotion install: %s\n' "$1" >&2
    exit 1
}

say() {
    printf '%s\n' "$1"
}

no_release() {
    fail "no release has been published yet, so there is no prebuilt supermotion to install. Build it with Rust instead: cargo install --locked --git https://github.com/SuperNSH/supermotion supermotion"
}

detect_target() {
    os=$(uname -s)
    machine=$(uname -m)
    case "$os-$machine" in
        Darwin-arm64 | Darwin-aarch64) target=aarch64-apple-darwin ;;
        Linux-x86_64 | Linux-amd64) target=x86_64-unknown-linux-gnu ;;
        *)
            fail "no prebuilt supermotion for $os $machine (published: macOS on Apple silicon, Linux on x86_64). Build it with Rust instead: cargo install --locked --git https://github.com/SuperNSH/supermotion supermotion"
            ;;
    esac
}

check_version() {
    case "$1" in
        [0-9]*) ;;
        *) return 1 ;;
    esac
    case "$1" in
        *[!0-9A-Za-z.-]*) return 1 ;;
    esac
    return 0
}

release_version() {
    if [ -n "${SUPERMOTION_VERSION:-}" ]; then
        version=${SUPERMOTION_VERSION#v}
        check_version "$version" ||
            fail "'$SUPERMOTION_VERSION' is not a release version. Use one that starts with a digit and has only letters, digits, '.' and '-', such as 0.1.0"
    else
        probe=$(curl -sS -o /dev/null -w '%{http_code} %{redirect_url}' "$base/releases/latest") ||
            fail "could not reach $base/releases/latest. Check your connection, or set SUPERMOTION_VERSION to a release such as 0.1.0"
        code=${probe%% *}
        tag=${probe#* }
        tag=${tag##*/}
        version=${tag#v}
        if [ "$code" != 302 ] || ! check_version "$version"; then
            no_release
        fi
    fi
}

download() {
    curl -fsSL -o "$2" "$1" ||
        fail "could not download $1. Check that release $version exists (SUPERMOTION_VERSION) and that you are online"
}

verify() {
    expected=$(awk 'NR == 1 { print $1 }' "$2")
    if [ "${#expected}" -ne 64 ]; then
        fail "$archive.sha256 does not hold a 64-character SHA-256, so nothing was installed. Run the installer again; if it repeats, report it at https://github.com/SuperNSH/supermotion/issues"
    fi
    case "$expected" in
        *[!0-9a-f]*)
            fail "$archive.sha256 does not hold a lowercase hexadecimal SHA-256, so nothing was installed. Run the installer again; if it repeats, report it at https://github.com/SuperNSH/supermotion/issues"
            ;;
    esac
    if command -v sha256sum >/dev/null 2>&1; then
        digest=$(sha256sum "$1")
    elif command -v shasum >/dev/null 2>&1; then
        digest=$(shasum -a 256 "$1")
    else
        fail "sha256sum or shasum is needed to check the download"
    fi
    actual=${digest%% *}
    if [ "$actual" != "$expected" ]; then
        fail "the checksum of $archive does not match $archive.sha256, so nothing was installed. Run the installer again; if it repeats, report it at https://github.com/SuperNSH/supermotion/issues"
    fi
}

path_hint() {
    case ":$PATH:" in
        *":$install_dir:"*) ;;
        *)
            say "$install_dir is not on your PATH. Add this line to your shell profile (~/.zshrc, ~/.bashrc or ~/.profile), then open a new terminal:"
            say "  export PATH=\"$install_dir:\$PATH\""
            ;;
    esac
}

library_hints() {
    if [ "$os" != Linux ] || ! command -v ldd >/dev/null 2>&1; then
        return 0
    fi
    missing=$(ldd "$1" 2>&1 | grep 'not found' || true)
    if [ -n "$missing" ]; then
        say "supermotion needs shared libraries that are not installed:"
        printf '%s\n' "$missing" | sed 's/^/  /'
        packages=""
        case "$missing" in *libfontconfig*) packages="libfontconfig1" ;; esac
        case "$missing" in *libfreetype*) packages="${packages} libfreetype6" ;; esac
        if [ -n "$packages" ] && command -v apt-get >/dev/null 2>&1; then
            say "  Debian or Ubuntu: sudo apt install${packages}"
        elif [ -n "$packages" ]; then
            say "  install the fontconfig and freetype libraries with your package manager"
        fi
    fi
}

tool_hints() {
    if [ -n "${FFMPEG:-}" ] || command -v ffmpeg >/dev/null 2>&1; then
        say "ffmpeg: found"
    else
        say "ffmpeg: not found. Install it for inspect, <Video> clips and --encoder ffmpeg. <Video> needs ffmpeg 5.1 or newer, and Ubuntu 22.04 ships 4.4, which is too old; check with ffmpeg -version:"
        case "$os" in
            Darwin) say "  brew install ffmpeg" ;;
            *)
                if command -v apt-get >/dev/null 2>&1; then
                    say "  sudo apt install ffmpeg"
                elif command -v dnf >/dev/null 2>&1; then
                    say "  sudo dnf install ffmpeg"
                elif command -v pacman >/dev/null 2>&1; then
                    say "  sudo pacman -S ffmpeg"
                else
                    say "  install ffmpeg with your distribution's package manager"
                fi
                ;;
        esac
    fi
    if [ -n "${NSH:-}" ] || command -v nsh >/dev/null 2>&1; then
        say "nsh: found"
    else
        say "nsh: not found. Install it for supermotion preview: curl -fsSL https://nsh.dev/install.sh | sh"
    fi
}

main() {
    base=${SUPERMOTION_BASE_URL:-https://github.com/SuperNSH/supermotion}
    base=${base%/}
    install_dir=${SUPERMOTION_INSTALL_DIR:-$HOME/.local/bin}
    detect_target
    release_version
    archive="supermotion-$version-$target.tar.gz"
    url="$base/releases/download/v$version/$archive"
    tmp=$(mktemp -d)
    staged="$install_dir/.supermotion.$$"
    trap 'rm -rf "$tmp"; rm -f "$staged"' EXIT
    trap 'exit 1' HUP INT TERM
    say "downloading supermotion $version for $target"
    download "$url" "$tmp/$archive"
    download "$url.sha256" "$tmp/$archive.sha256"
    verify "$tmp/$archive" "$tmp/$archive.sha256"
    tar -xzf "$tmp/$archive" -C "$tmp" supermotion
    mkdir -p "$install_dir"
    install -m 0755 "$tmp/supermotion" "$staged"
    mv -f "$staged" "$install_dir/supermotion"
    say "installed $install_dir/supermotion"
    path_hint
    library_hints "$install_dir/supermotion"
    tool_hints
}

main "$@"
