#!/usr/bin/env bash
# Test cleanup module

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"

# Source required modules
source "$PROJECT_DIR/lib/colors.sh"
source "$PROJECT_DIR/lib/config.sh"
source "$PROJECT_DIR/lib/utils.sh"
source "$PROJECT_DIR/lib/cleanup.sh"

# Test 1: Functions exist
test_functions_exist() {
    type system_cleanup &>/dev/null || exit 1
    type cleanup_orphans &>/dev/null || exit 1
    type cleanup_cache &>/dev/null || exit 1
    type cleanup_journal &>/dev/null || exit 1
}

# Test 2: Modules can be disabled
test_modules_disable() {
    CLEANUP_ORPHANS=false
    CLEANUP_CACHE=false
    CLEANUP_JOURNAL=false

    # These should return without error when disabled
    cleanup_orphans || exit 1
    cleanup_cache || exit 1
    cleanup_journal || exit 1
}

# Test 3: the package cache is cleaned whatever the locale
#
# pacman only accepts translated answers, so piping "yes" into -Sc reads as
# "no" under a Spanish locale ([S/n]) and nothing was ever removed there.
test_cache_clean_locale_independent() {
    local stub_dir
    stub_dir=$(mktemp -d)
    trap 'rm -rf "$stub_dir"' RETURN

    sudo() {
        case "$1" in
            du) echo "0 /var/cache/pacman/pkg/" ;;
            pacman) echo "$*" >> "$stub_dir/calls" ;;
        esac
    }
    detect_aur_helper() { echo paru; }
    paru() { echo "paru $*" >> "$stub_dir/calls"; }

    CLEANUP_CACHE=true
    cleanup_cache >/dev/null 2>&1 || exit 1

    grep -qx "pacman -Sc --noconfirm" "$stub_dir/calls" || exit 1
    grep -qx "paru -Sc --noconfirm" "$stub_dir/calls" || exit 1

    unset -f sudo paru
    source "$PROJECT_DIR/lib/config.sh"
}

# Test 4: build caches are pruned by last modification, not by access time
#
# On a noatime mount the access time is the creation time, so a clone in use
# read as old. A clone counts as used when it, or anything directly in it, was
# modified within USER_CACHE_MAX_DAYS.
test_prune_stale_build_dirs() {
    local root
    root=$(mktemp -d)
    trap 'rm -rf "$root"' RETURN

    mkdir -p "$root/old/.git" "$root/fresh/.git" "$root/fetched/.git"
    touch -d '40 days ago' "$root/old/.git" "$root/old/PKGBUILD" "$root/old" \
        "$root/fresh/PKGBUILD" "$root/fetched/.git" "$root/fetched"
    # fetched: an old directory whose clone was fetched recently
    touch "$root/fetched/.git/FETCH_HEAD" "$root/fetched/.git"

    USER_CACHE_MAX_DAYS=30
    prune_stale_build_dirs "$root"

    [[ ! -e "$root/old" ]] || exit 1
    [[ -d "$root/fresh" && -d "$root/fetched" ]] || exit 1
}

# Run tests
test_functions_exist
test_modules_disable
test_cache_clean_locale_independent
test_prune_stale_build_dirs

exit 0
