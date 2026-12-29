# Changelog - updateLITE

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [3.0.1] - 2026-12-29

### Fixed
- An update started right after another one could be refused, as if the first one
  were still running.

## [3.0.0] - 2026-12-29

Rewritten in Rust, with an interface of its own. It is a single binary, and the
settings of the version in Bash are copied over.

### Added
- **An interface**: a preview where packages, orphans and whole phases can be
  left out, a countdown that any key stops, progress by package while it runs,
  and a summary that stays until `q`. `--plain`, or the lack of a terminal,
  gives plain text.
- **Spanish**, when the system speaks it.
- **pacman's questions are answered one by one** instead of with `--noconfirm`,
  which gave up the whole upgrade at the first conflict. Real conflicts, new
  signing keys and choices between providers are asked in a window.
- **`.pacnew` files** can be compared and settled: keep yours, use the new one
  with a copy of yours, or edit both. Before replacing a file the computer needs
  to start, such as `mkinitcpio.conf`, or a `pacman.conf` without your
  repositories, it says what would be lost.
- **`prefer_repos`** changes what came from the AUR for what the repositories
  have, even if it is older or has another name: `rustdesk-bin` for `rustdesk`.
  Off by default, and `keep` protects the ones that stay.
- **Arch Linux news** published since the last upgrade stop the countdown.
- **History** of every run, and a search through everything pacman has done.
- **Snapshots** made by snap-pac are named in the summary, with the way back.
- **sudo with a password**: it is asked for once, kept only in memory, and used
  for the whole run.
- **`--now`** starts without the countdown.
- Only one updateLITE runs at a time, and it does not start while something else
  is using pacman.
- Failed services of the user's own session, and not only the system's.
- **Hooks that fail are reported.** pacman ends well even when what failed is the
  boot image, and that has to be known before restarting.

### Changed
- **pacman's cache keeps two versions** of each installed package, and nothing of
  the others, with `paccache`. `pacman -Sc` left no way to downgrade.
- **Orphans are shown before they are removed**, and `keep_orphans` protects
  them for good. What only an orphan needs is listed too, instead of going along
  unseen. The ones that appear during the update wait for the next run.
- The databases are refreshed with `-Syu`. `-Syyu` is only used right after the
  mirrors are ranked.
- Stopping, with `q`, Ctrl+C or by closing the terminal, waits for the current
  phase. pacman is never cut short.
- **Firmware that needs a restart, such as the BIOS, is never ticked by itself**,
  and no report of the computer is sent to fwupd.org.
- The kernel in use is identified by its own modules, so the restart notice also
  works outside CachyOS.
- Settings live in `config.toml`. Logs moved to `~/.local/state/updatelite/`.
- Exit codes: 1 when something failed, 2 when it could not start.

### Removed
- The Docker part.
- `ENABLE_LOGGING` and `LOG_DIR`: every run has its log.

## [2.0.2] - 2026-12-28

### Fixed
- **A failed upgrade was reported as a good one.** When pacman failed, the
  summary said "System already up to date", the footer "COMPLETED", and the
  exit status was 0. The summary now opens with the failure and its reason, the
  footer names the steps that failed, and the run exits 1 when any did.
- **A failed upgrade no longer continues into the AUR and the cleanup.** With
  the databases synced and the system not upgraded, an AUR build could pull its
  dependencies into a partial upgrade, and `pacman -Sc`, which keeps only the
  installed versions, deleted the packages just downloaded. The AUR, the
  orphans and the package cache are skipped; Flatpak and the rest go on.
- **Flatpak apps were listed as updated when the update had failed.**
- **Firmware errors counted as an update.** Any `fwupdmgr` error, in the check
  or in the update, ended as "1 updated".
- **A dropped connection held an AUR package back until its next version.** A
  build that failed for lack of network is no longer remembered, and every
  other failure is retried after 7 days, not only those of `-git` packages.

## [2.0.1] - 2026-12-06

### Fixed
- **Unattended runs ended before they started.** The header cleared the screen
  with `clear`, which fails where there is no `TERM`, and errexit turned that
  into exit 1: the systemd timer in the customization guide never updated
  anything. The screen is now cleared only on a terminal.
