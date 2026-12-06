# Customization Guide

This guide explains how to customize updateLITE Arch Edition for your needs.

## Configuration File

Location: `~/.config/updatelite/config`

Create from template:
```bash
updatelite --create-config
```

## Module Configuration

### Disabling Modules

To disable a module, set its flag to `false`:

```bash
ENABLE_DOCKER=false
ENABLE_FLATPAK=false
```

### Skipping AUR Packages

Some AUR packages may cause issues. Skip them:

```bash
AUR_SKIP_PACKAGES=nvidia-dkms-git problematic-pkg-git
```

### PKGBUILD Review (cachyos-pi-scan)

Before an AUR update is built, its PKGBUILD and shipped scripts are checked
with `cachyos-pi-scan`, the checker that comes with the CachyOS Package
Installer (`cachyos-packageinstaller`). It only reads text; nothing from the
package runs. Its verdict decides what happens, without ever stopping to ask:

| Verdict | What updateLITE does |
|---------|----------------------|
| Nothing flagged, or notes | Builds the update |
| Warnings | Builds it, and lists the warnings next to the package |
| Dangerous pattern | Holds it back and lists it in the summary with the reason |
| Could not be read | Builds it, marked as not reviewed |

The full report of every flagged package is kept in `$LOG_DIR/scan/`. A clean
result is a reading aid, not a guarantee.

A package that legitimately trips the dangerous check on every release can be
trusted: it is still reviewed and reported, but never held back.

```bash
AUR_SCAN_TRUST=some-installer-bin
```

Switch the review off entirely:

```bash
ENABLE_AUR_SCAN=false
```

Without `cachyos-pi-scan` installed, AUR updates are built unreviewed and the
AUR section says so.

### Failed AUR Builds

A package that cannot be built is remembered for that exact version and
compiler, and reported in one line on later runs instead of being rebuilt every
time. A new version or a new GCC retries it by itself. To try again right away:

```bash
updatelite --retry-failed
```

## Mirror Ranking

On CachyOS, the mirrors are ranked with `cachyos-rate-mirrors` before syncing
when `/etc/pacman.d/mirrorlist` is older than 10 days. CachyOS already does
this on a timer; updateLITE only steps in when that has not happened.

```bash
RATE_MIRRORS_MAX_AGE_DAYS=20   # tolerate an older list
RATE_MIRRORS=false             # never rank from updateLITE
```

## Cleanup Settings

### Orphan Packages

Disable automatic orphan removal:

```bash
CLEANUP_ORPHANS=false
```

### Package Cache

Keep more versions in cache:

Edit `lib/cleanup.sh` and change:
```bash
sudo paccache -rk2  # Keep 2 versions
# to
sudo paccache -rk3  # Keep 3 versions
```

Or disable entirely:
```bash
CLEANUP_CACHE=false
```

### Journal Retention

Keep logs longer:

```bash
JOURNAL_VACUUM_DAYS=30
```

## Critical Packages

Customize which packages trigger reboot warnings:

```bash
CRITICAL_PACKAGES=linux linux-lts systemd glibc nvidia
```

## Custom Phrases

Edit `lib/phrases.sh` to add your own phrases:

```bash
PHRASES=(
    "Your custom phrase here"
    "Another phrase"
    # ... existing phrases
)
```

## Logging

Enable file logging:

```bash
ENABLE_LOGGING=true
LOG_DIR=$HOME/logs/updatelite
```

Logs will be written to `$LOG_DIR/updatelite.log`

## Colors

Disable colored output:

```bash
ENABLE_COLORS=false
```

## Adding New Modules

1. Create `lib/mymodule.sh`:

```bash
#!/usr/bin/env bash
# mymodule.sh - Description

update_mymodule() {
    if [[ "$ENABLE_MYMODULE" != "true" ]]; then
        return 0
    fi

    print_section "My Module"

    # Your code here

    print_success "Done"
}
```

2. Add config variable to `lib/config.sh`:

```bash
declare -g ENABLE_MYMODULE="${ENABLE_MYMODULE:-false}"
```

3. Source it in the main script:

```bash
source "$LIB_DIR/mymodule.sh"
```

4. Call it in the main function:

```bash
update_mymodule
```

## Shell Aliases

### Fish

Add to `~/.config/fish/config.fish`:

```fish
alias up='updatelite'
alias upd='updatelite --dry-run'
```

### Bash/Zsh

Add to `~/.bashrc` or `~/.zshrc`:

```bash
alias up='updatelite'
alias upd='updatelite --dry-run'
```

## Systemd Timer (Automatic Updates)

Create `~/.config/systemd/user/updatelite.service`:

```ini
[Unit]
Description=updateLITE Arch Edition system maintenance

[Service]
Type=oneshot
ExecStart=%h/.local/bin/updatelite --no-services
```

Create `~/.config/systemd/user/updatelite.timer`:

```ini
[Unit]
Description=Run updateLITE Arch Edition weekly

[Timer]
OnCalendar=weekly
Persistent=true

[Install]
WantedBy=timers.target
```

Enable:
```bash
systemctl --user enable --now updatelite.timer
```

## Environment Variables

Override config at runtime:

```bash
ENABLE_DOCKER=true updatelite
```
