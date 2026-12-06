#!/usr/bin/env bash
# Test the installer's decisions (nothing is installed: every command it would
# run is a stub)

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"

source "$PROJECT_DIR/install.sh"

# Test 1: the login shell decides, $SHELL is only the fallback
#
# $SHELL named zsh for a fish user (set by the terminal), and the installer set
# up the wrong shell's integration.
test_detect_shell() {
    getent() { echo "ul:x:1000:1000::/home/ul:/usr/bin/fish"; }
    [[ "$(SHELL=/usr/bin/zsh detect_shell)" == "fish" ]] || exit 1

    getent() { return 2; }
    [[ "$(SHELL=/usr/bin/zsh detect_shell)" == "zsh" ]] || exit 1
    [[ "$(SHELL="" detect_shell)" == "sh" ]] || exit 1

    unset -f getent
}

# Stubs for ensure_paru, recording into $1
stub_installer_commands() {
    local state="$1"
    have_command() { [[ "$1" != "paru" || -e "$state/has_paru" ]]; }
    # Stubs the repository query; the sudo stub below records the installs
    # shellcheck disable=SC2032
    pacman() { [[ "$*" == "-Si paru" && -e "$state/paru_in_repo" ]]; }
    sudo() { echo "$*" >> "$state/sudo"; }
    git() {
        echo "$*" >> "$state/git"
        [[ "$1" == "clone" && ! -e "$state/clone_fails" ]] && mkdir -p "${@: -1}"
        [[ ! -e "$state/clone_fails" ]]
    }
    makepkg() { echo "$PWD $*" >> "$state/makepkg"; }
}

# Test 2: paru comes from the repositories when they carry it
test_ensure_paru_repo() {
    local state
    state=$(mktemp -d)
    trap 'rm -rf "$state"' RETURN
    stub_installer_commands "$state"

    # Already installed: nothing to do
    touch "$state/has_paru"
    ensure_paru >/dev/null
    [[ ! -e "$state/sudo" ]] || exit 1

    rm "$state/has_paru"
    touch "$state/paru_in_repo"
    ensure_paru >/dev/null
    [[ "$(cat "$state/sudo")" == "pacman -S --needed --noconfirm paru" ]] || exit 1
    [[ ! -e "$state/git" && ! -e "$state/makepkg" ]] || exit 1

    unset -f have_command pacman sudo git makepkg
}

# Test 3: on plain Arch paru-bin is built from the AUR, in a directory that is
# removed afterwards
test_ensure_paru_aur() {
    local state build_dir
    state=$(mktemp -d)
    trap 'rm -rf "$state"' RETURN
    stub_installer_commands "$state"

    ensure_paru >/dev/null
    [[ "$(cat "$state/sudo")" == "pacman -S --needed --noconfirm base-devel git" ]] || exit 1
    grep -q "^clone --depth 1 https://aur.archlinux.org/paru-bin.git .*/paru-bin$" "$state/git" || exit 1
    [[ "$(cat "$state/makepkg")" == *"/paru-bin -si --noconfirm" ]] || exit 1
    build_dir=$(awk '{print $1}' "$state/makepkg")
    [[ ! -e "$build_dir" ]] || exit 1

    # A failure warns and lets the installation go on
    rm -f "$state/makepkg"
    touch "$state/clone_fails"
    ensure_paru > "$state/out" || exit 1
    grep -q "Could not install paru" "$state/out" || exit 1
    [[ ! -e "$state/makepkg" ]] || exit 1

    unset -f have_command pacman sudo git makepkg
}

test_detect_shell
test_ensure_paru_repo
test_ensure_paru_aur

exit 0
