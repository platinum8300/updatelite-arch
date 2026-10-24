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
    [[ "$AUR_HELPER" == "auto" ]] || exit 1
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
    [[ "$helper" == "shelly" || "$helper" == "paru" || "$helper" == "yay" || "$helper" == "none" ]] || exit 1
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

    for form in '$HOME/logs/ul' '${HOME}/logs/ul' '~/logs/ul' '"$HOME/logs/ul"'; do
        printf 'LOG_DIR=%s\n' "$form" > "$CONFIG_FILE"
        load_config
        [[ "$LOG_DIR" == "$HOME/logs/ul" ]] || exit 1
    done

    # Only a leading home reference is one; anything else stays as written
    for form in '/var/log/ul' '$HOMEless/x' '~user/x' '/a/$HOME/b'; do
        printf 'LOG_DIR=%s\n' "$form" > "$CONFIG_FILE"
        load_config
        [[ "$LOG_DIR" == "$form" ]] || exit 1
    done
}

# Run tests
test_defaults
test_detect_distro
test_distro_display_name
test_detect_aur_helper
test_log_dir_expansion

exit 0
