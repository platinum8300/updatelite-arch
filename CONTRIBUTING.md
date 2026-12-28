# Contributing

Bugs and ideas are welcome as issues. For a bug, add what `updatelite --version` says and the log of
the run, which is in `~/.local/state/updatelite/logs/`. Look through it first: it has the names of
your packages and folders.

## The code

```
src/main.rs      options, and which mode to run in
src/config.rs    config.toml, and the old file
src/i18n.rs      t!("English", "Español")
src/sys.rs       paths and commands: nothing else reads the environment
src/engine/      what is done to the system. It tells it through events and draws nothing
src/tui/         the interface: theme, light, pieces, state (app.rs) and one file per view
src/plain.rs     the same events, as text
```

A few rules that are easy to miss:

- pacman and paru are run as programs, in a terminal of their own and in English. libalpm is never
  linked: a new version of pacman must not break the thing that installs it.
- pacman is never killed, whatever happens to the interface.
- Every text the user reads goes in `t!`, in both languages.
- Colours come from `theme.rs`, by value. The background is the terminal's own.

## Before a pull request

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
shellcheck install.sh uninstall.sh
```

The tests never touch your system. `tests/runs.rs` works in a folder with fake commands
(`tests/common/bin`), and `tests/real_pacman.rs` runs the real pacman, as a fake root, on a system of
its own. A fix comes with the test that fails without it.

`cargo run --example shots -- FOLDER 120 32 en` and `tools/shot.py FOLDER` turn the screens into
pictures. The ones in the README come from there.