- **paru builds only what was reviewed.** The review ran on updateLITE's own
  checkout, and paru fetched the repository again to build it, so a change
  reaching the AUR in between, or an AUR dependency paru pulled in that was
  never pending, was built unreviewed. paru now gets a `makepkg` that builds a
  checkout straight away only when it is the reviewed commit, and otherwise
  reviews it first, before any of its PKGBUILD runs; a dangerous verdict holds
  it back, listed in the summary, instead of counting as a failed build. The
  `makepkg` fallback goes through the same check, and a package whose
  repository could not be fetched for the review is no longer built
  unreviewed: it is reviewed at build time.
- **Compiler crashes and blocking files went unrecognised outside English.**
  The build logs were matched against English messages, while gcc and pacman
  print translated ones (under `es_ES`, "error interno del compilador"), so the
  older-GCC retry and the conflicting-file report never triggered. AUR builds
  and paru's pending query now run with English messages; everything else in
  the locale is left as it is.
- **A failed `-git` package was held back for good.** paru reports a devel
  package's pending version as `latest-commit` whatever the commit, so the
  record of its failure never expired by version. It is now retried after 7
  days.
- **Environment overrides did not override.** `ENABLE_DOCKER=true updatelite`
  is documented, but the config file was applied on top, and the default config
  lists every key. A key set in the environment now wins for that run.
- **`install.sh` set up the wrong shell.** It trusted `$SHELL`, which terminals
  and nested sessions set to a different shell than the user's, and installed
  nothing for a fish user. The login shell decides now, and a fish integration
  installed earlier is refreshed on every install.
- **Tests reached the AUR.** The AUR tests ran with the real scanner, so the
  review cloned packages named after the test fixtures from aur.archlinux.org.
  The review is now off in tests unless a test stubs the fetching.
- `install.sh` checked for `paccache` to decide on `pacman-contrib`, which is
  needed for `checkupdates`; it checks for `checkupdates` now.
- The README cloned into `updatelite-arch` and then changed into `updatelite`.
- The customization guide described a `paccache -rk2` cleanup the code does
  not run, and the example config a "keep last 2 versions" it does not do:
  `pacman -Sc` keeps only the installed versions. The guide's module example
  called helpers that do not exist.

### Changed
- Warnings a package already raised at its last review are summarised as
  unchanged; only new ones are listed. The dry run never counts as a review.
- Build logs and review reports older than 30 days are removed.
- `uninstall.sh` removes `~/.cache/updatelite`, which holds the AUR clones, and
  says which shell rc files still source the integration.
- The test suite lints the whole project with shellcheck and fails on any
  finding, instead of only counting files with warnings. New tests cover the
  installer, the header and summary, and every fix above.

## [2.0.0] - 2026-12-06

CachyOS replaced Shelly with its own CachyOS Package Installer. That installer
is a graphical app with no command line for unattended upgrades, and it does
not build AUR packages itself: it drives paru, and reviews each PKGBUILD with
`cachyos-pi-scan` first. updateLITE now does the same, unattended.

### Removed
- Shelly support, in full: the backend, its CLI dialect detection, its tests and
  its documentation.
- yay support. paru is the only AUR helper.
- The `AUR_HELPER` option. With a single helper there is nothing to choose; a
  leftover line in an existing config is ignored.

### Added
- PKGBUILD review with `cachyos-pi-scan`, the checker of the CachyOS Package
  Installer, before every AUR update is built. It only reads text; nothing from
  the package runs. A package with a dangerous pattern is held back, kept away
  from paru through `--ignore`, and listed in the summary with the reason;
  warnings are shown next to the package and the build goes ahead. The full
  report of anything flagged is kept in `$LOG_DIR/scan/`. Without the scanner
  installed, AUR updates are built unreviewed and the AUR section says so.
  - `ENABLE_AUR_SCAN` (default `true`) switches the review off.
  - `AUR_SCAN_TRUST` lists packages that are reviewed but never held back.
  - The dry run makes the same decisions and says what would be held back.
- `--retry-failed`, which the AUR section had been advertising without the
  option existing: for one run, packages held back after a failed build are
  built again.
- Mirror ranking with `cachyos-rate-mirrors` before syncing, only when
  `/etc/pacman.d/mirrorlist` is older than `RATE_MIRRORS_MAX_AGE_DAYS` (10).
  CachyOS ranks mirrors on a timer; this covers a timer that did not run. On by
  default (`RATE_MIRRORS`), skipped where the tool is not installed, and a
  failure keeps the current list.
- `install.sh` installs paru: from the repositories on CachyOS and Chaotic-AUR,
  or by building `paru-bin` from the AUR on plain Arch. It recommends the CachyOS
  Package Installer when the scanner is missing.
