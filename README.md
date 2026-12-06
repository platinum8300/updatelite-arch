<p align="center">
  <img src="cover.png" alt="updateLITE Arch Edition" width="600">
</p>

# updateLITE Arch Edition

System maintenance tool for **Arch Linux**

A modular, user-friendly script that handles system updates, cleanup, and maintenance in one command.

## Features

- **Unified Updates**: Pacman, AUR (through paru, the build engine of the
  CachyOS Package Installer), Flatpak, and Docker
- **AUR that keeps going**: a package the helper cannot build is retried with
  `makepkg`, and once more on an older GCC if the compiler crashed. Whatever
  still cannot be built is remembered, so it is reported in one line instead of
  being rebuilt on every run, and retried by itself on a new version or compiler
  (a `-git` package after a week)
- **Reviewed AUR updates**: every AUR update's PKGBUILD goes through
  `cachyos-pi-scan`, the checker of the CachyOS Package Installer, before it is
  built. A package with a dangerous pattern is held back and reported; warnings
  are shown and the build goes ahead. paru builds only the commit that was
  reviewed: anything else, including an AUR dependency it pulls in, is reviewed
  right before its build
- **Smart Cleanup**: Orphan packages, cache, and journal management
- **Service Monitoring**: Detect failed systemd services
- **Reboot Detection**: Know when critical packages require a restart
- **Modular Design**: Enable only what you need
- **Multi-Shell Support**: Fish, Bash, and Zsh integration
- **Arch Derivatives**: Works with CachyOS, EndeavourOS, and other Arch-based distros

## Quick Install

```bash
git clone https://github.com/platinum8300/updatelite-arch.git
cd updatelite-arch
./install.sh
```

## Usage

```bash
# Run full system maintenance
updatelite

# Preview changes without applying
updatelite --dry-run

# Skip cleanup phase
updatelite --no-cleanup

# Try again the AUR builds that failed on an earlier run
updatelite --retry-failed

# Show all options
updatelite --help
```

## Configuration

Configuration file location: `~/.config/updatelite/config`

Create default config:
```bash
updatelite --create-config
```

### Key Options

| Option | Default | Description |
|--------|---------|-------------|
| `ENABLE_PACMAN` | true | Update system packages |
| `ENABLE_AUR` | true | Update AUR packages |
| `ENABLE_FLATPAK` | true | Update Flatpak apps |
| `ENABLE_DOCKER` | false | Update Docker images |
| `ENABLE_AUR_SCAN` | true | Review AUR PKGBUILDs with cachyos-pi-scan before building |
| `AUR_SCAN_TRUST` | (empty) | Packages reviewed but never held back |
| `RATE_MIRRORS` | true | Rank mirrors with cachyos-rate-mirrors when the list is stale |
| `RATE_MIRRORS_MAX_AGE_DAYS` | 10 | Mirrorlist age that counts as stale |
| `CLEANUP_ORPHANS` | true | Remove orphan packages |
| `CLEANUP_CACHE` | true | Clean package cache |
| `JOURNAL_VACUUM_DAYS` | 7 | Keep journal for N days |

See [config/updatelite.conf.example](config/updatelite.conf.example) for all options.

## Requirements

**Required:**
- Arch Linux (or derivatives)
- Bash 4.0+
- sudo

**Recommended:**
- pacman-contrib (provides `checkupdates`, used by `--dry-run`)
- paru (for AUR support; `install.sh` installs it, from the repositories on
  CachyOS or by building `paru-bin` from the AUR on plain Arch)
- cachyos-packageinstaller (provides `cachyos-pi-scan`, used to review AUR
  updates before building them)

## CLI Options

```
Usage: updatelite [OPTIONS]

Options:
  -n, --dry-run      Preview changes without applying
  --no-cleanup       Skip system cleanup phase
  --no-services      Skip service status check
  --retry-failed     Retry AUR packages held back after a failed build
  --create-config    Create default configuration file
  -v, --version      Show version information
  -h, --help         Show help message
```

## Directory Structure

```
~/.local/bin/updatelite           # Main script
~/.local/share/updatelite/lib/    # Library modules
~/.config/updatelite/config       # Configuration
```

## Uninstall

```bash
./uninstall.sh
```

Or manually:
```bash
rm ~/.local/bin/updatelite
rm -rf ~/.local/share/updatelite
rm -rf ~/.config/updatelite  # Optional: keeps your config
```

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for guidelines.

## License

This project is licensed under the **GNU Affero General Public License v3.0** (AGPL-3.0).

See [LICENSE](LICENSE) for the full text.

## Acknowledgments

- The Arch Linux community
- Contributors and users who provide feedback
