# Shared by the fake commands. $W is the folder of the fake system.
DB=$W/var/lib/pacman/local
echo "${0##*/} $*" >> "$W/calls"

ver() { # name: the installed version
    for d in "$DB/$1"-*/desc; do
        [ -f "$d" ] && [ "$(sed -n 2p "$d")" = "$1" ] && { sed -n 5p "$d"; return; }
    done
    return 1
}
drop() {
    for d in "$DB/$1"-*/desc; do
        [ -f "$d" ] && [ "$(sed -n 2p "$d")" = "$1" ] && rm -rf "${d%/desc}"
    done
    return 0
}
put() { # name version [base]
    drop "$1"
    mkdir -p "$DB/$1-$2"
    printf '%%NAME%%\n%s\n\n%%VERSION%%\n%s\n\n%%BASE%%\n%s\n\n%%DESC%%\nA test\n\n%%SIZE%%\n2048\n' "$1" "$2" "${3:-$1}" > "$DB/$1-$2/desc"
}
log() { echo "[2026-12-29T00:00:00+0100] [ALPM] $*" >> "$W/var/log/pacman.log"; }
move() { # name version [base]: installs or upgrades, and leaves it in the log
    old=$(ver "$1") && log "upgraded $1 ($old -> $2)" || log "installed $1 ($2)"
    put "$1" "$2" "$3"
}
listed() { # name list,of,names
    case ",$2," in *",$1,"*) return 0 ;; esac
    return 1
}
