#!/usr/bin/env bash
# aur.sh - AUR updates through paru (matches original visual style)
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

# Check whether a package is listed in AUR_SKIP_PACKAGES (space-separated)
aur_should_skip() {
    local pkg="$1" skip
    for skip in ${AUR_SKIP_PACKAGES:-}; do
        [[ "$pkg" == "$skip" ]] && return 0
    done
    return 1
}

# Report whether $1 is one of the remaining arguments.
aur_in_list() {
    local want="$1" item
    shift
    for item in "$@"; do
        [[ "$item" == "$want" ]] && return 0
    done
    return 1
}

# A pending line paru marks with a trailing bracketed tag ("[ignored]", or its
# translation) is a package pacman.conf holds back. paru reports it and leaves
# it alone, so updateLITE does too.
aur_entry_is_pinned() {
    [[ "$1" =~ \ \[[^]]*\]$ ]]
}

# Hold a package back: paru is told to leave it alone, and outside a preview
# the reason is kept for the summary.
aur_hold() {
    local pkg="$1" reason="$2" mode="$3"

    AUR_TO_IGNORE+=("$pkg")
    if [[ "$mode" != "preview" ]]; then
        AUR_HELD+=("${pkg}|${reason}")
    fi
}

# Decide, for every pending "name old -> new" line, whether it is attempted in
# this run, printing one line per package:
#
#   - pinned in pacman.conf: shown, left to pacman
#   - listed in AUR_SKIP_PACKAGES: skipped
#   - this exact version already failed on this toolchain: held back
#   - the PKGBUILD review finds something dangerous: held back, unless the
#     package is in AUR_SCAN_TRUST
#   - anything else is built, with any warnings the review raised alongside,
#     and the reviewed commit is approved for the build-time gate
#
# Fills AUR_TO_BUILD with the lines to build and AUR_TO_IGNORE with the names
# paru must leave alone, and appends what is held back to AUR_HELD. With
# "preview" as $2 nothing is recorded and the wording says what a real run would
# do. Shared by the update and the dry run, so both decide identically.
AUR_TO_BUILD=()
AUR_TO_IGNORE=()
aur_classify_pending() {
    local pending="$1" mode="${2:-run}"
    local entry pkg target reason note scan_rc scan_state memory_held=0 count approve
    AUR_TO_BUILD=()
    AUR_TO_IGNORE=()
    scan_state=$(aur_scan_state)

    while IFS= read -r entry; do
        if [[ -z "$entry" ]]; then
            continue
        fi

        if aur_entry_is_pinned "$entry"; then
            echo -e "    ${DIM}· ${entry}${RESET}"
            continue
        fi

        pkg="${entry%% *}"
        target="${entry##* }"

        if aur_should_skip "$pkg"; then
            echo -e "    ${DIM}· $entry (in AUR_SKIP_PACKAGES)${RESET}"
            AUR_TO_IGNORE+=("$pkg")
            continue
        fi

        # A package that already failed at this exact version, on this exact
        # toolchain, will fail the same way again. Saying so in one line beats
        # spending several minutes rediscovering it on every run. --retry-failed
        # sets the record aside for one run.
        note=""
        if reason=$(aur_failure_reason "$pkg" "$target"); then
            if [[ "${RETRY_FAILED:-false}" == "true" ]]; then
                note="retrying after ${reason}"
            else
                echo -e "    ${DIM}· $entry (${reason})${RESET}"
                aur_hold "$pkg" "$reason" "$mode"
                memory_held=$(( memory_held + 1 ))
                continue
            fi
        fi

        approve=""
        if [[ "$scan_state" == "on" ]]; then
            scan_rc=0
            aur_scan_package "$pkg" || scan_rc=$?
            approve="$AUR_SCAN_DIR"

            case "$scan_rc" in
                2)
                    if aur_scan_trusted "$pkg"; then
                        note="${note:+${note}; }DANGER, trusted: ${AUR_SCAN_SUMMARY:-see the scan report}"
                    else
                        if [[ "$mode" == "preview" ]]; then
                            echo -e "    ${YELLOW}! $entry would be held back: ${AUR_SCAN_SUMMARY:-dangerous pattern}${RESET}"
                        else
                            echo -e "    ${YELLOW}! $entry held back: ${AUR_SCAN_SUMMARY:-dangerous pattern}${RESET}"
                        fi
                        if [[ -n "$AUR_SCAN_REPORT" ]]; then
                            echo -e "      ${DIM}report: ${AUR_SCAN_REPORT/#$HOME/\~}${RESET}"
                        fi
                        aur_hold "$pkg" "DANGER: ${AUR_SCAN_SUMMARY:-see ${AUR_SCAN_REPORT/#$HOME/\~}}" "$mode"
                        continue
                    fi
                    ;;
                1)
                    count="${AUR_SCAN_COUNT} warnings"
                    if [[ "$AUR_SCAN_COUNT" -eq 1 ]]; then
                        count="1 warning"
                    fi
                    if aur_scan_warnings_seen "$pkg" "$AUR_SCAN_SUMMARY"; then
                        note="${note:+${note}; }${count}, unchanged since the last review"
                    else
                        note="${note:+${note}; }${count}: ${AUR_SCAN_SUMMARY}"
                    fi
                    ;;
                3)
                    # Nothing was approved, so the gate reviews whatever paru
                    # fetches before building it
                    note="${note:+${note}; }not reviewed yet: ${AUR_SCAN_SUMMARY}; reviewed at build time"
                    approve=""
                    ;;
            esac
            if [[ "$mode" != "preview" && "$scan_rc" -eq 1 ]]; then
                aur_scan_remember_warnings "$pkg" "$AUR_SCAN_SUMMARY"
            elif [[ "$mode" != "preview" && "$scan_rc" -ne 3 ]]; then
                aur_scan_remember_warnings "$pkg" ""
            fi
            aur_gate_approve "$approve"
        fi

        if [[ -n "$note" ]]; then
            echo -e "    • $entry ${DIM}(${note})${RESET}"
        else
            echo "    • $entry"
        fi
        AUR_TO_BUILD+=("$entry")
    done <<< "$pending"

    if [[ $memory_held -gt 0 ]]; then
        echo -e "${DIM}    ${memory_held} held back after an earlier failure; a new version or toolchain"
        echo -e "    retries them automatically, and so do ${AUR_RETRY_DAYS} days;"
        echo -e "    --retry-failed forces it now${RESET}"
    fi
}

