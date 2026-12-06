#!/usr/bin/env bash
# aurscan.sh - review AUR updates with cachyos-pi-scan before they are built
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
#
# The CachyOS Package Installer reviews a PKGBUILD before paru builds it, and
# ships the checker it uses as a command of its own. cachyos-pi-scan only reads
# text: nothing in the package is sourced or run. Its exit status is the
# verdict:
#
#   0  nothing flagged, or notes only
#   1  warnings: things worth a look that legitimate packages also do
#   2  dangerous patterns, such as downloading a script and running it
#   3  the package could not be read
#
# An unattended updater cannot stop and ask, so the verdict decides: a
# dangerous package is held back and reported, warnings are shown and the build
# goes ahead. A clean result is a reading aid, not a guarantee, and the scanner
# says so itself.

AUR_SCAN_BIN="cachyos-pi-scan"

# Print "on", "off" (ENABLE_AUR_SCAN=false) or "missing" (not installed).
aur_scan_state() {
    if [[ "${ENABLE_AUR_SCAN:-true}" != "true" ]]; then
        echo "off"
    elif command -v "$AUR_SCAN_BIN" &>/dev/null; then
        echo "on"
    else
        echo "missing"
    fi
}

# One dim line under the AUR header saying whether updates are reviewed.
aur_scan_status_line() {
    case "$(aur_scan_state)" in
        on)      echo -e "${DIM}  · PKGBUILDs are reviewed with cachyos-pi-scan before building${RESET}" ;;
        off)     echo -e "${DIM}  · PKGBUILD review disabled (ENABLE_AUR_SCAN=false)${RESET}" ;;
        missing) echo -e "${DIM}  · cachyos-pi-scan not found: AUR updates are not reviewed${RESET}" ;;
    esac
}

# Check whether a package is listed in AUR_SCAN_TRUST (space-separated): it is
# still reviewed and its findings shown, but a dangerous verdict does not hold
# it back.
aur_scan_trusted() {
    local pkg="$1" item
    for item in ${AUR_SCAN_TRUST:-}; do
        [[ "$pkg" == "$item" ]] && return 0
    done
    return 1
}

aur_scan_log_root() {
    local dir="${LOG_DIR:-$HOME/logs/updatelite}/scan"
    mkdir -p "$dir"
    printf '%s\n' "$dir"
}

# Read cachyos-pi-scan --json on stdin and print one "severity<TAB>title" line
# per finding.
#
# The scanner prints indented JSON with every key on its own line and every
# brace of the findings array alone on its line. Only those structural lines
# open and close a finding: an excerpt is a line of shell, and braces in it
# ("build(){ ... }") must not. awk rather than jq keeps updateLITE free of a new
# dependency.
aur_scan_findings() {
    awk '
        function value(line) {
            sub(/^[^:]*:[[:space:]]*"/, "", line)
            sub(/"[[:space:]]*,?[[:space:]]*$/, "", line)
            gsub(/\\"/, "\"", line)
            return line
        }
        !infind && /^[[:space:]]*"findings"[[:space:]]*:/ { infind = 1; next }
        infind && /^[[:space:]]*\],?[[:space:]]*$/       { infind = 0; next }
        infind && /^[[:space:]]*\{[[:space:]]*$/          { sev = ""; title = ""; next }
        infind && /^[[:space:]]*\},?[[:space:]]*$/        { if (sev != "") print sev "\t" title; next }
        infind && /^[[:space:]]*"severity"[[:space:]]*:/  { sev = value($0); next }
        infind && /^[[:space:]]*"title"[[:space:]]*:/     { title = value($0); next }
    '
}

# Run the scanner on the checkout in $1 and return its verdict, 3 also when it
# exits abnormally. $2 names the package in the report file. Leaves behind:
#   AUR_SCAN_SUMMARY  distinct titles of the dangerous findings, or of the
#                     warnings when nothing is dangerous, joined by "; "
#   AUR_SCAN_COUNT    how many findings that summary stands for
#   AUR_SCAN_REPORT   the full JSON report, kept under $LOG_DIR/scan whenever
#                     something was flagged
AUR_SCAN_SUMMARY=""
AUR_SCAN_COUNT=0
AUR_SCAN_REPORT=""
aur_scan_dir() {
    local dir="$1" name="$2" json="" rc=0 want findings
    AUR_SCAN_SUMMARY=""
    AUR_SCAN_COUNT=0
    AUR_SCAN_REPORT=""

    json=$("$AUR_SCAN_BIN" --json "$dir" 2>/dev/null) || rc=$?
    case "$rc" in
        0|1|2|3) ;;
        *) rc=3 ;;
    esac

    if [[ $rc -eq 3 ]]; then
        AUR_SCAN_SUMMARY="the scanner could not read it"
        return 3
    fi

    if [[ $rc -eq 1 || $rc -eq 2 ]]; then
        AUR_SCAN_REPORT="$(aur_scan_log_root)/${name}-$(date +%Y%m%d-%H%M%S).json"
        printf '%s\n' "$json" > "$AUR_SCAN_REPORT"

        want="warning"
        if [[ $rc -eq 2 ]]; then
            want="danger"
        fi
        findings=$(aur_scan_findings <<< "$json" | awk -F'\t' -v s="$want" '$1 == s')
        if [[ -n "$findings" ]]; then
            AUR_SCAN_COUNT=$(wc -l <<< "$findings")
            AUR_SCAN_SUMMARY=$(awk -F'\t' '!seen[$2]++ { printf "%s%s", (n++ ? "; " : ""), $2 }' <<< "$findings")
        fi
    fi

    return $rc
}

