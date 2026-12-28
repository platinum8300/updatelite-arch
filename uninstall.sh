#!/usr/bin/env bash
#
# Removes updateLITE. The settings and the history are asked about.
set -euo pipefail

BIN=$HOME/.local/bin
DATA=${XDG_DATA_HOME:-$HOME/.local/share}
CONFIG=${XDG_CONFIG_HOME:-$HOME/.config}/updatelite
STATE=${XDG_STATE_HOME:-$HOME/.local/state}/updatelite
CACHE=${XDG_CACHE_HOME:-$HOME/.cache}/updatelite

# t ENGLISH SPANISH: the one for the language of the system
t() {
    case ${LC_ALL:-${LC_MESSAGES:-${LANG:-}}} in
        es*) printf '%s' "$2" ;;
        *) printf '%s' "$1" ;;
    esac
}

# A yes has to be typed. Without anybody to type it, it is a no.
ask() {
    local answer=
    read -r -p "$(t "$1" "$2") [$(t y/N s/N)] " answer || true
    [[ $answer == [yYsS]* ]]
}

ask "Remove updateLITE?" "¿Quitar updateLITE?" || exit 0
rm -f "$BIN/updatelite" "$DATA/fish/vendor_completions.d/updatelite.fish" \
    "$DATA/bash-completion/completions/updatelite" "$DATA/zsh/site-functions/_updatelite"
rm -rf "$CACHE"

if [[ -f $BIN/updatelite-bash ]] && ask "Remove the version in Bash too (updatelite-bash)?" "¿Quitar también la versión en Bash (updatelite-bash)?"; then
    rm -f "$BIN/updatelite-bash"
    rm -rf "$DATA/updatelite"
fi
if [[ -d $CONFIG ]] && ask "Remove your settings ($CONFIG)?" "¿Quitar tus ajustes ($CONFIG)?"; then
    rm -rf "$CONFIG"
fi
if [[ -d $STATE ]] && ask "Remove the history and the logs ($STATE)?" "¿Quitar el historial y los registros ($STATE)?"; then
    rm -rf "$STATE"
fi
t "updateLITE is gone" "updateLITE ya no está"
echo
