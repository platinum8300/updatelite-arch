<p align="center">
  <img src="cover.png" alt="updateLITE" width="600">
</p>

# updateLITE

One command that updates and cleans **Arch Linux**, CachyOS and their relatives: repositories, AUR,
Flatpak and firmware. It checks everything at once, shows what it is going to do, and does it.

<p align="center">
  <img src="docs/screens/preview.png" alt="The preview, with its countdown" width="900">
</p>

## What it does

- **Preview first.** Every check runs at the same time. Then you see each package with its versions,
  and five seconds later it starts by itself. Any key stops the countdown, and you can untick
  whatever you want to leave out.
- **pacman's questions, answered with judgement.** Routine ones are accepted. A real conflict, a new
  signing key or a choice between providers opens a window. With nobody there, the answer is no, and
  the summary says so.
- **Failures stop what depends on them.** If pacman fails, the AUR, the orphans and the package cache
  are left alone. The summary gives the reason and what to do about it.
- **An AUR that is reviewed and keeps going.** Each PKGBUILD goes through `cachyos-pi-scan` before it
  is built, and only the commit that was reviewed is built. What paru cannot build is tried with
  makepkg, and with an older GCC when the compiler crashes.
- **The repositories first, if you like.** With `prefer_repos`, what came from the AUR gives way to
  the package of the repositories as soon as they have it.
- **Cleanup.** Orphans, which you see before they go, old versions in pacman's cache, the journal,
  and forgotten builds and thumbnails.
- **What is left to do.** Whether a restart is needed and why, services that failed, and `.pacnew`
  files, which you can compare and settle one by one.
- **Arch news.** Anything published since your last upgrade stops the countdown until you read it.
- **History.** Every run is kept, and `/` finds what pacman has ever done to a package.
- **Snapshots.** With snap-pac, the summary has the numbers from before and after, and the way back.

It speaks English or Spanish, whichever the system does.

| | |
|---|---|
| ![While it runs](docs/screens/running.png) | ![A real conflict](docs/screens/question.png) |

## Install

```bash
git clone https://github.com/platinum8300/updatelite-arch.git
cd updatelite-arch
./install.sh
```

It downloads the binary of the release and checks its SHA-256, which tells a broken download from a
whole one. If there is no binary for this version, or with `./install.sh --build`, it is built here
with cargo (`sudo pacman -S rust`). Everything goes to `~/.local`, completions for fish, bash and zsh
included.

Coming from the version in Bash, that one stays as `updatelite-bash` and your settings are copied to
the new file.

**Needed:** `sudo` and x86_64. **Worth having:**

| Package | For |
|---|---|
| `paru` | the AUR. `install.sh` installs it |
| `pacman-contrib` | looking for updates without touching the system, the cache and `.pacnew` files. `install.sh` installs it |
| `cachyos-packageinstaller` | reviewing the AUR: it brings `cachyos-pi-scan` |
| `flatpak`, `fwupd`, `snap-pac` | their own parts, which do not show up without them |

## Use

```
updatelite                 check, show, count down and update
updatelite --dry-run       only look
updatelite --now           no countdown
updatelite --plain         plain text, without the interface
updatelite --no-cleanup    do not remove orphans or clean caches
updatelite --no-services   do not look for services that failed
updatelite --retry-failed  try again the AUR packages that failed before
updatelite --create-config write the settings file
```

| Key | |
|---|---|
| `Enter` | start |
| `↑` `↓` `←` `→` | move, and change panel |
| `Space` `a` `p` | tick a package, all of them, the whole phase |
| `1` `2` `3` `4` | update, `.pacnew`, news, history |
| `l` | the whole log |
| `q` | quit. During an update, stop when the current phase ends |
| `?` | help |

pacman is never cut short: not by `q`, not by Ctrl+C, and not by closing the terminal.

Without a terminal, as in a pipe or a timer, it goes straight on and writes plain text. The exit code
is 0 when all went well, 1 when something failed and 2 when it could not start.

## Settings

`~/.config/updatelite/config.toml`, where every setting is optional.
[docs/CUSTOMIZATION.md](docs/CUSTOMIZATION.md) goes through them.

| Where | What |
|---|---|
| `~/.config/updatelite/` | settings |
| `~/.local/state/updatelite/` | history, and the log of each run for 30 days |
| `~/.cache/updatelite/` | AUR repositories under review and the memory of failed builds |

## Uninstall

```bash
./uninstall.sh
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

[GNU Affero General Public License v3.0](LICENSE).
