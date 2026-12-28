#!/usr/bin/env bash
# utils.sh - Common utility functions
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

# Script version
VERSION="2.0.1"

# Tracking variables
declare -g UPDATES_PACMAN=0
declare -g UPDATES_AUR=0
declare -g UPDATES_AUR_FAILED=0
declare -g UPDATES_FLATPAK=0
declare -g UPDATES_DOCKER=0
declare -g UPDATES_FIRMWARE=0
declare -g ORPHANS_REMOVED=0
declare -g CACHE_FREED=""
declare -g JOURNAL_FREED=""
declare -g USER_CACHES_FREED=""
declare -g START_TIME=0
declare -g LOG_LINE_START=0
declare -g PACMAN_OUTPUT_LOG=""

# Package lists for summary
declare -ga PACMAN_PACKAGES=()
declare -ga AUR_PACKAGES=()
declare -ga FLATPAK_PACKAGES=()

# AUR packages not attempted in this run, as "name|reason"
declare -ga AUR_HELD=()

# Whether the system upgrade failed, and why. What depends on it is skipped.
declare -g PACMAN_FAILED=false
declare -g PACMAN_FAILURE=""

# Steps that failed in this run. Anything here makes the run end with an error.
declare -ga RUN_PROBLEMS=()

# Initialize tracking
init_tracking() {
    UPDATES_PACMAN=0
    UPDATES_AUR=0
    UPDATES_AUR_FAILED=0
    UPDATES_FLATPAK=0
    UPDATES_DOCKER=0
    UPDATES_FIRMWARE=0
    ORPHANS_REMOVED=0
    CACHE_FREED=""
    JOURNAL_FREED=""
    USER_CACHES_FREED=""
    START_TIME=$(date +%s)
    PACMAN_PACKAGES=()
    AUR_PACKAGES=()
    FLATPAK_PACKAGES=()
    AUR_HELD=()
    PACMAN_FAILED=false
    PACMAN_FAILURE=""
    RUN_PROBLEMS=()
    PACMAN_OUTPUT_LOG=$(mktemp /tmp/updatelite-pacman.XXXXXX)

    # Save initial pacman log line count
    if [[ -f /var/log/pacman.log ]]; then
        LOG_LINE_START=$(wc -l < /var/log/pacman.log)
    else
        LOG_LINE_START=0
    fi
}

# Check if running as root
check_not_root() {
    if [[ $EUID -eq 0 ]]; then
        echo -e "${RED}ERROR: Do not run this script as root. It will use sudo when needed.${RESET}"
        exit 1
    fi
}

# Check required dependencies
check_deps() {
    local missing=()

    command -v pacman &>/dev/null || missing+=("pacman")
    command -v sudo &>/dev/null || missing+=("sudo")

    if [[ ${#missing[@]} -gt 0 ]]; then
        echo -e "${RED}ERROR: Missing required dependencies: ${missing[*]}${RESET}"
        exit 1
    fi

    # Check for gum (optional but recommended)
    if ! command -v gum &>/dev/null; then
        echo -e "${YELLOW}  ! gum not found. Install for better experience: sudo pacman -S gum${RESET}"
    fi
}

# Keep sudo alive for the duration of the run. Long AUR builds can exceed
# the sudo timeout, stalling an unattended run to ask for a password again.
declare -g SUDO_KEEPALIVE_PID=""

start_sudo_keepalive() {
    # A passwordless sudoers rule needs neither the prompt nor the keepalive,
    # and must be checked first: with "NOPASSWD: ALL" there is no credential for
    # "sudo -v" to refresh, so it asks for a password anyway and fails outright
    # where no terminal can answer. Refusing to start there would be wrong, as
    # every command the run makes would in fact have succeeded.
    if sudo -n true 2>/dev/null; then
        return 0
    fi

    if ! sudo -v; then
        echo -e "${RED}ERROR: sudo authentication failed${RESET}"
        exit 1
    fi
    (
        while true; do
            sleep 60
            kill -0 "$$" 2>/dev/null || exit
            sudo -n true 2>/dev/null || exit
        done
    ) &
    SUDO_KEEPALIVE_PID=$!
}

# Release resources on exit (sudo keepalive, pacman output temp log).
# Registered as an EXIT trap so cleanup also happens on early failures.
cleanup_on_exit() {
    if [[ -n "$SUDO_KEEPALIVE_PID" ]]; then
        kill "$SUDO_KEEPALIVE_PID" 2>/dev/null || true
    fi
    if [[ -n "${PACMAN_OUTPUT_LOG:-}" && -f "$PACMAN_OUTPUT_LOG" ]]; then
        rm -f "$PACMAN_OUTPUT_LOG"
    fi
    # The AUR build-time gate, when a run is interrupted while it is open
    if [[ -n "${AUR_GATE_DIR:-}" && -d "$AUR_GATE_DIR" ]]; then
        rm -rf "$AUR_GATE_DIR"
    fi
}

# Check if a command exists
has_command() {
    command -v "$1" &>/dev/null
}

# Check if a systemd service is active
is_service_active() {
    systemctl is-active --quiet "$1" 2>/dev/null
}

# Draw section header (matches original style)
show_section() {
    local title="$1"
    local color="$2"
    local icon="$3"

    echo ""
    echo -e "${BOLD}${color}${icon} ${title}${RESET}"
    echo -e "${DIM}─────────────────────────────────────────────${RESET}"
}

# End section (just adds spacing)
end_section() {
    echo ""
}

# The exit status of the whole run: non-zero when any step failed, so a timer
# or a script can tell.
run_exit_status() {
    [[ ${#RUN_PROBLEMS[@]} -eq 0 ]]
}

# Get elapsed time
get_elapsed_time() {
    local end_time
    end_time=$(date +%s)
    local elapsed=$((end_time - START_TIME))
    local minutes=$((elapsed / 60))
    local seconds=$((elapsed % 60))
    echo "${minutes} min ${seconds} sec"
}

# Progress bar (matches original style)
progress_bar() {
    local current=$1
    local total=$2
    local width=20

    local percent=$((current * 100 / total))
    local filled=$((current * width / total))
    local empty=$((width - filled))

    local bar=""
    for ((i=0; i<filled; i++)); do
        bar+="█"
    done
    for ((i=0; i<empty; i++)); do
        bar+="░"
    done

    echo "$bar $percent%"
}

# Log message if logging is enabled
log_message() {
    if [[ "$ENABLE_LOGGING" != "true" ]]; then
        return
    fi

    local level="${1:-INFO}"
    local message="$2"
    local timestamp
    timestamp=$(date '+%Y-%m-%d %H:%M:%S')

    mkdir -p "$LOG_DIR"
    echo "[$timestamp] [$level] $message" >> "$LOG_DIR/updatelite.log"
}
