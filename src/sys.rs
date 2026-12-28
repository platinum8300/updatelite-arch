//! Where things are, and how other programs are run.
//!
//! Nothing else in the program reads the environment or spells out a system path, so the tests can
//! hand the engine a temporary folder full of fake commands and it will not notice.

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Sys {
    pub path: OsString,
    pub home: PathBuf,
    /// `~/.cache`
    pub user_cache: PathBuf,
    /// `~/.cache/updatelite`
    pub cache: PathBuf,
    /// `~/.local/state/updatelite`
    pub state: PathBuf,
    /// `~/.config/updatelite`
    pub config: PathBuf,
    /// Prefix of every system path. `/` outside the tests.
    pub root: PathBuf,
    /// This program, which the build-time gate calls back.
    pub exe: PathBuf,
    /// Environment added to every command.
    pub env: Vec<(OsString, OsString)>,
    /// How long a question waits for an answer before it is a no.
    pub patience: Duration,
}

impl Sys {
    pub fn real() -> Sys {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty());
        let home = PathBuf::from(var("HOME").unwrap_or_else(|| "/".into()));
        let base = |k: &str, default: &str| var(k).map_or_else(|| home.join(default), PathBuf::from);
        let user_cache = base("XDG_CACHE_HOME", ".cache");
        Sys {
            path: var("PATH").unwrap_or_else(|| "/usr/bin".into()),
            cache: user_cache.join("updatelite"),
            state: base("XDG_STATE_HOME", ".local/state").join("updatelite"),
            config: base("XDG_CONFIG_HOME", ".config").join("updatelite"),
            user_cache,
            // Only the tests set it.
            root: var("UPDATELITE_ROOT").map_or_else(|| "/".into(), PathBuf::from),
            exe: std::env::current_exe().unwrap_or_else(|_| "updatelite".into()),
            env: Vec::new(),
            patience: Duration::from_secs(600),
            home,
        }
    }

    /// A system path, such as `/var/log/pacman.log`.
    pub fn at(&self, path: &str) -> PathBuf {
        self.root.join(path.trim_start_matches('/'))
    }

    pub fn which(&self, name: &str) -> Option<PathBuf> {
        std::env::split_paths(&self.path).map(|d| d.join(name)).find(|p| is_executable(p))
    }

    pub fn has(&self, name: &str) -> bool {
        self.which(name).is_some()
    }

    /// A command with its messages in English and its numbers with a decimal point, whatever the
    /// system speaks, because its output is going to be read by a program. The rest of the locale
    /// stays: `LC_ALL` would override the two that matter, so its value moves to `LANG`.
    pub fn cmd(&self, name: &str) -> Cmd {
        let mut env = self.env.clone();
        env.push(("PATH".into(), self.path.clone()));
        if let Some(all) = std::env::var_os("LC_ALL").filter(|v| !v.is_empty()) {
            env.push(("LANG".into(), all));
        }
        for (k, v) in [("LC_ALL", ""), ("LANGUAGE", ""), ("LC_MESSAGES", "C"), ("LC_NUMERIC", "C")] {
            env.push((k.into(), v.into()));
        }
        Cmd { program: self.which(name).map_or_else(|| name.into(), Into::into), args: Vec::new(), env, dir: None }
    }

    /// A path the way a person writes it, with `~` for the home folder.
    pub fn short(&self, path: &Path) -> String {
        match path.strip_prefix(&self.home) {
            Ok(rest) => format!("~/{}", rest.display()),
            Err(_) => path.display().to_string(),
        }
    }

    pub fn logs(&self) -> PathBuf {
        self.state.join("logs")
    }
}

fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[derive(Clone, Debug)]
pub struct Cmd {
    pub program: OsString,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub dir: Option<PathBuf>,
}

/// What a command said. `code` is -1 when it could not even start, or was killed.
#[derive(Clone, Debug, Default)]
pub struct Out {
    pub code: i32,
    pub out: String,
    pub err: String,
}

impl Out {
    pub fn ok(&self) -> bool {
        self.code == 0
    }

    /// The last thing it complained about.
    pub fn complaint(&self) -> String {
        let last = |s: &str| s.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("").to_string();
        let said = last(&self.err);
        if said.is_empty() { last(&self.out) } else { said }
    }
}

impl Cmd {
    pub fn arg(mut self, a: impl AsRef<OsStr>) -> Cmd {
        self.args.push(a.as_ref().to_owned());
        self
    }

    pub fn args<A: AsRef<OsStr>>(mut self, args: impl IntoIterator<Item = A>) -> Cmd {
        self.args.extend(args.into_iter().map(|a| a.as_ref().to_owned()));
        self
    }

    pub fn env(mut self, k: &str, v: impl AsRef<OsStr>) -> Cmd {
        self.env.push((k.into(), v.as_ref().to_owned()));
        self
    }

    pub fn dir(mut self, d: impl Into<PathBuf>) -> Cmd {
        self.dir = Some(d.into());
        self
    }

    pub fn std(&self) -> Command {
        let mut c = Command::new(&self.program);
        c.args(&self.args).envs(self.env.iter().map(|(k, v)| (k, v)));
        if let Some(d) = &self.dir {
            c.current_dir(d);
        }
        c
    }

    /// Runs it to the end and keeps what it says.
    pub fn capture(&self) -> Out {
        self.capture_with(&[])
    }

    pub fn capture_with(&self, input: &[u8]) -> Out {
        let failed = |e: std::io::Error| Out { code: -1, out: String::new(), err: format!("{}: {e}", self.program.to_string_lossy()) };
        let stdin = if input.is_empty() { Stdio::null() } else { Stdio::piped() };
        let mut child = match self.std().stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn() {
            Ok(c) => c,
            Err(e) => return failed(e),
        };
        if let Some(mut pipe) = child.stdin.take() {
            // A command that does not want its input closes the pipe, and that is fine.
            let _ = pipe.write_all(input);
        }
        match child.wait_with_output() {
            Ok(o) => Out {
                code: o.status.code().unwrap_or(-1),
                out: String::from_utf8_lossy(&o.stdout).into_owned(),
                err: String::from_utf8_lossy(&o.stderr).into_owned(),
            },
            Err(e) => failed(e),
        }
    }
}

/// Bytes under a path, without following links or crossing what cannot be read.
pub fn weigh(path: &Path) -> u64 {
    let Ok(meta) = path.symlink_metadata() else { return 0 };
    if !meta.is_dir() {
        return meta.len();
    }
    std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| weigh(&e.path())).sum()
}

/// Replaces a file in one step, so a crash halfway never leaves it cut short.
pub fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_speak_english_and_report_how_they_ended() {
        let sys = Sys::real();
        let o = sys.cmd("sh").args(["-c", "echo \"$LC_MESSAGES/$LC_ALL/$LANGUAGE\"; echo bad >&2; exit 3"]).capture();
        assert_eq!((o.code, o.out.as_str(), o.complaint().as_str()), (3, "C//\n", "bad"));
        assert_eq!(sys.cmd("cat").capture_with(b"hi").out, "hi");
        assert_eq!(sys.cmd("no-such-command-ul").capture().code, -1);
    }

    #[test]
    fn a_folder_weighs_what_it_holds() {
        let d = tempfile::tempdir().unwrap();
        std::fs::create_dir(d.path().join("a")).unwrap();
        std::fs::write(d.path().join("a/b"), [0; 1000]).unwrap();
        std::fs::write(d.path().join("c"), [0; 24]).unwrap();
        assert_eq!((weigh(d.path()), weigh(&d.path().join("nope"))), (1024, 0));
    }
}
