#!/usr/bin/env bash
# Test AUR module

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"

# Source required modules
source "$PROJECT_DIR/lib/colors.sh"
source "$PROJECT_DIR/lib/config.sh"
source "$PROJECT_DIR/lib/utils.sh"
source "$PROJECT_DIR/lib/aurbuild.sh"
source "$PROJECT_DIR/lib/aur.sh"

# Test 1: Function exists
test_function_exists() {
    type update_aur &>/dev/null || exit 1
    type update_aur_paru &>/dev/null || exit 1
    type aur_helper_rebuild &>/dev/null || exit 1
    type list_aur_packages &>/dev/null || exit 1
}

# Test 2: Module can be disabled
test_module_disable() {
    ENABLE_AUR=false
    update_aur || exit 1
}

# Test 3: Helper detection
test_helper_detection() {
    local helper
    helper=$(detect_aur_helper)
    # paru is the only helper
    [[ "$helper" =~ ^(paru|none)$ ]] || exit 1
}

# Test 9: a package that already failed at this version is not attempted again
#
# The point of the record is to stop paying for a build that cannot succeed on
# every single run; it must also expire on its own when a new version appears.
test_aur_failure_memory() {
    local stub_dir reason
    stub_dir=$(mktemp -d)
    trap 'rm -rf "$stub_dir"' RETURN

    export XDG_CACHE_HOME="$stub_dir/cache"

    aur_failure_reason ul-test-pkg 2.0-1 >/dev/null && exit 1

    aur_record_failure ul-test-pkg 2.0-1 "compiler error"
    reason=$(aur_failure_reason ul-test-pkg 2.0-1) || exit 1
    [[ "$reason" == *"compiler error"* ]] || exit 1

    # A newer version is a different situation and must be tried again
    aur_failure_reason ul-test-pkg 2.1-1 >/dev/null && exit 1

    aur_clear_failure ul-test-pkg
    aur_failure_reason ul-test-pkg 2.0-1 >/dev/null && exit 1

    return 0
}

# Test 11: the package base is read from the local database
#
# AUR repositories are named after the base. "surge" is built from
# surge-cli.git, and cloning surge.git by name built an unrelated synthesizer.
test_aur_pkgbase() {
    local stub_dir
    stub_dir=$(mktemp -d)
    trap 'rm -rf "$stub_dir"' RETURN

    mkdir -p "$stub_dir/db/local/ul-split-1.0-1" "$stub_dir/db/local/ul-plain-2.0-1"
    printf '%%NAME%%\nul-split\n\n%%BASE%%\nul-split-base\n\n' > "$stub_dir/db/local/ul-split-1.0-1/desc"
    printf '%%NAME%%\nul-plain\n\n' > "$stub_dir/db/local/ul-plain-2.0-1/desc"

    pacman() {
        case "$2" in
            ul-split) echo "ul-split 1.0-1" ;;
            ul-plain) echo "ul-plain 2.0-1" ;;
            *) return 1 ;;
        esac
    }
    pacman-conf() { echo "$stub_dir/db/"; }

    [[ "$(aur_pkgbase ul-split)" == "ul-split-base" ]] || exit 1
    # No recorded base, or not installed at all: the name is the only guess
    [[ "$(aur_pkgbase ul-plain)" == "ul-plain" ]] || exit 1
    [[ "$(aur_pkgbase ul-missing)" == "ul-missing" ]] || exit 1

    unset -f pacman pacman-conf
}

