#!/usr/bin/env bash
#
# updatelite installer
#

set -euo pipefail

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[0;33m'
CYAN='\033[0;36m'
BOLD='\033[1m'
RESET='\033[0m'

# Installation paths
INSTALL_BIN="$HOME/.local/bin"
INSTALL_LIB="$HOME/.local/share/updatelite/lib"
CONFIG_DIR="$HOME/.config/updatelite"

# Script directory
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

print_header() {
    echo -e "\n${BOLD}${CYAN}═══════════════════════════════════════════════════════${RESET}"
    echo -e "${BOLD}     updateLITE Arch Edition installer${RESET}"
    echo -e "${BOLD}${CYAN}═══════════════════════════════════════════════════════${RESET}\n"
}

print_success() {
    echo -e "${GREEN}[OK]${RESET} $1"
}

print_error() {
    echo -e "${RED}[ERROR]${RESET} $1" >&2
}

print_warning() {
    echo -e "${YELLOW}[WARN]${RESET} $1"
}

print_info() {
    echo -e "${CYAN}[INFO]${RESET} $1"
}

# Check requirements
check_requirements() {
    print_info "Checking requirements..."

    # Check bash version
    if [[ "${BASH_VERSION%%.*}" -lt 4 ]]; then
        print_error "Bash 4.0+ required (found: $BASH_VERSION)"
        exit 1
    fi
    print_success "Bash version: $BASH_VERSION"

    # Check if Arch-based
    if [[ ! -f /etc/arch-release ]] && [[ ! -f /etc/cachyos-release ]]; then
        print_error "This script requires Arch Linux"
        exit 1
    fi
    print_success "Distribution: $(cat /etc/os-release | grep '^NAME=' | cut -d= -f2 | tr -d '\"')"

    # Check pacman
    if ! command -v pacman &>/dev/null; then
        print_error "pacman not found"
        exit 1
    fi
    print_success "pacman found"

    # Check sudo
    if ! command -v sudo &>/dev/null; then
        print_error "sudo not found"
        exit 1
    fi
    print_success "sudo found"
}

# Make sure paru is installed: it builds the AUR updates, as it does for the
# CachyOS Package Installer.
#
# CachyOS and Chaotic-AUR carry paru in a repository. Plain Arch does not, so
# there it is built from paru-bin in the AUR with makepkg, the standard way to
# bootstrap an AUR helper. Failing here does not stop the installation:
# updateLITE runs without paru and says that it skips the AUR.
have_command() {
    command -v "$1" &>/dev/null
}

ensure_paru() {
    if have_command paru; then
        print_success "paru found"
        return 0
    fi

    if pacman -Si paru &>/dev/null; then
        print_info "Installing paru from the repositories..."
        if sudo pacman -S --needed --noconfirm paru; then
            print_success "paru installed"
            return 0
        fi
    else
        print_info "paru is not in your repositories: building paru-bin from the AUR..."
        local build_dir
        build_dir=$(mktemp -d)
        if sudo pacman -S --needed --noconfirm base-devel git \
            && git clone --depth 1 https://aur.archlinux.org/paru-bin.git "$build_dir/paru-bin" \
            && (cd "$build_dir/paru-bin" && makepkg -si --noconfirm); then
            rm -rf "$build_dir"
            print_success "paru installed"
            return 0
        fi
        rm -rf "$build_dir"
    fi

    print_warning "Could not install paru: AUR updates are skipped until it is installed"
}

# Install dependencies
install_deps() {
    print_info "Checking dependencies..."

    ensure_paru

    local to_install=()

    # pacman-contrib provides checkupdates, which the dry run uses
    if ! have_command checkupdates; then
        to_install+=("pacman-contrib")
    fi

    if [[ ${#to_install[@]} -gt 0 ]]; then
        print_info "Installing: ${to_install[*]}"
        sudo pacman -S --noconfirm "${to_install[@]}"
        print_success "Dependencies installed"
    else
        print_success "All dependencies satisfied"
    fi

    # The PKGBUILD review uses cachyos-pi-scan from the CachyOS Package
    # Installer. It is a graphical app with its own dependencies, so it is
    # recommended rather than installed.
    if ! have_command cachyos-pi-scan && pacman -Si cachyos-packageinstaller &>/dev/null; then
        print_info "Optional: install the CachyOS Package Installer to review AUR PKGBUILDs before they are built:"
        print_info "  sudo pacman -S cachyos-packageinstaller"
    fi
}

# Install files
install_files() {
    print_info "Installing updatelite..."

    # Create directories
    mkdir -p "$INSTALL_BIN"
    mkdir -p "$INSTALL_LIB"
    mkdir -p "$CONFIG_DIR"

    # Copy main script
    cp "$SCRIPT_DIR/updatelite" "$INSTALL_BIN/updatelite"
    chmod +x "$INSTALL_BIN/updatelite"
    print_success "Installed: $INSTALL_BIN/updatelite"

    # Copy library files
    cp "$SCRIPT_DIR/lib/"*.sh "$INSTALL_LIB/"
    print_success "Installed: $INSTALL_LIB/"

    # Copy shell integration files
    local install_shell="$HOME/.local/share/updatelite/shell-integration"
    mkdir -p "$install_shell"
    cp "$SCRIPT_DIR/shell-integration/"* "$install_shell/"
    print_success "Installed: $install_shell/"

    # Copy example config if no config exists
    if [[ ! -f "$CONFIG_DIR/config" ]]; then
        if [[ -f "$SCRIPT_DIR/config/updatelite.conf.example" ]]; then
            cp "$SCRIPT_DIR/config/updatelite.conf.example" "$CONFIG_DIR/config"
            print_success "Created: $CONFIG_DIR/config"
        fi
    else
        print_warning "Config exists, not overwriting: $CONFIG_DIR/config"
    fi
}

# Detect the user's shell: the login shell in the user database, which is the
# one the user chose. $SHELL is only the fallback: nested sessions, terminal
# emulators and tool sandboxes leave it naming another shell, and trusting it
# first set up zsh for a fish user.
detect_shell() {
    local shell_path=""

    shell_path=$(getent passwd "$(id -un)" 2>/dev/null | cut -d: -f7) || shell_path=""
    if [[ -z "$shell_path" ]]; then
        shell_path="${SHELL:-}"
    fi

    basename "${shell_path:-sh}"
}

# Setup shell integration
setup_shell() {
    local current_shell
    current_shell=$(detect_shell)

    print_info "Detected shell: $current_shell"

    # Check if ~/.local/bin is in PATH
    if [[ ":$PATH:" != *":$INSTALL_BIN:"* ]]; then
        print_warning "$INSTALL_BIN is not in PATH"

        case "$current_shell" in
            fish)
                print_info "Add to ~/.config/fish/config.fish:"
                echo -e "  ${CYAN}fish_add_path $INSTALL_BIN${RESET}"
                ;;
            zsh)
                print_info "Add to ~/.zshrc:"
                echo -e "  ${CYAN}export PATH=\"\$HOME/.local/bin:\$PATH\"${RESET}"
                ;;
            bash)
                print_info "Add to ~/.bashrc:"
                echo -e "  ${CYAN}export PATH=\"\$HOME/.local/bin:\$PATH\"${RESET}"
                ;;
        esac
    else
        print_success "$INSTALL_BIN is in PATH"
    fi

    # Setup shell-specific integration
    local install_shell="$HOME/.local/share/updatelite/shell-integration"
    local fish_conf="$HOME/.config/fish/conf.d"

    # A fish integration installed earlier is kept current whatever the
    # detected shell, so an upgrade never leaves stale completions behind
    if [[ "$current_shell" != "fish" && -f "$fish_conf/updatelite.fish" \
        && -f "$install_shell/updatelite.fish" ]]; then
        cp "$install_shell/updatelite.fish" "$fish_conf/"
        print_success "Fish integration updated"
    fi

    case "$current_shell" in
        fish)
            if [[ -f "$install_shell/updatelite.fish" ]]; then
                mkdir -p "$fish_conf"
                cp "$install_shell/updatelite.fish" "$fish_conf/"
                print_success "Fish integration installed"
            fi
            ;;
        zsh)
            if [[ -f "$install_shell/updatelite.zsh" ]]; then
                print_info "To enable zsh integration, add to ~/.zshrc:"
                echo -e "  ${CYAN}source $install_shell/updatelite.zsh${RESET}"
            fi
            ;;
        bash)
            if [[ -f "$install_shell/updatelite.bash" ]]; then
                print_info "To enable bash integration, add to ~/.bashrc:"
                echo -e "  ${CYAN}source $install_shell/updatelite.bash${RESET}"
            fi
            ;;
    esac
}

