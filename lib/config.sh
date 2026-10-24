#!/usr/bin/env bash
# config.sh - Configuration loading and defaults
#
# Copyright (C) 2026 platinum8300
#
# This program is free software: you can redistribute it and/or modify
# it under the terms of the GNU Affero General Public License as published by
# the Free Software Foundation, either version 3 of the License, or
# (at your option) any later version.
#
# This program is distributed in the hope that it will be useful,
# but WITHOUT ANY WARRANTY; without even the implied warranty of
# MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
# GNU Affero General Public License for more details.
#
# You should have received a copy of the GNU Affero General Public License
# along with this program. If not, see <https://www.gnu.org/licenses/>.

# Default configuration values
declare -g ENABLE_PACMAN="${ENABLE_PACMAN:-true}"
declare -g ENABLE_AUR="${ENABLE_AUR:-true}"
declare -g ENABLE_FLATPAK="${ENABLE_FLATPAK:-true}"
declare -g ENABLE_DOCKER="${ENABLE_DOCKER:-false}"
declare -g ENABLE_FIRMWARE="${ENABLE_FIRMWARE:-true}"

declare -g AUR_HELPER="${AUR_HELPER:-auto}"
declare -g AUR_SKIP_PACKAGES="${AUR_SKIP_PACKAGES:-}"

declare -g CLEANUP_ORPHANS="${CLEANUP_ORPHANS:-true}"
declare -g CLEANUP_CACHE="${CLEANUP_CACHE:-true}"
declare -g CLEANUP_JOURNAL="${CLEANUP_JOURNAL:-true}"
declare -g JOURNAL_VACUUM_DAYS="${JOURNAL_VACUUM_DAYS:-7}"
declare -g CLEANUP_USER_CACHES="${CLEANUP_USER_CACHES:-true}"
declare -g CLEANUP_USER_CACHE_PIP="${CLEANUP_USER_CACHE_PIP:-true}"
declare -g CLEANUP_USER_CACHE_UV="${CLEANUP_USER_CACHE_UV:-true}"
declare -g CLEANUP_USER_CACHE_AUR_BUILDS="${CLEANUP_USER_CACHE_AUR_BUILDS:-true}"
declare -g CLEANUP_USER_CACHE_THUMBNAILS="${CLEANUP_USER_CACHE_THUMBNAILS:-true}"
declare -g USER_CACHE_MAX_DAYS="${USER_CACHE_MAX_DAYS:-30}"
declare -g USER_CACHE_MIN_SIZE_MB="${USER_CACHE_MIN_SIZE_MB:-500}"

declare -g ENABLE_LOGGING="${ENABLE_LOGGING:-false}"
declare -g LOG_DIR="${LOG_DIR:-$HOME/logs/updatelite}"

declare -g ENABLE_PHRASES="${ENABLE_PHRASES:-true}"
declare -g ENABLE_COLORS="${ENABLE_COLORS:-true}"

declare -g CRITICAL_PACKAGES="${CRITICAL_PACKAGES:-linux linux-cachyos linux-cachyos-bore linux-cachyos-lts linux-zen linux-lts systemd glibc gcc-libs linux-firmware mesa fwupd intel-ucode amd-ucode nvidia nvidia-utils nvidia-open dkms}"

# Let pacman conflicts that are only a package rename resolve themselves
declare -g PACMAN_AUTO_RESOLVE_CONFLICTS="${PACMAN_AUTO_RESOLVE_CONFLICTS:-true}"

# "package:dependency" pairs to hold back when the package pins a dependency
# version that no longer matches the installed one (empty by default)
declare -g DEP_MISMATCH_HOLDS="${DEP_MISMATCH_HOLDS:-}"

# Config file location
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/updatelite"
CONFIG_FILE="$CONFIG_DIR/config"

