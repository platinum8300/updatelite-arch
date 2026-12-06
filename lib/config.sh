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

declare -g AUR_SKIP_PACKAGES="${AUR_SKIP_PACKAGES:-}"

# Review each AUR update's PKGBUILD with cachyos-pi-scan before building it;
# packages in AUR_SCAN_TRUST are reviewed but never held back
declare -g ENABLE_AUR_SCAN="${ENABLE_AUR_SCAN:-true}"
declare -g AUR_SCAN_TRUST="${AUR_SCAN_TRUST:-}"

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

# Rank the mirrors with cachyos-rate-mirrors before syncing when the
# mirrorlist is older than RATE_MIRRORS_MAX_AGE_DAYS
declare -g RATE_MIRRORS="${RATE_MIRRORS:-true}"
declare -g RATE_MIRRORS_MAX_AGE_DAYS="${RATE_MIRRORS_MAX_AGE_DAYS:-10}"

# Let pacman conflicts that are only a package rename resolve themselves
declare -g PACMAN_AUTO_RESOLVE_CONFLICTS="${PACMAN_AUTO_RESOLVE_CONFLICTS:-true}"

# "package:dependency" pairs to hold back when the package pins a dependency
# version that no longer matches the installed one (empty by default)
declare -g DEP_MISMATCH_HOLDS="${DEP_MISMATCH_HOLDS:-}"

# Config file location
CONFIG_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/updatelite"
CONFIG_FILE="$CONFIG_DIR/config"

# Report whether variable $1 came from the environment. Defaults are plain
# shell variables; only what the caller exported, as in
# "ENABLE_DOCKER=true updatelite", carries the export attribute.
config_from_environment() {
    local decl
    decl=$(declare -p "$1" 2>/dev/null) || return 1
    decl="${decl#declare -}"
    [[ "${decl%% *}" == *x* ]]
}

# Load configuration from file (safe parsing, no eval/source). A key given in
# the environment wins over the file for that run.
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
            # These patterns are the literal text, not something to expand
            # shellcheck disable=SC2016,SC2088
            case "$value" in
                '~'|'~/'*)             value="$HOME${value#\~}" ;;
                '$HOME'|'$HOME/'*)     value="$HOME${value#\$HOME}" ;;
                '${HOME}'|'${HOME}/'*) value="$HOME${value#\$\{HOME\}}" ;;
            esac
        fi

        # Only set known configuration keys
        case "$key" in
            ENABLE_PACMAN|ENABLE_AUR|ENABLE_FLATPAK|ENABLE_DOCKER|ENABLE_FIRMWARE|\
            AUR_SKIP_PACKAGES|ENABLE_AUR_SCAN|AUR_SCAN_TRUST|\
            CLEANUP_ORPHANS|CLEANUP_CACHE|CLEANUP_JOURNAL|JOURNAL_VACUUM_DAYS|\
            CLEANUP_USER_CACHES|CLEANUP_USER_CACHE_PIP|CLEANUP_USER_CACHE_UV|\
            CLEANUP_USER_CACHE_AUR_BUILDS|CLEANUP_USER_CACHE_THUMBNAILS|\
            USER_CACHE_MAX_DAYS|USER_CACHE_MIN_SIZE_MB|\
            ENABLE_LOGGING|LOG_DIR|\
            ENABLE_PHRASES|ENABLE_COLORS|\
            CRITICAL_PACKAGES|DEP_MISMATCH_HOLDS|\
            PACMAN_AUTO_RESOLVE_CONFLICTS|RATE_MIRRORS|RATE_MIRRORS_MAX_AGE_DAYS)
                if ! config_from_environment "$key"; then
                    declare -g "$key=$value"
                fi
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

# Packages to skip during AUR update (space-separated)
AUR_SKIP_PACKAGES=

# Review each AUR update's PKGBUILD with cachyos-pi-scan (CachyOS Package
# Installer) before building it. A dangerous finding holds the package back;
# warnings are shown and the build goes ahead.
ENABLE_AUR_SCAN=true

# Packages reviewed but never held back (space-separated)
AUR_SCAN_TRUST=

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

# Rank the mirrors with cachyos-rate-mirrors before syncing, only when
# /etc/pacman.d/mirrorlist is older than RATE_MIRRORS_MAX_AGE_DAYS. CachyOS
# already does this on a timer; this covers a timer that did not run.
RATE_MIRRORS=true
RATE_MIRRORS_MAX_AGE_DAYS=10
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

# Detect the AUR helper
#
# paru is the only one: it is the build engine the CachyOS Package Installer
# itself drives for AUR packages, so updateLITE builds the same way the
# graphical installer does. Prints "none" when it is not installed.
detect_aur_helper() {
    if command -v paru &>/dev/null; then
        echo "paru"
    else
        echo "none"
    fi
}