# Verify installation
verify_install() {
    print_info "Verifying installation..."

    if [[ -x "$INSTALL_BIN/updatelite" ]]; then
        print_success "updatelite is installed and executable"

        # Try to run version check. Capture the full output and take the
        # first line in-shell: piping to head -1 makes updatelite die with
        # SIGPIPE, which pipefail+errexit turns into a silent installer abort.
        local version=""
        version=$("$INSTALL_BIN/updatelite" --version 2>/dev/null) || version=""
        if [[ -n "$version" ]]; then
            print_success "Version: ${version%%$'\n'*}"
        fi
    else
        print_error "Installation verification failed"
        exit 1
    fi
}

# Main
main() {
    print_header

    check_requirements
    echo ""

    install_deps
    echo ""

    install_files
    echo ""

    setup_shell
    echo ""

    verify_install
    echo ""

    echo -e "${GREEN}${BOLD}Installation complete!${RESET}"
    echo ""
    echo "Usage:"
    echo -e "  ${CYAN}updatelite${RESET}           Run system maintenance"
    echo -e "  ${CYAN}updatelite --help${RESET}    Show all options"
    echo ""
}

# Run only when executed, so the tests can source the functions
if [[ "${BASH_SOURCE[0]}" == "$0" ]]; then
    main "$@"
fi