- `--version` shows the paru version, the CachyOS Package Installer when it is
  installed, and whether PKGBUILD review is on.
- The summary shows how many AUR packages were held back, and lists each one
  with its reason.

### Changed
- The paru backend gets the resilient build path that only the Shelly backend
  had: one bulk `paru -Sua`, then the escalation (paru, makepkg, makepkg on an
  older GCC after an internal compiler error) one package at a time for
  whatever is still pending, with a log per package and a memory of what cannot
  be built at that version. Packages held back reach paru through `--ignore`,
  so they no longer force every other package down the slow path. Build output
  is no longer discarded.
- Repositories cloned for the review and the makepkg fallback are identified
  from their static `.SRCINFO` rather than `makepkg --printsrcinfo`, which
  sources the PKGBUILD, so nothing runs before the review. A repository is
  fetched once per run, so a fallback build compiles exactly what was reviewed.
- Installing a package by any path clears its failure record.

### Fixed
- A paru query that failed was reported as "all AUR packages are up to date":
  paru exits 1 both when nothing is pending and when it fails. A query now
  counts as failed only when it also printed an error.
- AUR build caches were aged by access time, which on a noatime mount, the
  btrfs default on CachyOS, is the creation time: clones in use were deleted
  and cloned again after 30 days. Age now comes from modification times.
- `~/.cache/updatelite/aur-build` was never cleaned. It is pruned with paru's
  clone cache under `CLEANUP_USER_CACHE_AUR_BUILDS`.

### Upgrading
- If you used Shelly or yay, install paru (`./install.sh` does it). Without it,
  AUR updates are skipped and the run says so.
- `AUR_HELPER` in `~/.config/updatelite/config` is ignored and can be removed.
- The first cleanup after upgrading removes clones in `~/.cache/updatelite/aur-build`
  that were not modified in the last 30 days.
- To review AUR updates, install the CachyOS Package Installer
  (`sudo pacman -S cachyos-packageinstaller`); it is preinstalled on current
  CachyOS.

## [1.5.1] - 2026-10-24

### Fixed
- The makepkg fallback builds the package it was asked for. AUR git
  repositories are named after the package base, not the package, and the
  fallback cloned by package name. The two usually match, which hid the
  difference: `surge` is built from `surge-cli.git`, while `surge.git` holds
  an unrelated synthesizer, whose build dependencies `--syncdeps` installed
  before a checksum failure stopped it from replacing the installed package.
  The base is now read from the local package database, a repository that
  does not build the requested package is refused before anything is
  installed, and of a split package base only the packages already installed
  are installed.
- The pacman cache is cleaned under any locale. pacman only accepts the
  translated answer to its prompts, so the `yes` piped into `pacman -Sc` read
  as "no" under a Spanish locale (`[S/n]`) and nothing was ever removed.
  `--noconfirm` takes each prompt's default instead, which is yes for both
  `-Sc` questions; the paru/yay cache clean had the same problem. On an
  affected system the first run after upgrading removes every cached package
  that is not the installed version, which can be a large amount: set
  `CLEANUP_CACHE=false` beforehand to keep them.
- `LOG_DIR` honours `$HOME`. The config parser does not go through a shell, so
  the default `LOG_DIR=$HOME/logs/updatelite` created a directory literally
  named `$HOME` under whatever directory updateLITE was started from, and the
  build log paths it printed pointed there. A leading `~`, `$HOME` or
  `${HOME}` is now expanded.
