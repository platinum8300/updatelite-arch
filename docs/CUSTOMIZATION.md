# Settings

They live in `~/.config/updatelite/config.toml`. `updatelite --create-config` writes the file with
every setting and its default. What is missing keeps its default, a name that does not exist is
reported, and a file that cannot be read stops updateLITE before it touches anything.

## `[modules]`

`pacman`, `aur`, `flatpak`, `firmware`, `cleanup` and `news` turn each part on or off. A part whose
program is not installed does not show up.

Firmware that is written while the computer starts, such as the BIOS, is listed but never ticked by
itself: `Space` ticks it.

## `[pacman]`

| Setting | Default | |
|---|---|---|
| `critical` | kernel, systemd, glibc… | Packages that call for a restart when they change. A conflict over one of them is always asked about |
| `accept_renames` | `true` | Accept a conflict by itself when it is only a change of name: the new package declares that it replaces *and* provides the old one |
| `prefer_repos` | `false` | When a package came from the AUR and the repositories have it too, change it for theirs, even if it is older or has another name, such as `rustdesk-bin` for `rustdesk`. `chaotic-aur` counts as the AUR |
| `dep_mismatch_holds` | `[]` | `"package:dependency"` pairs: hold the package back while it pins another version of the dependency |
| `rank_mirrors` | `true` | On CachyOS, rank the mirrors first when the list is old |
| `mirrors_max_days` | `10` | How old is old |

With `prefer_repos`, the preview says which package takes the place of which. Two names are taken for
the same program only when one of the packages declares it. Each change is a transaction of its own:
if one fails, the package stays as it was and the rest goes on.

Unticking a repository package in the preview is possible, but Arch does not support updating only
some of them, and the preview says so.

## `[aur]`

| Setting | Default | |
|---|---|---|
| `skip` | `[]` | Never updated |
| `keep` | `[]` | These stay from the AUR even with `prefer_repos` |
| `review` | `true` | Review every PKGBUILD with `cachyos-pi-scan` before building it |
| `trust` | `[]` | Reviewed, but never held back |

The review only reads text: nothing of the package runs.

| Verdict | What happens |
|---|---|
| Nothing, or notes | It is built |
| Warnings | It is built, and the new warnings are shown next to it |
| Dangerous | It is held back, with the reason. The only way past is `trust` |
| Could not be read | It is reviewed again when it is built |

paru fetches each package again to build it, so updateLITE gives it a `makepkg` that checks first.
The reviewed commit is built straight away. Anything else, such as a package that changed in the
meantime or an AUR dependency nobody had seen, is reviewed right there. The full reports are in
`~/.local/state/updatelite/logs/scan/`. A clean review helps, but it is not a guarantee.

A package that does not build is remembered with its version and compiler, and is not tried again
until either changes or a week goes by. A dropped connection is not remembered. To try right away,
tick it in the preview or use `--retry-failed`.

## `[cleanup]`

| Setting | Default | |
|---|---|---|
| `orphans` | `true` | Remove the orphans shown in the preview, which include what only they need. The ones that turn up during the update wait for the next run |
| `keep_orphans` | `[]` | Orphans that are never offered |
| `cache`, `cache_versions` | `true`, `2` | Versions of each installed package kept in pacman's cache. Nothing is kept of the others |
| `journal`, `journal_days` | `true`, `7` | Days of system journal kept |
| `user_caches` | `true` | The four below, all at once |
| `pip`, `uv` | `true` | Only above `user_cache_min_mb` (500) |
| `aur_builds`, `thumbnails` | `true` | Only what has not been used for `user_cache_days` (30) |

## `[interface]`

| Setting | Default | |
|---|---|---|
| `language` | `"auto"` | `"en"`, `"es"`, or whatever the system speaks |
| `countdown` | `5` | Seconds before it starts by itself. `0` waits for Enter |
| `animation` | `true` | `false` leaves the screen still |
| `phrases` | `true` | The phrase of the day |
| `color` | `true` | `NO_COLOR` turns it off too |

`DIFFPROG` or `SUDO_EDITOR` choose the editor that compares `.pacnew` files.

## From the version in Bash

The first time, `~/.config/updatelite/config` is copied to `config.toml`. The old file is left as it
was and is no longer read. The Docker part is gone. A setting of the old file in the environment
still wins for one run: `ENABLE_AUR=false updatelite`.

## In a timer

`~/.config/systemd/user/updatelite.service`:

```ini
[Unit]
Description=updateLITE

[Service]
Type=oneshot
ExecStart=%h/.local/bin/updatelite
```

`~/.config/systemd/user/updatelite.timer`:

```ini
[Unit]
Description=updateLITE every week

[Timer]
OnCalendar=weekly
Persistent=true

[Install]
WantedBy=timers.target
```

```bash
systemctl --user enable --now updatelite.timer
```

Nobody can type a password there, so sudo has to work without one. Without it the run ends with 2
before starting. A real conflict is answered with a no.