# Load configuration from file (safe parsing, no eval/source)
load_config() {
    if [[ ! -f "$CONFIG_FILE" ]]; then
        return 0
    fi

    while IFS='=' read -r key value; do
        # Skip comments and empty lines
        [[ "$key" =~ ^[[:space:]]*# ]] && continue
        [[ -z "$key" ]] && continue

        # Remove leading/trailing whitespace
        key=$(echo "$key" | xargs)
        value=$(echo "$value" | xargs)

        # Remove quotes from value
        value="${value#\"}"
        value="${value%\"}"
        value="${value#\'}"
        value="${value%\'}"

        # Paths are written the way a shell would take them, and the default
        # config itself says LOG_DIR=$HOME/... With no shell here to expand
        # them, a literal "$HOME" becomes a directory of that name under
        # whatever the working directory happens to be.
        if [[ "$key" == "LOG_DIR" ]]; then
            case "$value" in
                '~'|'~/'*)             value="$HOME${value#\~}" ;;
                '$HOME'|'$HOME/'*)     value="$HOME${value#\$HOME}" ;;
                '${HOME}'|'${HOME}/'*) value="$HOME${value#\$\{HOME\}}" ;;
            esac
        fi

        # Only set known configuration keys
        case "$key" in
            ENABLE_PACMAN|ENABLE_AUR|ENABLE_FLATPAK|ENABLE_DOCKER|ENABLE_FIRMWARE|\
            AUR_HELPER|AUR_SKIP_PACKAGES|\
            CLEANUP_ORPHANS|CLEANUP_CACHE|CLEANUP_JOURNAL|JOURNAL_VACUUM_DAYS|\
            CLEANUP_USER_CACHES|CLEANUP_USER_CACHE_PIP|CLEANUP_USER_CACHE_UV|\
            CLEANUP_USER_CACHE_AUR_BUILDS|CLEANUP_USER_CACHE_THUMBNAILS|\
            USER_CACHE_MAX_DAYS|USER_CACHE_MIN_SIZE_MB|\
            ENABLE_LOGGING|LOG_DIR|\
            ENABLE_PHRASES|ENABLE_COLORS|\
            CRITICAL_PACKAGES|DEP_MISMATCH_HOLDS|\
            PACMAN_AUTO_RESOLVE_CONFLICTS)
                declare -g "$key=$value"
                ;;
        esac
    done < "$CONFIG_FILE"
}

# Create default config if it doesn't exist
create_default_config() {
    if [[ -f "$CONFIG_FILE" ]]; then
        return 0
    fi

    mkdir -p "$CONFIG_DIR"

    cat > "$CONFIG_FILE" << 'CONFIGEOF'
# updateLITE Arch Edition - configuration
# Location: ~/.config/updatelite/config

# Modules (true/false)
ENABLE_PACMAN=true
ENABLE_AUR=true
ENABLE_FLATPAK=true
ENABLE_DOCKER=false
ENABLE_FIRMWARE=true

# AUR helper (paru/yay/shelly/auto; auto prefers shelly, then paru, then yay)
AUR_HELPER=auto

# Packages to skip during AUR update (space-separated)
AUR_SKIP_PACKAGES=

# Cleanup options
CLEANUP_ORPHANS=true
CLEANUP_CACHE=true
CLEANUP_JOURNAL=true
JOURNAL_VACUUM_DAYS=7

# User tool cache cleanup
# Cleans pip, uv, AUR build dirs and thumbnails based on size/age thresholds
CLEANUP_USER_CACHES=true
CLEANUP_USER_CACHE_PIP=true
CLEANUP_USER_CACHE_UV=true
CLEANUP_USER_CACHE_AUR_BUILDS=true
CLEANUP_USER_CACHE_THUMBNAILS=true
# Only clean pip/uv caches if they exceed this size (MB)
USER_CACHE_MIN_SIZE_MB=500
# Remove AUR build dirs and thumbnails older than this many days
USER_CACHE_MAX_DAYS=30

# Logging
ENABLE_LOGGING=false
LOG_DIR=$HOME/logs/updatelite

# Interface
ENABLE_PHRASES=true
ENABLE_COLORS=true

# Critical packages that require reboot (space-separated)
CRITICAL_PACKAGES=linux linux-cachyos linux-cachyos-bore linux-cachyos-lts linux-zen linux-lts systemd glibc gcc-libs linux-firmware mesa fwupd intel-ucode amd-ucode nvidia nvidia-utils nvidia-open dkms

# Hold back packages whose pinned dependency version does not match the
# installed one ("package:dependency" pairs, space-separated). Useful for
# kernel+driver bundles that pin an exact driver version.
# Example: DEP_MISMATCH_HOLDS=my-kernel-nvidia-open:nvidia-utils
DEP_MISMATCH_HOLDS=

# Resolve pacman conflicts automatically when they are only a package rename
# (the incoming package declares Replaces and Provides for the installed one)
PACMAN_AUTO_RESOLVE_CONFLICTS=true
CONFIGEOF

    echo "Created default config at $CONFIG_FILE"
}

