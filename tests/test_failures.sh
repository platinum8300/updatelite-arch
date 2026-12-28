#!/usr/bin/env bash
# Test what a run does and reports when one of its steps fails

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(dirname "$SCRIPT_DIR")"

source "$PROJECT_DIR/lib/colors.sh"
source "$PROJECT_DIR/lib/config.sh"
source "$PROJECT_DIR/lib/utils.sh"
source "$PROJECT_DIR/lib/phrases.sh"
source "$PROJECT_DIR/lib/summary.sh"
source "$PROJECT_DIR/lib/pacman.sh"
source "$PROJECT_DIR/lib/aurbuild.sh"
source "$PROJECT_DIR/lib/aurscan.sh"
source "$PROJECT_DIR/lib/aur.sh"
source "$PROJECT_DIR/lib/flatpak.sh"
source "$PROJECT_DIR/lib/firmware.sh"
source "$PROJECT_DIR/lib/cleanup.sh"

ENABLE_AUR_SCAN=false
STATE=$(mktemp -d)
trap 'rm -rf "$STATE"; rm -f "${PACMAN_OUTPUT_LOG:-}"' EXIT
export XDG_CACHE_HOME="$STATE/cache"
export LOG_DIR="$STATE/logs"

fail() {
    echo "FAIL: $1" >&2
    exit 1
}

start_run() {
    rm -f "${PACMAN_OUTPUT_LOG:-}"
    init_tracking
}