# Test 12: makepkg clones the base and refuses a repository that does not
# build the package asked for, before anything is built or installed
test_aur_makepkg_repo_check() {
    # Other tests replace aur_makepkg_build with a stub; restore the real one
    source "$PROJECT_DIR/lib/aurbuild.sh"

    local stub_dir
    stub_dir=$(mktemp -d)
    trap 'rm -rf "$stub_dir"' RETURN

    export XDG_CACHE_HOME="$stub_dir/cache"

    mkdir -p "$stub_dir/db/local/ul-wanted-1-1"
    printf '%%BASE%%\nul-base\n' > "$stub_dir/db/local/ul-wanted-1-1/desc"
    pacman() { [[ "$1 $2" == "-Q ul-wanted" ]] && echo "ul-wanted 1-1"; }
    pacman-conf() { echo "$stub_dir/db/"; }
    git() {
        if [[ "$1" == "clone" ]]; then
            echo "$4" > "$stub_dir/cloned"
            mkdir -p "$5/.git"
        fi
    }
    makepkg() {
        if [[ "$1" == "--printsrcinfo" ]]; then
            printf 'pkgbase = ul-base\n\tpkgdesc = stub\n\npkgname = %s\n' "$(cat "$stub_dir/builds")"
            return 0
        fi
        touch "$stub_dir/built"
    }
    aur_install_built() { touch "$stub_dir/installed"; }

    echo "ul-unrelated" > "$stub_dir/builds"
    aur_makepkg_build ul-wanted "$stub_dir/log" >/dev/null 2>&1 && exit 1
    [[ "$(cat "$stub_dir/cloned")" == "https://aur.archlinux.org/ul-base.git" ]] || exit 1
    [[ ! -e "$stub_dir/built" && ! -e "$stub_dir/installed" ]] || exit 1

    echo "ul-wanted" > "$stub_dir/builds"
    rm -rf "$stub_dir/cache"
    aur_makepkg_build ul-wanted "$stub_dir/log" >/dev/null 2>&1 || exit 1
    [[ -e "$stub_dir/built" && -e "$stub_dir/installed" ]] || exit 1

    unset -f pacman pacman-conf git makepkg
    source "$PROJECT_DIR/lib/aurbuild.sh"
}

# Test 13: of a split package base, only what is already installed is installed
test_aur_install_built_split() {
    local stub_dir
    stub_dir=$(mktemp -d)
    trap 'rm -rf "$stub_dir"' RETURN

    local suffix="-1-1-x86_64.pkg.tar.zst"
    touch "$stub_dir/ul-a$suffix" "$stub_dir/ul-b$suffix" "$stub_dir/ul-base-debug$suffix"

    makepkg() {
        [[ "$1" == "--packagelist" ]] || return 1
        printf '%s\n' "$stub_dir/ul-a$suffix" "$stub_dir/ul-b$suffix" "$stub_dir/ul-base-debug$suffix"
    }
    pacman() {
        case "$1" in
            -Qqp) basename "$2" "$suffix" ;;
            -Qq) [[ " $(cat "$stub_dir/installed_names") " == *" $2 "* ]] ;;
        esac
    }
    sudo() { printf '%s\n' "$@" > "$stub_dir/pacman_args"; }

    echo "ul-a" > "$stub_dir/installed_names"
    aur_install_built "$stub_dir" >/dev/null 2>&1 || exit 1
    grep -qF "ul-a$suffix" "$stub_dir/pacman_args" || exit 1
    grep -qF "ul-b$suffix" "$stub_dir/pacman_args" && exit 1
    grep -qF "ul-base-debug$suffix" "$stub_dir/pacman_args" && exit 1

    # Nothing it built is installed here: fail without calling pacman at all
    rm -f "$stub_dir/pacman_args"
    echo "ul-other" > "$stub_dir/installed_names"
    aur_install_built "$stub_dir" >/dev/null 2>&1 && exit 1
    [[ ! -e "$stub_dir/pacman_args" ]] || exit 1

    unset -f makepkg pacman sudo
}

# Test 14: progress meters in a failed build's log keep the tail's indent
test_aur_error_tail_progress() {
    local stub_dir out
    stub_dir=$(mktemp -d)
    trap 'rm -rf "$stub_dir"' RETURN

    printf '  0  0  0\r 20 135M 20\r100 135M 100\n==> ERROR: failed\r\n' > "$stub_dir/log"
    out=$(aur_show_error_tail "$stub_dir/log")

    [[ "$out" != *$'\r'* ]] || exit 1
    [[ "$out" == *"| 100 135M 100"* ]] || exit 1
    [[ "$out" == *"| ==> ERROR: failed"* ]] || exit 1
}

# Run tests
test_function_exists
test_module_disable
test_helper_detection
test_aur_failure_memory
test_aur_pkgbase
test_aur_makepkg_repo_check
test_aur_install_built_split
test_aur_error_tail_progress

exit 0
