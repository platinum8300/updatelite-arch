#!/usr/bin/env bash
#
# Installs updateLITE in ~/.local/bin, with the completions of fish, bash and zsh.
#
# The binary comes from the GitHub release of this version, checked against its SHA-256. When there
# is none for it, it is built here with cargo. Run it again to update.
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

REPO=https://github.com/platinum8300/updatelite-arch
ASSET=updatelite-x86_64-linux
BIN=$HOME/.local/bin
DATA=${XDG_DATA_HOME:-$HOME/.local/share}
CONFIG=${XDG_CONFIG_HOME:-$HOME/.config}

if [[ -t 1 && -z ${NO_COLOR:-} ]]; then
    cyan=$'\e[38;2;0;255;255m' pink=$'\e[38;2;255;46;139m' purple=$'\e[38;2;181;143;255m' off=$'\e[0m'
else
    cyan='' pink='' purple='' off=''
fi

# t ENGLISH SPANISH: the one for the language of the system
t() {
    case ${LC_ALL:-${LC_MESSAGES:-${LANG:-}}} in
        es*) printf '%s' "$2" ;;
        *) printf '%s' "$1" ;;
    esac
}
good() { echo "${cyan}●${off} $(t "$@")"; }
note() { echo "${purple}●${off} $(t "$@")"; }
bad() { echo "${pink}●${off} $(t "$@")" >&2; }

usage() {
    t "Usage: ./install.sh [--build] [--no-deps]

  --build    build it here instead of downloading it
  --no-deps  do not install paru or pacman-contrib" \
        "Uso: ./install.sh [--build] [--no-deps]

  --build    compilarlo aquí en lugar de descargarlo
  --no-deps  no instalar paru ni pacman-contrib"
    echo
}

have() { command -v "$1" > /dev/null 2>&1; }

version() { sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1; }

# paru builds the AUR updates. CachyOS and Chaotic-AUR carry it in a repository. Plain Arch does
# not, and there paru-bin is built with makepkg. Failing here stops nothing: updateLITE says that it
# leaves the AUR out.
install_paru() {
    if pacman -Si paru > /dev/null 2>&1; then
        sudo pacman -S --needed --noconfirm paru
        return
    fi
    local dir
    dir=$(mktemp -d)
    # shellcheck disable=SC2064 # the folder of now, not the one of then
    trap "rm -rf '$dir'" RETURN
    sudo pacman -S --needed --noconfirm base-devel git \
        && git clone --depth 1 https://aur.archlinux.org/paru-bin.git "$dir/paru-bin" \
        && (cd "$dir/paru-bin" && makepkg -si --noconfirm)
}

install_deps() {
    if ! have paru; then
        note "Installing paru, for the AUR" "Instalando paru, para el AUR"
        install_paru || bad "paru could not be installed: the AUR will be left out until it is" \
            "No se ha podido instalar paru: el AUR se quedará fuera hasta que esté"
    fi
    if ! have checkupdates; then
        note "Installing pacman-contrib, to look for updates without touching the system" \
            "Instalando pacman-contrib, para buscar actualizaciones sin tocar el sistema"
        sudo pacman -S --needed --noconfirm pacman-contrib || bad "pacman-contrib could not be installed" \
            "No se ha podido instalar pacman-contrib"
    fi
    if ! have cachyos-pi-scan && pacman -Si cachyos-packageinstaller > /dev/null 2>&1; then
        note "To review AUR packages before building them: sudo pacman -S cachyos-packageinstaller" \
            "Para revisar los paquetes del AUR antes de compilarlos: sudo pacman -S cachyos-packageinstaller"
    fi
}

# Leaves the binary of this version in $1. Fails when there is none, or when it is not whole.
download() {
    [[ $(uname -m) == x86_64 ]] && have curl && have sha256sum || return 1
    local from
    from=$REPO/releases/download/v$(version)
    curl -fsSL --max-time 120 -o "$1/$ASSET" "$from/$ASSET" 2> /dev/null || return 1
    curl -fsSL --max-time 30 -o "$1/$ASSET.sha256" "$from/$ASSET.sha256" 2> /dev/null || return 1
    if ! (cd "$1" && sha256sum --quiet --check "$ASSET.sha256") > /dev/null 2>&1; then
        bad "The download does not match its SHA-256, so it is not used" \
            "La descarga no coincide con su SHA-256, así que no se usa"
        return 1
    fi
    mv "$1/$ASSET" "$1/updatelite"
}

build() {
    if ! have cargo; then
        bad "Rust is missing: sudo pacman -S rust" "Falta Rust: sudo pacman -S rust"
        return 1
    fi
    export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-${XDG_CACHE_HOME:-$HOME/.cache}/cargo-target/updatelite}
    cargo build --release --locked
    cp "$CARGO_TARGET_DIR/release/updatelite" "$1/updatelite"
}

# The version in Bash stays at hand as updatelite-bash: its library is where it was. Its fish
# integration goes, because it is a function with the name of the command.
set_bash_version_aside() {
    if [[ -f $BIN/updatelite ]] && [[ $(head -c 2 "$BIN/updatelite") == '#!' ]]; then
        mv "$BIN/updatelite" "$BIN/updatelite-bash"
        note "The version in Bash is now updatelite-bash" "La versión en Bash ahora es updatelite-bash"
    fi
    local old=$CONFIG/fish/conf.d/updatelite.fish
    if [[ -f $old ]] && grep -q 'fish shell integration' "$old"; then
        rm "$old"
    fi
}

install_completions() {
    local to
    for to in "fish $DATA/fish/vendor_completions.d/updatelite.fish" "bash $DATA/bash-completion/completions/updatelite" \
        "zsh $DATA/zsh/site-functions/_updatelite"; do
        mkdir -p "$(dirname "${to#* }")"
        "$BIN/updatelite" completions "${to%% *}" > "${to#* }"
    done
}

main() {
    local build=false deps=true tmp
    for a; do
        case $a in
            --build) build=true ;;
            --no-deps) deps=false ;;
            -h | --help) usage; return ;;
            *) usage >&2; return 2 ;;
        esac
    done
    if ! have pacman; then
        bad "updateLITE is for Arch Linux and its relatives: there is no pacman here" \
            "updateLITE es para Arch Linux y sus derivadas: aquí no hay pacman"
        return 1
    fi
    if $deps; then install_deps; fi

    tmp=$(mktemp -d)
    # shellcheck disable=SC2064 # the folder of now, not the one of then
    trap "rm -rf '$tmp'" EXIT
    if $build || ! download "$tmp"; then
        note "Building updateLITE $(version): it takes a minute or two" \
            "Compilando updateLITE $(version): tarda un minuto o dos"
        build "$tmp"
    fi
    set_bash_version_aside
    install -Dm755 "$tmp/updatelite" "$BIN/updatelite"
    install_completions
    good "$("$BIN/updatelite" --version) installed in ~/.local/bin" "$("$BIN/updatelite" --version) instalado en ~/.local/bin"
    case :$PATH: in
        *":$BIN:"*) ;;
        *) bad "$BIN is not in your PATH: add it to type just updatelite" \
            "$BIN no está en tu PATH: añádelo para escribir solo updatelite" ;;
    esac
}

main "$@"