# List pending AUR updates as "name old -> new" lines, one per package.
#
# paru exits 1 when there is nothing to report, just as it does when it fails,
# so the exit code alone cannot tell the two apart: a failure is a non-zero
# exit that also printed an error. Its messages are read untranslated, so that
# error is recognised in any language. Returns non-zero only then, so callers
# can tell "nothing pending" apart from "could not ask" instead of reporting a
# clean run. Shared by the update and the dry run.
aur_list_pending() {
    local helper="$1" out="" err rc=0

    err=$(mktemp)
    out=$(aur_untranslated "$helper" -Qua 2>"$err") || rc=$?

    if [[ $rc -ne 0 ]] && grep -qiE '(^|[^[:alpha:]])error' "$err"; then
        rm -f "$err"
        return 1
    fi
    rm -f "$err"

    if [[ -n "$out" ]]; then
        printf '%s\n' "$out"
    fi
}

# Update AUR packages
#
# Orchestrator: checks that paru is there, prints the shared section chrome and
# hands over to the paru backend, which populates the shared tracking globals
# (AUR_PACKAGES, AUR_HELD, UPDATES_AUR, UPDATES_AUR_FAILED) the summary renders.
update_aur() {
    if [[ "$ENABLE_AUR" != "true" ]]; then
        return 0
    fi

    local helper
    helper=$(detect_aur_helper)

    if [[ "$helper" == "none" ]]; then
        echo -e "${YELLOW}  ! paru not found: AUR updates skipped. Install it: sudo pacman -S paru${RESET}"
        return 0
    fi

    show_section "AUR - Arch User Repository ($helper)" "${MAGENTA}" "📦"

    # The databases are synced but the system was not upgraded: building now
    # would install dependencies from the new state, a partial upgrade
    if [[ "$PACMAN_FAILED" == "true" ]]; then
        echo -e "${YELLOW}  ! AUR updates skipped: the system upgrade failed${RESET}"
        end_section
        return 0
    fi

    aur_prune_logs
    aur_scan_status_line
    echo -e "${MAGENTA}  → Checking and updating AUR packages...${RESET}"
    echo ""

    local backend_rc=0
    update_aur_paru "$helper" || backend_rc=$?

    echo ""
    if [[ $backend_rc -ne 0 ]]; then
        echo -e "${YELLOW}  ! AUR process completed with errors${RESET}"
        RUN_PROBLEMS+=("AUR")
    else
        echo -e "${GREEN}  ✓ AUR process completed${RESET}"
    fi

    end_section
}