# Detect distribution id (lowercase: cachyos, arch, garuda, endeavouros, ...)
# Reads ID from os-release so any Arch derivative identifies itself; the
# release-file checks remain as a fallback for minimal environments.
detect_distro() {
    local id=""
    if [[ -r /etc/os-release ]]; then
        id=$(. /etc/os-release 2>/dev/null && echo "${ID:-}")
    fi
    if [[ -z "$id" ]]; then
        if [[ -f /etc/cachyos-release ]]; then
            id="cachyos"
        elif [[ -f /etc/arch-release ]]; then
            id="arch"
        fi
    fi
    echo "${id:-unknown}"
}

# Human-readable distro name, shared by the header and --version output.
# Prefers NAME from os-release so every distro shows its own branding
# (CachyOS, Garuda, EndeavourOS, ...); a trailing "Linux" is dropped for a
# cleaner header ("Arch Linux" -> "Arch").
distro_display_name() {
    local name=""
    if [[ -r /etc/os-release ]]; then
        name=$(. /etc/os-release 2>/dev/null && echo "${NAME:-}")
    fi
    name="${name% Linux}"
    if [[ -n "$name" ]]; then
        echo "$name"
    else
        local distro
        distro=$(detect_distro)
        echo "${distro^}"
    fi
}

# Detect kernel variant
detect_kernel() {
    local kernel
    kernel=$(uname -r)
    if [[ "$kernel" == *cachyos* ]]; then
        echo "${kernel##*-}"
    else
        echo "generic"
    fi
}

# Detect AUR helper
#
# Auto-detection prefers Shelly, then paru, then yay. Shelly is the native
# package manager on CachyOS (the primary target) since 2026 and is shipped by
# default there, so it leads; paru and yay remain as fallbacks for systems that
# don't have Shelly. Set AUR_HELPER explicitly to override this order.
detect_aur_helper() {
    if [[ "$AUR_HELPER" != "auto" ]]; then
        if command -v "$AUR_HELPER" &>/dev/null; then
            echo "$AUR_HELPER"
            return
        fi
    fi

    if command -v shelly &>/dev/null; then
        echo "shelly"
    elif command -v paru &>/dev/null; then
        echo "paru"
    elif command -v yay &>/dev/null; then
        echo "yay"
    else
        echo "none"
    fi
}

# Classify an AUR helper by its command-line dialect.
# Returns "shelly" for Shelly (verb-based CLI talking to libalpm directly),
# or "pacman" for paru/yay (pacman-flag compatible wrappers).
#
# Matches on the basename: AUR_HELPER may name a path rather than a bare
# command, and classifying "/usr/bin/shelly" as a pacman-style helper would send
# every call through flags Shelly does not accept.
aur_helper_kind() {
    case "${1##*/}" in
        shelly) echo "shelly" ;;
        *)      echo "pacman" ;;
    esac
}