- The Flatpak summary split names containing spaces across lines ("GNOME /
  Application / → Platform"). Fields are read as the tab-separated columns
  they are, from a fixed column set, and a runtime with no version shows its
  branch.
- Download progress meters in a failed build's log no longer overwrite the
  indent of the error tail.
- The dry run said the uv cache would be purged. The cleanup only prunes
  unused entries, which can legitimately free nothing.

## [1.5.0] - 2026-08-31

### Added
- Pacman conflicts that are only a package rename now resolve themselves.
  When an upstream update merges one package into another, the incoming
  package declares both `Replaces` and `Provides` for the installed one.
  pacman applies that rename silently once the old name is gone from every
  repo, but it asks for confirmation while the old name still exists
  somewhere - a CachyOS rebuild shadowing an Arch package, for instance - and
  the unattended `--noconfirm` answers no, dropping the entire upgrade. The
  metadata of the incoming package is verified first, and only a conflict
  where both fields name the installed package is resolved: the superseded
  package is removed and the upgrade rerun, with the removal rolled back if
  the upgrade still fails. A single conflict that does not check out
  disqualifies the whole batch, and `CRITICAL_PACKAGES` are never touched, so
  a genuine conflict is still reported rather than resolved. Configurable
  through `PACMAN_AUTO_RESOLVE_CONFLICTS`.

### Changed
- A failed pacman run suggests something related to the failure. The fixed
  `sudo pacman -S archlinux-keyring` was wrong for every error but one, and
  actively misleading on a conflict or a dead mirror. Package conflicts, file
  conflicts, signature failures, corrupted caches, full disks, mirror errors
  and unsatisfiable dependencies each get their own hint, matched against both
  the English and Spanish wording pacman prints; an unrecognised failure says
  to rerun the upgrade by hand rather than inventing a cause.

## [1.4.0] - 2026-08-29

### Added
- AUR updates escalate instead of stopping at the helper. A package the helper
  cannot build is retried with `makepkg` straight from its AUR git repository,
  which is the reference way to build an AUR package and is unaffected by a
  helper's own source handling: Shelly 3.1.1 neither extracts `.pkg.zst` sources
  nor reads arch-specific `source_x86_64` arrays, so packages such as
  `darkly-bin` and `electron41-bin` could never be installed through it. If the
  build ends in an internal compiler error, it is retried once on an older
  installed GCC, since an ICE is a fault in the compiler or the machine rather
  than in the package.
- Memory of deterministic failures, in `~/.cache/updatelite/aur-failures`. A
  package that failed is not rebuilt on every subsequent run; it is listed in one
  line with the reason. Records are keyed on the package version and the
  toolchain, so a new release or a new compiler retries automatically without
  the user clearing anything.
- Per-package build logs under `$LOG_DIR/build/`. The terminal shows one status
  line per attempt and, on failure, the tail of the log where the error is.
  Streaming entire builds buried a run in configure output; discarding it made a
  long build look like a freeze.
- Blocking file conflicts are reported with the path and whether any package
  owns it, which is what distinguishes a leftover from a real collision.

### Fixed
- updateLITE no longer refuses to start where sudo is passwordless. With
  `NOPASSWD: ALL` there is no credential for `sudo -v` to refresh, so it asks for
  a password regardless and fails outright with no terminal to answer, even
  though every command in the run would have succeeded.
- `aur_helper_kind` classifies on the basename. `AUR_HELPER` may hold a path, and
  treating `/usr/bin/shelly` as a pacman-style helper sent every call through
  flags Shelly rejects.
- The AUR tests no longer reach the network or the package database: the
  `makepkg` path is stubbed and fixture packages are named so they cannot
  collide with a real one.

## [1.3.3] - 2026-08-29

### Fixed
- Shelly backend: unattended runs no longer stall on Shelly's PKGBUILD review.
  Shelly stops at `Proceed with update to <pkg>? (y/N)` whenever a PKGBUILD
  changed or raised a security warning, and `--no-confirm` does not cover it:
  there is no review-skipping flag on the AUR verbs, and Shelly's automatic
  answer is to decline. An unattended run blocked on the prompt until someone
  typed a key. The AUR verbs are now fed a stream of confirmations, matching
  what the pacman-style backend already does with `--skipreview`. AUR build
  scripts therefore run without a human reading them first, which is the
  standing trade-off of an unattended AUR updater; use `AUR_SKIP_PACKAGES` to
  hold a package back.
- Shelly backend: single-package rebuilds use `update aur`, not `install aur`.
  The 3.0 reorganisation moved the verbs but did not drop `aur update`, and
  `install aur` takes a different path for an already-installed package.
  `update aur` also rejects `--singlepane`, which was being passed to it.
- Shelly backend: after a failed bulk upgrade, only the packages that are still
  pending are retried. Shelly aborts the whole transaction at the first failure,
  so the original list still names packages it had already installed; rebuilding
  those cost several minutes each and reported them as fresh work.
- Shelly backend: the individual retry no longer discards build output. A
  rebuild can take many minutes per package, so a silent retry pass was
  indistinguishable from a hang. Progress is now reported per package.
- Shelly backend: the retry pass skips PKGBUILD `check()` functions, mirroring
  the pacman backend's retry without test verification, so a failing test suite
  no longer holds a package back.

## [1.3.2] - 2026-08-29

### Fixed
- Shelly backend: adapt to the Shelly 3.0 CLI, which moved AUR actions from
  `shelly aur <verb>` to `shelly <verb> aur` and dropped the `aur update` verb
  in favour of `install aur`. Against Shelly 3.x the old spelling made Shelly
  treat `aur` as a search term and exit non-zero, which the pending-update
  parser turned into an empty list, so every run reported "All AUR packages are
  up to date" and no AUR package was ever upgraded. The installed dialect is now
  detected from the helper's version, so both 2.x and 3.x keep working.
- Shelly backend: a helper that cannot be queried is no longer reported as a
  system with nothing to update. Listing failures propagate, the AUR section
  warns instead of printing a success mark, and upgrades that cannot be verified
  are counted as failed rather than credited as successful. Applies to
  `--dry-run` as well.

### Changed
- Shelly backend: pending packages are listed as `name old -> new`, matching the
  format paru reports, instead of showing only one version. Shelly 3.x returns
  both the installed and the candidate version; the parser previously used the
  installed one.

## [1.3.1] - 2026-07-04

### Fixed
- Installer shell detection no longer relies solely on `$SHELL`: when it is
  unset or points to a non-existent binary, the login shell from the user
  database (`getent passwd`) is used instead, falling back to `sh`.

## [1.3.0] - 2026-07-03

### Added
- `--dry-run` (`-n`): preview pending pacman/AUR/Flatpak/firmware updates,
  orphan packages and cache/journal sizes without changing anything. Uses
  `checkupdates` (pacman-contrib) when available for an accurate repo preview.
- `--no-cleanup` and `--no-services` flags to skip those phases.
- `AUR_SKIP_PACKAGES` is now honored: matching packages are excluded from AUR
  updates (`--ignore` for paru/yay, per-package updates for Shelly) and shown
  as skipped instead of failed.
- `ENABLE_PHRASES=false` now actually hides the header/footer phrases.
- sudo keepalive: authentication is requested once at the start and refreshed
  in the background, so long AUR builds no longer stall asking for a password.
- Shell completions (bash/zsh/fish) updated with the new flags.
- `DEP_MISMATCH_HOLDS` config option: hold back packages whose pinned
  dependency version does not match the installed one ("package:dependency"
  pairs). Replaces a hardcoded kernel/driver check and is empty by default.

### Fixed
- A pacman or Docker failure no longer aborts the whole run: exit codes are
  captured safely under `set -e`, so the PGP recovery path, the summary and
  the reboot check now run even after an update error.
- PGP error detection reads the already-captured pacman output instead of
  re-running a full `pacman -Syyu` just to inspect the error.
- Orphan removal errors are reported again (the success branch was
  unconditional) and no longer count removed orphans on failure.
- Flatpak updates are no longer capped at 10 entries in tracking and summary.
- `chaotic-keyring` is only reinstalled during PGP recovery when the
  Chaotic-AUR repo is actually configured.
- The pacman output temp file is removed on every exit path via an EXIT trap.
- Installer no longer aborts silently during version verification (a SIGPIPE
  from piping --version into head, fatal under pipefail).

### Changed
- Distro detection now reads /etc/os-release, so any Arch derivative (Garuda,
  EndeavourOS, ...) shows its real name in the header and in --version;
  previously only CachyOS and Arch were recognized.
- Reboot notice restyled to match the rest of the interface (single-line
  separators instead of a double-line box).
- Warning markers use a fixed-width `!` and the services/summary icons no
  longer use variation-selector emojis, fixing column alignment in some
  terminals.
- Removed a duplicate phrase and the unused `add_custom_phrase` helper.

## [1.2.1] - 2026-06-29

### Changed
- AUR helper auto-detection now prefers Shelly, then paru, then yay (previously
  paru, then yay, then Shelly). Shelly is the default package manager on CachyOS
  (the primary target) since 2026, so `AUR_HELPER=auto` now selects it when
  present. Set `AUR_HELPER` explicitly (`paru`/`yay`/`shelly`) to override.

## [1.2.0] - 2026-06-29

### Added
- Shelly support as an AUR backend, alongside paru and yay. `AUR_HELPER` now
  accepts `shelly`, and auto-detection falls back to Shelly when neither paru
  nor yay is present — which is the out-of-the-box case on CachyOS installs from
  June 2026 onward, where paru is no longer shipped by default.
  - The AUR module was refactored into an orchestrator plus per-dialect backends:
    `update_aur_pacman` (paru/yay, unchanged behavior) and `update_aur_shelly`.
  - The Shelly backend mirrors the existing strategy (list pending, bulk upgrade,
    per-package fallback, then diff to score results) using Shelly's own verbs
    (`aur list-updates`, `aur upgrade`, `aur update`) and parses its JSON output
    for reliable, locale-independent results.
  - New `aur_helper_kind` helper classifies a helper as `shelly` or `pacman`.
- Package cache cleanup is now AUR-helper aware: it prunes the paru/yay build
  cache via `-Sc`, and skips that step for Shelly (which builds in ephemeral
  temporary directories, already covered by `pacman -Sc`).

## [1.1.8] - 2026-04-19

### Fixed
- Pacman download progress bars no longer visible when running updatelite (pacman 7.x)
  - Pacman 7.x is stricter about TTY detection: it suppresses progress bars when stdout
    is a pipe, which broke real-time output when capturing via `tee`
  - Replaced `| tee` with `script(1)` to create a pseudo-TTY, restoring percentage
    display and live progress while still capturing output for reboot detection

## [1.1.5] - 2026-03-12

### Added
- User tool cache cleanup: new section in System Cleanup that intelligently manages pip, uv, AUR build and thumbnail caches
  - **pip**: purged if total size exceeds `USER_CACHE_MIN_SIZE_MB` (default 500 MB)
  - **uv**: pruned (unused entries only) if total size exceeds threshold
  - **AUR builds** (paru/yay clone dirs): entries older than `USER_CACHE_MAX_DAYS` (default 30 days) are removed
  - **Thumbnails**: files older than `USER_CACHE_MAX_DAYS` are removed
- New config options: `CLEANUP_USER_CACHES`, `CLEANUP_USER_CACHE_PIP`, `CLEANUP_USER_CACHE_UV`, `CLEANUP_USER_CACHE_AUR_BUILDS`, `CLEANUP_USER_CACHE_THUMBNAILS`, `USER_CACHE_MIN_SIZE_MB`, `USER_CACHE_MAX_DAYS`
- Summary now shows `User: X MB` freed alongside Cache and Journal

## [1.1.4] - 2026-03-12

### Fixed
- AUR: clean all `*.part` files from paru clone cache before attempting updates — the previous fix mapped package names to clone directories, but the directory name (`pkgbase`) can differ from the AUR package name, causing partial downloads to persist and fail with curl error 33

## [1.1.3] - 2026-03-12

### Fixed
- AUR: automatically clear paru clone cache for all pending packages before attempting download, preventing stale or partial downloads from causing build failures

### Removed
- Hardcoded list of problematic AUR packages (`clean_problematic_packages`) — no longer needed with the new generic cache cleanup

## [1.1.2] - 2026-03-08

### Fixed
- Installer: shell integration for zsh/bash now copies files to an installed path (`~/.local/share/updatelite/shell-integration/`) instead of pointing to the cloned repository directory
- Shell completions: removed references to non-existent flags (`--dry-run`, `-n`, `--no-cleanup`, `--no-services`) across all shell integrations (fish, zsh, bash)

## [1.1.1] - 2026-03-08

### Fixed
- AUR update tracking: packages updated during a partially failed bulk run were not counted (e.g., fagram-bin updated successfully but shown as 0 upgraded)
- AUR summary: failed packages (e.g., sha256sum mismatch) incorrectly appeared in the "Updated Packages" section
- AUR retry logic: exit code not reset before retry attempt, causing unnecessary fallback to individual updates

## [1.0.0] - 2026-02-XX

### Initial Public Release

#### Added
- Modular Bash script architecture with lib/ directory
- Support for Arch Linux (and derivatives)
- Automatic detection of AUR helper (paru/yay)
- Configuration system in ~/.config/updatelite/
- Update modules:
  - Pacman (system packages)
  - AUR (via paru or yay)
  - Flatpak (applications)
  - Docker (images, optional)
- Maintenance modules:
  - Orphan package removal
  - Package cache cleanup
  - Journal vacuum
  - Service status check
- Reboot detection for critical package updates
- Multi-shell support (Fish, Bash, Zsh)
- Installer and uninstaller scripts
- Dry-run mode for previewing changes
- Motivational phrases on completion
- Comprehensive documentation

#### Technical
- Bash 4.0+ compatibility
- Safe configuration parsing (no eval/source)
- Proper error handling with tracking
- Colorized output with fallback for non-TTY
