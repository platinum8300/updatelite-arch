#!/usr/bin/env bash
# aur.sh - AUR helper module (matches original visual style)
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

# Update AUR packages
#
# Orchestrator: checks that paru is there, prints the shared section chrome and
# hands over to the paru backend, which populates the shared tracking globals
# (AUR_PACKAGES, UPDATES_AUR, UPDATES_AUR_FAILED) the summary renders.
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

    echo -e "${MAGENTA}  → Checking and updating AUR packages...${RESET}"
    echo ""

    local backend_rc=0
    update_aur_paru "$helper" || backend_rc=$?

    echo ""
    if [[ $backend_rc -ne 0 ]]; then
        echo -e "${YELLOW}  ! AUR process completed with errors${RESET}"
    else
        echo -e "${GREEN}  ✓ AUR process completed${RESET}"
    fi

    end_section
}

# AUR backend for paru
update_aur_paru() {
    local helper="$1"

    # Check for pending AUR packages (|| true to prevent exit on no updates)
    local aur_pending
    aur_pending=$("$helper" -Qua 2>/dev/null || true)

    if [[ -z "$aur_pending" ]]; then
        echo -e "${GREEN}  ✓ All AUR packages are up to date${RESET}"
        return 0
    fi

    echo -e "${CYAN}  Packages available for update:${RESET}"
    local pending_list=() skipped=() pkg
    while IFS= read -r line; do
        pkg="${line%% *}"
        if aur_should_skip "$pkg"; then
            echo -e "    ${DIM}· $line (skipped)${RESET}"
            skipped+=("$pkg")
        else
            echo "    • $line"
            pending_list+=("$line")
        fi
    done <<< "$aur_pending"
    echo ""

    if [[ ${#pending_list[@]} -eq 0 ]]; then
        echo -e "${DIM}  · All pending packages are listed in AUR_SKIP_PACKAGES${RESET}"
        return 0
    fi

    local ignore_flag=""
    if [[ ${#skipped[@]} -gt 0 ]]; then
        ignore_flag="--ignore=$(IFS=,; echo "${skipped[*]}")"
    fi

    # Remove partial downloads from paru clone cache before attempting update
    find ~/.cache/paru/clone/ -name "*.part" -type f -delete 2>/dev/null || true

    # Attempt 1: bulk update
    local paru_exit=0
    "$helper" -Syu --noconfirm --color always $ignore_flag || paru_exit=$?

    # Attempt 2: retry without tests if failed
    if [[ $paru_exit -ne 0 ]]; then
        echo -e "${YELLOW}  ! Retrying without test verification...${RESET}"
        paru_exit=0
        "$helper" -Syu --noconfirm --skipreview --color always $ignore_flag || paru_exit=$?

        # Attempt 3: update individually if still failing
        if [[ $paru_exit -ne 0 ]]; then
            local remaining_pkgs
            remaining_pkgs=$("$helper" -Qua 2>/dev/null | cut -d' ' -f1 || true)
            if [[ -n "$remaining_pkgs" && ${#skipped[@]} -gt 0 ]]; then
                remaining_pkgs=$(grep -vxF -f <(printf '%s\n' "${skipped[@]}") <<< "$remaining_pkgs" || true)
            fi

            if [[ -n "$remaining_pkgs" ]]; then
                local count
                count=$(echo "$remaining_pkgs" | wc -l)
                echo -e "${CYAN}  Updating ${count} packages individually...${RESET}"

                while IFS= read -r pkg; do
                    if "$helper" -S --noconfirm --skipreview "$pkg" &>/dev/null; then
                        echo -e "${GREEN}    ✓ ${pkg}${RESET}"
                    else
                        echo -e "${YELLOW}    ✗ ${pkg}${RESET}"
                    fi
                done <<< "$remaining_pkgs"
            fi
        fi
    fi

    # Determine results by comparing before/after state
    local still_pending_pkgs
    still_pending_pkgs=$("$helper" -Qua 2>/dev/null | awk '{print $1}' || true)

    for entry in "${pending_list[@]}"; do
        local pkg="${entry%% *}"
        if [[ -z "$still_pending_pkgs" ]] || ! grep -qx "$pkg" <<< "$still_pending_pkgs"; then
            AUR_PACKAGES+=("$entry")
            ((UPDATES_AUR++)) || true
        else
            ((UPDATES_AUR_FAILED++)) || true
        fi
    done
}

# Rebuild and reinstall one package with paru, for the escalation in
# aurbuild.sh. --nocheck and --skipreview keep a failing check() or an unread
# PKGBUILD diff from being what stops an unattended update.
aur_helper_rebuild() {
    local helper="$1" pkg="$2"

    "$helper" -S --noconfirm --skipreview --nocheck "$pkg"
}

# List foreign (AUR) packages
list_aur_packages() {
    pacman -Qm
}
