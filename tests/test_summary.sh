#!/usr/bin/env bash
# Test header and summary display

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"

source "$PROJECT_DIR/lib/colors.sh"
source "$PROJECT_DIR/lib/config.sh"
source "$PROJECT_DIR/lib/utils.sh"
source "$PROJECT_DIR/lib/phrases.sh"
source "$PROJECT_DIR/lib/summary.sh"

# Test 1: the header runs without a terminal
#
# A systemd timer gives no TERM and no tty. clear fails there, and under
# errexit that ended every unattended run before anything was updated.
test_header_without_terminal() {
    local out rc=0
    out=$(env -u TERM bash -c '
        set -euo pipefail
        source "$1/lib/colors.sh"
        source "$1/lib/config.sh"
        source "$1/lib/utils.sh"
        source "$1/lib/phrases.sh"
        source "$1/lib/summary.sh"
        show_header
        echo "after header"
    ' _ "$PROJECT_DIR" < /dev/null 2>&1) || rc=$?
    [[ $rc -eq 0 && "$out" == *"after header"* ]] || exit 1
    # Nothing to clear when the output is not a terminal
    [[ "$out" != *$'\033[H'* && "$out" != *$'\033[2J'* ]] || exit 1
}

# Test 2: AUR packages held back are counted and listed with their reason
test_summary_held_back() {
    local out
    init_tracking
    UPDATES_AUR=1
    AUR_HELD=("ul-bad|DANGER: Downloads a script and runs it directly"
              "ul-old|build failed on 2026-12-01")

    out=$(show_summary 2>&1)
    [[ "$out" == *"2 held"* ]] || exit 1
    [[ "$out" == *"AUR HELD BACK"* ]] || exit 1
    [[ "$out" == *"ul-bad"* && "$out" == *"DANGER: Downloads a script and runs it directly"* ]] || exit 1
    [[ "$out" == *"ul-old"* && "$out" == *"build failed on 2026-12-01"* ]] || exit 1

    # Nothing held: no section
    AUR_HELD=()
    out=$(show_summary 2>&1)
    [[ "$out" != *"AUR HELD BACK"* && "$out" != *" held"* ]] || exit 1
}

test_header_without_terminal
test_summary_held_back

exit 0
