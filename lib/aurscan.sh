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

# Review one pending package.
#
# Fetches its AUR repository into the same checkout the makepkg fallback builds
# from, runs the scanner on it and returns the scanner's verdict (3 also when
# the repository could not be fetched). Leaves behind:
#   AUR_SCAN_SUMMARY  distinct titles of the dangerous findings, or of the
#                     warnings when nothing is dangerous, joined by "; "
#   AUR_SCAN_COUNT    how many findings that summary stands for
#   AUR_SCAN_REPORT   the full JSON report, kept under $LOG_DIR/scan whenever
#                     something was flagged
AUR_SCAN_SUMMARY=""
AUR_SCAN_COUNT=0
AUR_SCAN_REPORT=""
aur_scan_package() {
    local pkg="$1" dir json="" rc=0 fetch_log want findings
    AUR_SCAN_SUMMARY=""
    AUR_SCAN_COUNT=0
    AUR_SCAN_REPORT=""

    fetch_log=$(mktemp)
    if ! aur_fetch_repo "$pkg" "$fetch_log" >> "$fetch_log" 2>&1; then
        rm -f "$fetch_log"
        AUR_SCAN_SUMMARY="could not fetch its AUR repository"
        return 3
    fi
    rm -f "$fetch_log"
    dir="$(aur_repo_dir "$pkg")"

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
        AUR_SCAN_REPORT="$(aur_scan_log_root)/${pkg}-$(date +%Y%m%d-%H%M%S).json"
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