# Test 1: a failed upgrade is recorded, and a successful one is not
test_pacman_failure_recorded() {
    # Called by the code under test
    # shellcheck disable=SC2329
    refresh_mirrors_if_stale() { :; }

    start_run
    run_pacman_syu() { echo "error: failed retrieving file 'core.db' from mirror" > "$PACMAN_OUTPUT_LOG"; return 1; }
    update_pacman >/dev/null 2>&1 || fail "a pacman failure must not abort the run"
    [[ "$PACMAN_FAILED" == "true" ]] || fail "the failure was not recorded"
    [[ " ${RUN_PROBLEMS[*]} " == *" pacman "* ]] || fail "pacman is not among the problems"
    [[ "$PACMAN_FAILURE" == *"mirror or network"* ]] || fail "the reason was not kept: $PACMAN_FAILURE"

    start_run
    # Called by the code under test
    # shellcheck disable=SC2329
    run_pacman_syu() { :; }
    update_pacman >/dev/null 2>&1
    [[ "$PACMAN_FAILED" == "false" && ${#RUN_PROBLEMS[@]} -eq 0 ]] || fail "a clean upgrade was reported as failed"
}

# Test 2: after a failed upgrade the AUR, the orphans and the package cache are
# left alone
#
# The databases are synced but the system is not upgraded, so an AUR build would
# pull dependencies into a partial upgrade, and "pacman -Sc" keeps only the
# installed versions: it would delete the packages just downloaded.
test_unsafe_steps_skipped() {
    local out
    : > "$STATE/calls"
    # Called by the code under test
    # shellcheck disable=SC2329
    sudo() { echo "sudo $*" >> "$STATE/calls"; }
    # shellcheck disable=SC2329,SC2032
    pacman() { echo "pacman $*" >> "$STATE/calls"; }
    # shellcheck disable=SC2329
    update_aur_paru() { echo "aur" >> "$STATE/calls"; }
    # shellcheck disable=SC2329
    detect_aur_helper() { echo paru; }
    # shellcheck disable=SC2329
    has_command() { return 1; }

    start_run
    # shellcheck disable=SC2034
    CLEANUP_JOURNAL=false CLEANUP_USER_CACHES=false
    PACMAN_FAILED=true
    out=$(update_aur; system_cleanup)
    [[ ! -s "$STATE/calls" ]] || fail "ran after a failed upgrade: $(cat "$STATE/calls")"
    [[ "$out" == *"AUR updates skipped"* ]] || fail "skipping the AUR was not reported"
    [[ "$out" == *"rphan packages and package cache skipped"* ]] || fail "skipping the cleanup was not reported"

    PACMAN_FAILED=false
    update_aur >/dev/null
    grep -qx "aur" "$STATE/calls" || fail "the AUR must be updated after a clean upgrade"

    unset -f sudo pacman
    source "$PROJECT_DIR/lib/config.sh"
    source "$PROJECT_DIR/lib/utils.sh"
    source "$PROJECT_DIR/lib/aur.sh"
}

# Test 3: the summary and the footer say that the run failed
test_failure_reported() {
    local out
    start_run
    PACMAN_FAILED=true
    PACMAN_FAILURE="Downloads failed: mirror or network problem"
    RUN_PROBLEMS=(pacman)

    out=$(show_summary; show_footer)
    [[ "$out" != *"already up to date"* ]] || fail "a failed upgrade was reported as up to date"
    [[ "$out" == *"System packages were NOT upgraded"* ]] || fail "the summary hides the failure"
    [[ "$out" == *"Downloads failed: mirror or network problem"* ]] || fail "the reason is missing"
    [[ "$out" == *"COMPLETED WITH ERRORS"* && "$out" == *"pacman"* ]] || fail "the footer hides the failure"

    start_run
    out=$(show_summary; show_footer)
    [[ "$out" == *"already up to date"* ]] || fail "a clean run must say it is up to date"
    [[ "$out" == *"COMPLETED"* && "$out" != *"ERRORS"* ]] || fail "a clean run was reported as failed"
}

# Test 4: the exit status tells a failed run from a good one
test_exit_status() {
    start_run
    run_exit_status || fail "a clean run must exit 0"
    RUN_PROBLEMS=(flatpak)
    run_exit_status && fail "a run with problems must not exit 0"
    return 0
}

# Test 5: Flatpak apps are listed as updated only once they are
test_flatpak_failure() {
    # Called by the code under test
    # shellcheck disable=SC2329
    has_command() { return 0; }
    # shellcheck disable=SC2329
    flatpak() {
        case "$1" in
            remote-ls)
                printf 'Good\torg.good\t2.0\tstable\n'
                printf 'Bad\torg.bad\t3.0\tstable\n' ;;
            update) return "$FLATPAK_RC" ;;
        esac
    }

    start_run
    FLATPAK_RC=1
    update_flatpak >/dev/null 2>&1
    [[ ${#FLATPAK_PACKAGES[@]} -eq 0 && "$UPDATES_FLATPAK" -eq 0 ]] || fail "failed Flatpak updates were listed as done"
    [[ " ${RUN_PROBLEMS[*]} " == *" flatpak "* ]] || fail "flatpak is not among the problems"

    start_run
    FLATPAK_RC=0
    update_flatpak >/dev/null 2>&1
    [[ ${#FLATPAK_PACKAGES[@]} -eq 2 && "$UPDATES_FLATPAK" -eq 2 && ${#RUN_PROBLEMS[@]} -eq 0 ]] \
        || fail "successful Flatpak updates were not counted"

    unset -f flatpak
    source "$PROJECT_DIR/lib/utils.sh"
}

# Test 6: a fwupdmgr error is not a firmware update
test_firmware_failure() {
    # Called by the code under test
    # shellcheck disable=SC2329
    has_command() { return 0; }
    # shellcheck disable=SC2329
    fwupdmgr() {
        case "$1" in
            get-updates) echo "Device X has a firmware update"; return "$FW_CHECK_RC" ;;
            update) echo "update" >> "$STATE/fw"; return "$FW_UPDATE_RC" ;;
        esac
    }

    # The check itself fails: nothing is known to be pending, nothing is applied
    start_run
    rm -f "$STATE/fw"
    FW_CHECK_RC=1 FW_UPDATE_RC=0
    update_firmware >/dev/null 2>&1
    [[ ! -e "$STATE/fw" && "$UPDATES_FIRMWARE" -eq 0 ]] || fail "applied firmware after a failed check"
    [[ " ${RUN_PROBLEMS[*]} " == *" firmware "* ]] || fail "the failed check was not reported"

    # The update fails
    start_run
    FW_CHECK_RC=0 FW_UPDATE_RC=1
    update_firmware >/dev/null 2>&1
    [[ "$UPDATES_FIRMWARE" -eq 0 ]] || fail "a failed firmware update was counted"
    [[ " ${RUN_PROBLEMS[*]} " == *" firmware "* ]] || fail "the failed update was not reported"

    # It works
    start_run
    FW_CHECK_RC=0 FW_UPDATE_RC=0
    update_firmware >/dev/null 2>&1
    [[ "$UPDATES_FIRMWARE" -eq 1 && ${#RUN_PROBLEMS[@]} -eq 0 ]] || fail "a firmware update was not counted"

    unset -f fwupdmgr
    source "$PROJECT_DIR/lib/utils.sh"
}

# Test 7: a build that failed for lack of network is not remembered
#
# The record holds a package back until its version or the compiler changes. A
# dropped connection says nothing about the package.
test_network_failure_not_remembered() {
    local rc log
    log="$STATE/build.log"

    printf '%s\n' "curl: (6) Could not resolve host: github.com" "==> ERROR: Failure while downloading x.tar.gz" > "$log"
    aur_log_has_network_error "$log" || fail "a DNS failure was not recognised"
    printf '%s\n' "fatal: unable to access 'https://github.com/a/b/': Failed to connect to github.com port 443" > "$log"
    aur_log_has_network_error "$log" || fail "a refused connection was not recognised"
    # A missing source is the package's own problem
    printf '%s\n' "curl: (22) The requested URL returned error: 404" "==> ERROR: Failure while downloading x.tar.gz" > "$log"
    aur_log_has_network_error "$log" && fail "a 404 was taken for a network failure"

    # Called by the code under test
    # shellcheck disable=SC2329
    aur_helper_rebuild() { echo "error: Could not resolve host: aur.archlinux.org"; return 1; }
    # shellcheck disable=SC2329
    aur_makepkg_build() { return 1; }
    rc=0
    aur_upgrade_one paru ul-test-net >/dev/null 2>&1 || rc=$?
    [[ $rc -eq 3 && "$AUR_LAST_REASON" == "network error" ]] || fail "rc=$rc reason=$AUR_LAST_REASON"

    source "$PROJECT_DIR/lib/aurbuild.sh"
    source "$PROJECT_DIR/lib/aur.sh"
}

test_pacman_failure_recorded
test_unsafe_steps_skipped
test_failure_reported
test_exit_status
test_flatpak_failure
test_firmware_failure
test_network_failure_not_remembered

exit 0