# Review one pending package.
#
# Fetches its AUR repository into the same checkout the makepkg fallback builds
# from and scans it (aur_scan_dir). A repository that cannot be fetched, or
# that turns out to build something else, returns 3 with the reason in
# AUR_SCAN_SUMMARY. AUR_SCAN_DIR is the checkout that was reviewed.
AUR_SCAN_DIR=""
aur_scan_package() {
    local pkg="$1" fetch_log msg="" rc=0
    AUR_SCAN_SUMMARY=""
    AUR_SCAN_COUNT=0
    AUR_SCAN_REPORT=""
    AUR_SCAN_DIR=""

    # git's output goes to the log, which is only kept while fetching; what
    # aur_fetch_repo prints itself is the reason a repository was refused.
    fetch_log=$(mktemp)
    msg=$(aur_fetch_repo "$pkg" "$fetch_log") || rc=$?
    rm -f "$fetch_log"
    if [[ $rc -ne 0 ]]; then
        AUR_SCAN_SUMMARY="${msg:-could not fetch its AUR repository}"
        return 3
    fi

    AUR_SCAN_DIR="$(aur_repo_dir "$pkg")"
    aur_scan_dir "$AUR_SCAN_DIR" "$pkg"
}

# ---------------------------------------------------------------------------
# Warnings already seen
#
# The review reads the whole PKGBUILD, not what changed, so a package that
# legitimately does something worth a warning raises it on every release.
# Listing the same titles each time teaches the eye to skip them, so a warning
# is spelled out when it is new and summarised once it has been seen.
# ---------------------------------------------------------------------------

aur_scan_seen_file() {
    printf '%s\n' "${XDG_CACHE_HOME:-$HOME/.cache}/updatelite/scan-warnings"
}

# Succeed when the last review of $1 raised exactly the warnings in $2.
aur_scan_warnings_seen() {
    local pkg="$1" summary="$2" file
    file="$(aur_scan_seen_file)"
    [[ -f "$file" ]] || return 1
    awk -F'\t' -v p="$pkg" -v s="$summary" '$1 == p && $2 == s { found = 1 } END { exit !found }' "$file"
}

aur_scan_remember_warnings() {
    local pkg="$1" summary="$2" file tmp
    file="$(aur_scan_seen_file)"
    tmp="${file}.tmp"
    if [[ -z "$summary" && ! -f "$file" ]]; then
        return 0
    fi
    mkdir -p "$(dirname "$file")"
    touch "$file"
    awk -F'\t' -v p="$pkg" '$1 != p' "$file" > "$tmp" || true
    if [[ -n "$summary" ]]; then
        printf '%s\t%s\n' "$pkg" "$summary" >> "$tmp"
    fi
    mv -f "$tmp" "$file"
}

# ---------------------------------------------------------------------------
# The build-time gate
#
# The review runs on updateLITE's own checkout, and paru then fetches the
# repository again to build it. Whatever reaches the AUR in between, and any
# AUR dependency paru pulls in that was never pending here, would be built
# unreviewed. So paru is given a makepkg that checks first: paru runs makepkg
# in the checkout it is about to build, before anything from the PKGBUILD has
# run, and the wrapper hands over to the real makepkg only for the exact commit
# the review approved, or after reviewing what is there now with the same rules.
# The makepkg fallback builds through the same check.
# ---------------------------------------------------------------------------

AUR_SCAN_LIB="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/aurscan.sh"

# Per-run state: a directory holding the wrapper and three lists, one file per
# package base. approved/ is what the review let through, passed/ what the gate
# reviewed and let through itself, held/ what it stopped, with the reason.
# Empty when there is no review, and then nothing is gated.
AUR_GATE_DIR=""
AUR_GATE_ARGS=()

