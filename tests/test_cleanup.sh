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

# Run tests
test_functions_exist
test_modules_disable
test_cache_clean_locale_independent

exit 0
