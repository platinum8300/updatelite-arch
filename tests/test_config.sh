#!/usr/bin/env bash
# Test configuration loading

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"

# Source config module
source "$PROJECT_DIR/lib/config.sh"

# Test 1: Default values are set
test_defaults() {
    [[ "$ENABLE_PACMAN" == "true" ]] || exit 1
    [[ "$ENABLE_AUR" == "true" ]] || exit 1
    [[ "$ENABLE_DOCKER" == "false" ]] || exit 1
}

# Test 2: detect_distro returns a usable lowercase id on any distro
test_detect_distro() {
    local distro
    distro=$(detect_distro)
    [[ -n "$distro" && "$distro" =~ ^[a-z0-9._-]+$ ]] || exit 1
}

# Test 2b: distro_display_name returns a non-empty human name
test_distro_display_name() {
    local name
    name=$(distro_display_name)
    [[ -n "$name" ]] || exit 1
}

# Test 3: detect_aur_helper works
test_detect_aur_helper() {
    local helper
    helper=$(detect_aur_helper)
    [[ "$helper" == "paru" || "$helper" == "none" ]] || exit 1
}

# Test 3b: a leftover AUR_HELPER line is ignored, not set
#
# paru is the only helper now; configs written for earlier versions still carry
# the key, and it must not leak into the environment the run sees.
test_aur_helper_key_ignored() {
    local tmp
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' RETURN

    CONFIG_FILE="$tmp/config"
    printf 'AUR_HELPER=paru\nENABLE_AUR=false\n' > "$CONFIG_FILE"
    unset AUR_HELPER
    load_config
    [[ -z "${AUR_HELPER:-}" ]] || exit 1
    [[ "$ENABLE_AUR" == "false" ]] || exit 1
    ENABLE_AUR=true
}

# Test 3c: the review and mirror options have their defaults and are loaded
test_new_keys() {
    local tmp
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' RETURN

    [[ "$ENABLE_AUR_SCAN" == "true" && -z "$AUR_SCAN_TRUST" ]] || exit 1
    [[ "$RATE_MIRRORS" == "true" && "$RATE_MIRRORS_MAX_AGE_DAYS" == "10" ]] || exit 1

    CONFIG_FILE="$tmp/config"
    printf '%s\n' 'ENABLE_AUR_SCAN=false' 'AUR_SCAN_TRUST=foo-bin bar' \
        'RATE_MIRRORS=false' 'RATE_MIRRORS_MAX_AGE_DAYS=30' > "$CONFIG_FILE"
    load_config
    [[ "$ENABLE_AUR_SCAN" == "false" && "$AUR_SCAN_TRUST" == "foo-bin bar" ]] || exit 1
    [[ "$RATE_MIRRORS" == "false" && "$RATE_MIRRORS_MAX_AGE_DAYS" == "30" ]] || exit 1
}

# Test 4: LOG_DIR is expanded the way the default config writes it
#
# The parser does not go through a shell, so LOG_DIR=$HOME/logs/updatelite
# created a directory literally named "$HOME" under the working directory.
test_log_dir_expansion() {
    local tmp form
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' RETURN

    # "&" stands for the matched text in bash 5.2 replacements
    local HOME="$tmp/home & co"
    CONFIG_FILE="$tmp/config"

    # The forms are literal text the parser must expand, not shell to expand
    # shellcheck disable=SC2016,SC2088
    for form in '$HOME/logs/ul' '${HOME}/logs/ul' '~/logs/ul' '"$HOME/logs/ul"'; do
        printf 'LOG_DIR=%s\n' "$form" > "$CONFIG_FILE"
        load_config
        [[ "$LOG_DIR" == "$HOME/logs/ul" ]] || exit 1
    done

    # Only a leading home reference is one; anything else stays as written
    # shellcheck disable=SC2016
    for form in '/var/log/ul' '$HOMEless/x' '~user/x' '/a/$HOME/b'; do
        printf 'LOG_DIR=%s\n' "$form" > "$CONFIG_FILE"
        load_config
        [[ "$LOG_DIR" == "$form" ]] || exit 1
    done
}

# Test 5: a key given in the environment wins over the config file
#
# "ENABLE_DOCKER=true updatelite" is the documented way to override the config
# for one run; the config file written by --create-config lists every key, so
# without this the override never took effect.
test_environment_overrides_file() {
    local tmp
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' RETURN

    CONFIG_FILE="$tmp/config"
    printf '%s\n' 'ENABLE_DOCKER=false' 'ENABLE_FLATPAK=false' > "$CONFIG_FILE"

    export ENABLE_DOCKER=true
    ENABLE_FLATPAK=true
    load_config
    [[ "$ENABLE_DOCKER" == "true" ]] || exit 1
    # Set in the shell but not exported: the file wins
    [[ "$ENABLE_FLATPAK" == "false" ]] || exit 1

    export -n ENABLE_DOCKER
    load_config
    [[ "$ENABLE_DOCKER" == "false" ]] || exit 1
    ENABLE_DOCKER=false
    ENABLE_FLATPAK=true
}

# Run tests
test_defaults
test_detect_distro
test_distro_display_name
test_detect_aur_helper
test_aur_helper_key_ignored
test_new_keys
test_log_dir_expansion
test_environment_overrides_file

exit 0