aur_gate_open() {
    local makepkg_bin scan_bin

    AUR_GATE_DIR=""
    AUR_GATE_ARGS=()
    if [[ "$(aur_scan_state)" != "on" ]]; then
        return 0
    fi
    makepkg_bin=$(command -v makepkg) || return 0
    scan_bin=$(command -v "$AUR_SCAN_BIN") || return 0

    AUR_GATE_DIR=$(mktemp -d "${TMPDIR:-/tmp}/updatelite-gate.XXXXXX") || { AUR_GATE_DIR=""; return 0; }
    mkdir -p "$AUR_GATE_DIR/approved" "$AUR_GATE_DIR/passed" "$AUR_GATE_DIR/held"

    {
        echo '#!/usr/bin/env bash'
        echo '# updateLITE: review what paru is about to build, then run makepkg'
        printf 'source %q\n' "$AUR_SCAN_LIB"
        printf 'AUR_GATE_DIR=%q\n' "$AUR_GATE_DIR"
        printf 'AUR_SCAN_BIN=%q\n' "$scan_bin"
        printf 'AUR_SCAN_TRUST=%q\n' "${AUR_SCAN_TRUST:-}"
        printf 'LOG_DIR=%q\n' "${LOG_DIR:-$HOME/logs/updatelite}"
        # shellcheck disable=SC2016  # written for the wrapper to expand
        echo 'aur_gate_check "$PWD" || exit 1'
        printf 'exec %q "$@"\n' "$makepkg_bin"
    } > "$AUR_GATE_DIR/makepkg"
    chmod +x "$AUR_GATE_DIR/makepkg"

    AUR_GATE_ARGS=(--makepkg "$AUR_GATE_DIR/makepkg")
}

aur_gate_close() {
    if [[ -n "$AUR_GATE_DIR" ]]; then
        rm -rf "$AUR_GATE_DIR"
    fi
    AUR_GATE_DIR=""
    AUR_GATE_ARGS=()
}

# Record that the review let the checkout in $1 through.
aur_gate_approve() {
    local dir="$1" head
    if [[ -z "$AUR_GATE_DIR" || -z "$dir" ]]; then
        return 0
    fi
    head=$(git -C "$dir" rev-parse HEAD 2>/dev/null) || return 0
    printf '%s\n' "$head" > "$AUR_GATE_DIR/approved/$(basename "$dir")"
}

# Trust is given by package name; a checkout is trusted when its base or any
# package it builds is.
aur_gate_trusted() {
    local dir="$1" name
    aur_scan_trusted "$(basename "$dir")" && return 0
    while IFS= read -r name; do
        aur_scan_trusted "$name" && return 0
    done < <(awk -F' = ' '/^pkgname = / { print $2 }' "$dir/.SRCINFO" 2>/dev/null)
    return 1
}

# Decide whether the checkout in $1 may be built. A clean checkout of a commit
# that was approved or already passed goes straight through; anything else is
# reviewed now, and a dangerous verdict on an untrusted package stops it, with
# the reason left in held/. A checkout the scanner cannot read is built, as
# everywhere else.
aur_gate_check() {
    local dir="$1" base head="" list rc=0
    if [[ -z "$AUR_GATE_DIR" ]]; then
        return 0
    fi
    base=$(basename "$dir")

    if head=$(git -C "$dir" rev-parse HEAD 2>/dev/null) && git -C "$dir" diff --quiet HEAD 2>/dev/null; then
        for list in approved passed; do
            if [[ -f "$AUR_GATE_DIR/$list/$base" && "$(< "$AUR_GATE_DIR/$list/$base")" == "$head" ]]; then
                return 0
            fi
        done
    else
        # Not a clean checkout of a commit: never remembered as passed
        head=""
    fi

    aur_scan_dir "$dir" "$base" || rc=$?
    if [[ $rc -eq 2 ]] && ! aur_gate_trusted "$dir"; then
        printf '%s\n' "${AUR_SCAN_SUMMARY:-dangerous pattern}" > "$AUR_GATE_DIR/held/$base"
        echo "==> ERROR: updateLITE held back ${base}: the PKGBUILD review found: ${AUR_SCAN_SUMMARY:-a dangerous pattern}" >&2
        if [[ -n "$AUR_SCAN_REPORT" ]]; then
            echo "    report: ${AUR_SCAN_REPORT}" >&2
        fi
        return 1
    fi

    if [[ -n "$head" ]]; then
        printf '%s\n' "$head" > "$AUR_GATE_DIR/passed/$base"
    fi
    return 0
}

# Print why the gate stopped the base package $1 is built from, if it did.
aur_gate_held_reason() {
    local file
    if [[ -z "$AUR_GATE_DIR" ]]; then
        return 1
    fi
    file="$AUR_GATE_DIR/held/$(aur_pkgbase "$1")"
    [[ -f "$file" ]] && cat "$file"
}

aur_gate_forget() {
    if [[ -n "$AUR_GATE_DIR" ]]; then
        rm -f "$AUR_GATE_DIR/held/$(aur_pkgbase "$1")"
    fi
}