# AUR backend for paru
#
#   1. list what is pending and decide, per package, whether it is attempted,
#      reviewing each PKGBUILD on the way (aur_classify_pending)
#   2. one bulk "paru -Sua", the fast path when nothing is wrong, with every
#      package held back passed through --ignore
#   3. whatever the bulk pass left pending goes through the escalation in
#      aurbuild.sh one package at a time, and what still fails is remembered
#   4. the result is scored by comparing what is pending before and after
#
# Everything paru builds in that time, in bulk or one by one, goes through the
# build-time gate (aurscan.sh). The helper is a parameter so the tests can drive
# a stub.
update_aur_paru() {
    local rc=0

    aur_gate_open
    aur_paru_upgrade "$@" || rc=$?
    aur_gate_close

    return $rc
}

aur_paru_upgrade() {
    local helper="$1"

    local pending list_rc=0
    pending=$(aur_list_pending "$helper") || list_rc=$?

    if [[ $list_rc -ne 0 ]]; then
        echo -e "${YELLOW}  ! Could not read pending AUR updates from ${helper}${RESET}"
        echo -e "${DIM}    Run '${helper} -Qua' to see why${RESET}"
        return 1
    fi

    if [[ -z "$pending" ]]; then
        echo -e "${GREEN}  ✓ All AUR packages are up to date${RESET}"
        return 0
    fi

    echo -e "${CYAN}  Packages available for update:${RESET}"
    aur_classify_pending "$pending" run
    echo ""

    local pending_list=("${AUR_TO_BUILD[@]}") ignored=("${AUR_TO_IGNORE[@]}") entry pkg

    if [[ ${#pending_list[@]} -eq 0 ]]; then
        echo -e "${DIM}  · Nothing left to attempt${RESET}"
        return 0
    fi

    local pending_names=()
    for entry in "${pending_list[@]}"; do
        pending_names+=("${entry%% *}")
    done

    # Attempt 1: one bulk upgrade. -Sua and not -Syu: the pacman phase has just
    # synced and upgraded the repositories, so only the AUR is left.
    local ignore_flag=()
    if [[ ${#ignored[@]} -gt 0 ]]; then
        ignore_flag=("--ignore=$(IFS=,; echo "${ignored[*]}")")
    fi

    local bulk_rc=0
    "$helper" -Sua --noconfirm --skipreview --color always "${ignore_flag[@]}" "${AUR_GATE_ARGS[@]}" || bulk_rc=$?

    # Whatever the gate stopped is held back, not failed: it is neither
    # retried nor remembered as a build failure, and a dependency that was
    # never pending here is reported under its own name.
    local gate_held=() reason held_base
    if [[ -n "$AUR_GATE_DIR" ]]; then
        for entry in "${pending_names[@]}"; do
            if reason=$(aur_gate_held_reason "$entry"); then
                echo -e "${YELLOW}  ! ${entry} held back at build time: ${reason}${RESET}"
                AUR_HELD+=("${entry}|DANGER at build time: ${reason}")
                gate_held+=("$entry")
            fi
        done
        # Split packages share a base, so the records go once all are matched
        for entry in "${gate_held[@]}"; do
            aur_gate_forget "$entry"
        done
        for held_base in "$AUR_GATE_DIR"/held/*; do
            [[ -f "$held_base" ]] || continue
            echo -e "${YELLOW}  ! AUR dependency $(basename "$held_base") held back at build time: $(< "$held_base")${RESET}"
            AUR_HELD+=("$(basename "$held_base")|AUR dependency, DANGER at build time: $(< "$held_base")")
            rm -f "$held_base"
        done
    fi

    # Attempt 2: everything still pending gets the full escalation, one package
    # at a time. Re-query rather than reusing the original list, so packages the
    # bulk pass already installed are not rebuilt. Only packages that were
    # classified above are eligible: anything that showed up since was never
    # reviewed, and anything held back stays held back.
    if [[ $bulk_rc -ne 0 ]]; then
        local still remaining=() targets=() retry_rc=0 index
        still=$(aur_list_pending "$helper") || retry_rc=$?

        if [[ $retry_rc -eq 0 ]]; then
            while IFS= read -r entry; do
                if [[ -z "$entry" ]] || aur_entry_is_pinned "$entry"; then
                    continue
                fi
                pkg="${entry%% *}"
                if aur_in_list "$pkg" "${pending_names[@]}" \
                    && ! aur_in_list "$pkg" "${gate_held[@]}"; then
                    remaining+=("$pkg")
                    targets+=("${entry##* }")
                fi
            done <<< "$still"
        fi

        if [[ ${#remaining[@]} -gt 0 ]]; then
            echo ""
            echo -e "${CYAN}  Building ${#remaining[@]} package(s) individually...${RESET}"
            local one_rc
            for index in "${!remaining[@]}"; do
                pkg="${remaining[$index]}"
                echo -e "${CYAN}  -> [$(( index + 1 ))/${#remaining[@]}] ${pkg}${RESET}"
                one_rc=0
                aur_upgrade_one "$helper" "$pkg" || one_rc=$?
                case "$one_rc" in
                    0)
                        echo -e "${GREEN}     ${AUR_MARK_OK} ${pkg}${RESET}"
                        ;;
                    2)
                        echo -e "${YELLOW}     ${AUR_MARK_FAIL} ${pkg} (${AUR_LAST_REASON})${RESET}"
                        AUR_HELD+=("${pkg}|${AUR_LAST_REASON}")
                        gate_held+=("$pkg")
                        ;;
                    3)
                        # Says nothing about the package: not remembered
                        echo -e "${YELLOW}     ${AUR_MARK_FAIL} ${pkg} (${AUR_LAST_REASON}, retried on the next run)${RESET}"
                        ;;
                    *)
                        echo -e "${YELLOW}     ${AUR_MARK_FAIL} ${pkg} (${AUR_LAST_REASON})${RESET}"
                        aur_record_failure "$pkg" "${targets[$index]}" "$AUR_LAST_REASON"
                        ;;
                esac
            done
        fi
    fi

    # Determine results by comparing before/after state. If paru cannot be
    # queried now, none of the upgrades can be confirmed, so count them failed
    # rather than silently crediting them as successful.
    local still_pending
    list_rc=0
    still_pending=$(aur_list_pending "$helper") || list_rc=$?

    if [[ $list_rc -ne 0 ]]; then
        echo -e "${YELLOW}  ! Could not verify which packages were upgraded${RESET}"
        UPDATES_AUR_FAILED=$(( UPDATES_AUR_FAILED + ${#pending_list[@]} ))
        return 1
    fi

    still_pending=$(awk '{print $1}' <<< "$still_pending")

    local failed=0
    for entry in "${pending_list[@]}"; do
        pkg="${entry%% *}"
        if aur_in_list "$pkg" "${gate_held[@]}"; then
            continue
        fi
        if [[ -z "$still_pending" ]] || ! grep -qxF "$pkg" <<< "$still_pending"; then
            AUR_PACKAGES+=("$entry")
            ((UPDATES_AUR++)) || true
            # Whatever installed it, an earlier failure no longer applies
            aur_clear_failure "$pkg"
        else
            ((UPDATES_AUR_FAILED++)) || true
            failed=$(( failed + 1 ))
        fi
    done

    if [[ $failed -gt 0 ]]; then
        return 1
    fi
}

# Rebuild and reinstall one package with paru, for the escalation in
# aurbuild.sh. --nocheck and --skipreview keep a failing check() or an unread
# PKGBUILD diff from being what stops an unattended update; the build-time gate
# still reviews what paru is about to build.
aur_helper_rebuild() {
    local helper="$1" pkg="$2"

    "$helper" -S --noconfirm --skipreview --nocheck "${AUR_GATE_ARGS[@]}" "$pkg"
}

# Build logs and review reports are for looking into a recent problem. Older
# ones only accumulate, so they are removed after AUR_LOG_MAX_DAYS.
AUR_LOG_MAX_DAYS=30
aur_prune_logs() {
    local dir
    for dir in "${LOG_DIR:-$HOME/logs/updatelite}/build" "${LOG_DIR:-$HOME/logs/updatelite}/scan"; do
        if [[ -d "$dir" ]]; then
            find "$dir" -maxdepth 1 -type f -mtime "+${AUR_LOG_MAX_DAYS}" -delete 2>/dev/null || true
        fi
    done
}

# List foreign (AUR) packages
list_aur_packages() {
    pacman -Qm
}
