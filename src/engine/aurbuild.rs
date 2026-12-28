//! Building one AUR package whatever it takes, and remembering what cannot be built.
//!
//! paru is a convenience, not the definition of how a package is built: makepkg is. When paru's
//! own handling of the sources gets in the way there is still another way in.

use std::fs;
use std::path::{Path, PathBuf};

use chrono::{Days, Local, NaiveDate};

use super::aurscan::Gate;
use super::localdb::Installed;
use super::pacman::Follow;
use super::pty::{Ctx, Ended};
use super::sudo::Sudo;
use super::{Phase, Progress};
use crate::sys::{Sys, write_whole};
use crate::t;

// ── Memory of failures ─────────────────────────────────────────────────────

/// A build that fails will fail again until something changes, and trying costs a whole compile:
/// python310 is all of CPython. A new version or a new compiler clears the record by itself, and
/// so do these days, because what was wrong can also be fixed somewhere else.
pub const RETRY_DAYS: u64 = 7;

fn failures_file(sys: &Sys) -> PathBuf {
    sys.cache.join("aur-failures")
}

/// The compiler a failure was seen with.
fn toolchain(sys: &Sys) -> String {
    let o = sys.cmd("gcc").arg("-dumpfullversion").capture();
    format!("gcc-{}", if o.ok() && !o.out.trim().is_empty() { o.out.trim() } else { "unknown" })
}

/// Why this exact version failed with this compiler, and when, if it is still worth remembering.
pub fn failed_before(sys: &Sys, pkg: &str, version: &str) -> Option<(String, NaiveDate)> {
    let text = fs::read_to_string(failures_file(sys)).ok()?;
    let oldest = Local::now().date_naive() - Days::new(RETRY_DAYS);
    let mine = text.lines().map(|l| l.split('\t').collect::<Vec<_>>()).find(|f| f.len() == 5 && f[0] == pkg && f[1] == version)?;
    let date: NaiveDate = mine[4].parse().ok()?;
    (mine[2] == toolchain(sys) && date > oldest).then(|| (mine[3].to_string(), date))
}

pub fn remember_failure(sys: &Sys, pkg: &str, version: &str, why: &Trouble) {
    let line = format!("{pkg}\t{version}\t{}\t{}\t{}\n", toolchain(sys), why.key(), Local::now().date_naive());
    let _ = write_whole(&failures_file(sys), &(others(sys, pkg) + &line));
}

pub fn forget_failure(sys: &Sys, pkg: &str) {
    if failures_file(sys).exists() {
        let _ = write_whole(&failures_file(sys), &others(sys, pkg));
    }
}

fn others(sys: &Sys, pkg: &str) -> String {
    let text = fs::read_to_string(failures_file(sys)).unwrap_or_default();
    text.lines().filter(|l| l.split('\t').next() != Some(pkg)).map(|l| format!("{l}\n")).collect()
}

// ── What went wrong ────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    Compiler,
    Files(Vec<String>),
    /// Says nothing about the package, so it is not remembered.
    Network,
    Build,
    /// The gate found something dangerous. Held back, not failed.
    Danger(String),
}

impl Trouble {
    /// How it is written down, the same as the Bash version did.
    fn key(&self) -> &'static str {
        match self {
            Trouble::Compiler => "compiler error",
            Trouble::Files(_) => "file conflict",
            Trouble::Network => "network error",
            Trouble::Build | Trouble::Danger(_) => "build failed",
        }
    }

    pub fn text(&self) -> String {
        match self {
            Trouble::Files(f) if !f.is_empty() => {
                let first = &f[0];
                t!("a file on disk is in the way: {first}", "estorba un fichero del disco: {first}")
            }
            Trouble::Danger(what) => t!("held back by the review: {what}", "retenido por la revisión: {what}"),
            _ => said(self.key()),
        }
    }
}

/// A remembered reason in the user's language.
pub fn said(key: &str) -> String {
    match key {
        "compiler error" => t!("the compiler crashed", "el compilador se cayó"),
        "file conflict" => t!("files on disk are in the way", "hay ficheros en el disco que estorban"),
        "network error" => t!("the network failed", "falló la red"),
        "build failed" => t!("it does not compile", "no compila"),
        other => other.to_string(),
    }
}

/// An internal compiler error is never the package's fault: another compiler may do.
fn compiler_crashed(l: &[String]) -> bool {
    l.iter().any(|l| ["internal compiler error", "fancy_abort", "SIGSEGV"].iter().any(|s| l.contains(s)))
}

/// A server that answers with an error, such as a source that no longer exists, does not count:
/// that one is the package's own problem.
fn network_failed(l: &[String]) -> bool {
    const SIGNS: [&str; 14] = [
        "could not resolve host",
        "could not resolve proxy",
        "temporary failure in name resolution",
        "name or service not known",
        "dns error",
        "network is unreachable",
        "no route to host",
        "failed to connect to",
        "connection timed out",
        "connection refused",
        "connection reset",
        "operation timed out",
        "curl: (28)",
        "curl: (35)",
    ];
    l.iter().map(|l| l.to_lowercase()).any(|l| SIGNS.iter().any(|s| l.contains(s)))
}

/// `pkg: /usr/bin/x exists in filesystem`
fn blocking_files(l: &[String]) -> Vec<String> {
    let mut found: Vec<String> = l
        .iter()
        .filter_map(|l| l.split(" exists in filesystem").next().filter(|a| a.len() < l.len()))
        .filter_map(|a| a.split_whitespace().last())
        .map(Into::into)
        .collect();
    found.sort();
    found.dedup();
    found
}

// ── The repository ─────────────────────────────────────────────────────────

pub fn checkout(sys: &Sys, base: &str) -> PathBuf {
    sys.cache.join("aur-build").join(base)
}

/// Brings the package's AUR repository, and refuses one that does not build that package.
///
/// The check reads the `.SRCINFO` every AUR repository carries, so nothing of the package runs.
pub fn fetch(sys: &Sys, pkg: &str, base: &str) -> Result<PathBuf, String> {
    let dir = checkout(sys, base);
    // Without this, git would ask for a user name when the repository does not exist.
    let git = |args: &[&str]| {
        sys.cmd("git")
            .env("GIT_TERMINAL_PROMPT", "0")
            .args(["-c", "http.lowSpeedLimit=1000", "-c", "http.lowSpeedTime=20"])
            .args(args)
            .capture()
    };
    let at = dir.to_string_lossy().into_owned();
    let failed = || t!("its AUR repository could not be downloaded", "no se pudo descargar su repositorio del AUR");
    if dir.join(".git").is_dir() {
        if !git(&["-C", &at, "fetch", "--depth", "1", "origin"]).ok() || !git(&["-C", &at, "reset", "--hard", "FETCH_HEAD"]).ok() {
            return Err(failed());
        }
    } else {
        let _ = fs::remove_dir_all(&dir);
        if let Some(up) = dir.parent() {
            let _ = fs::create_dir_all(up);
        }
        if !git(&["clone", "--depth", "1", &format!("https://aur.archlinux.org/{base}.git"), &at]).ok() {
            return Err(failed());
        }
    }
    // The cleanup goes by the date of the folder.
    let _ = fs::File::open(&dir).and_then(|f| f.set_modified(std::time::SystemTime::now()));
    let info = fs::read_to_string(dir.join(".SRCINFO")).unwrap_or_default();
    if !builds(&info, pkg) {
        return Err(t!("{base}.git does not build {pkg}", "{base}.git no compila {pkg}"));
    }
    Ok(dir)
}

fn builds(srcinfo: &str, pkg: &str) -> bool {
    srcinfo.lines().any(|l| l.trim().strip_prefix("pkgname = ") == Some(pkg))
}

// ── The ways to build ──────────────────────────────────────────────────────

/// An older GCC that is installed.
fn older_compiler(sys: &Sys) -> Option<String> {
    let major: u32 = sys.cmd("gcc").arg("-dumpversion").capture().out.trim().split('.').next()?.parse().ok()?;
    (major.saturating_sub(4)..major).rev().map(|m| format!("gcc-{m}")).find(|c| sys.has(c))
}

/// Builds and installs with makepkg from the reviewed copy.
fn with_makepkg(ctx: &mut Ctx, gate: Option<&Gate>, dir: &Path, pkg: &str, compiler: Option<&str>) -> Ended {
    let no = |text: String| Ended { code: 1, lines: vec![text] };
    if let Some(g) = gate
        && let Err(what) = g.check(&ctx.sys, dir)
    {
        return no(what);
    }
    let with = |cmd: crate::sys::Cmd| match compiler {
        Some(cc) => cmd.env("CC", cc).env("CXX", cc.replace("gcc", "g++")),
        None => cmd,
    };
    // The PKGBUILD decides what is built, not the .SRCINFO, and from here on it runs. If it does
    // not build this package it has to stop now, before installing its dependencies.
    let printed = ctx.sys.cmd("makepkg").dir(dir).arg("--printsrcinfo").capture();
    if !builds(&printed.out, pkg) {
        return no(t!("its PKGBUILD does not build {pkg}", "su PKGBUILD no compila {pkg}"));
    }
    let cmd = with(ctx.sys.cmd("makepkg").dir(dir).args(["--syncdeps", "--clean", "--force", "--noconfirm"]));
    let mut f = Follow::new(Phase::Aur);
    let mut end = ctx.pty(&cmd, |c, l| f.line(c, l));
    if !end.ok() {
        return end;
    }
    // One base can build several packages, and only those already installed are wanted.
    let list = ctx.sys.cmd("makepkg").dir(dir).arg("--packagelist").capture().out;
    let query = |args: &[&str]| ctx.sys.cmd("pacman").args(args).capture();
    let files: Vec<&str> = list
        .lines()
        .filter(|f| Path::new(f).is_file())
        .filter(|f| query(&["-Qqp", f]).out.lines().next().is_some_and(|n| query(&["-Qq", n]).ok()))
        .collect();
    if files.is_empty() {
        return no(t!("the build produced none of the installed packages", "la compilación no ha dado ninguno de los paquetes instalados"));
    }
    let cmd = Sudo::cmd(&ctx.sys, "pacman").args(["-U", "--color", "never"]).args(files);
    let mut f = Follow::new(Phase::Aur);
    let last = ctx.pty(&cmd, |c, l| f.line(c, l));
    end.code = last.code;
    end.lines.extend(last.lines);
    end
}

/// Updates one package, going from the usual way to the more laborious ones:
///
/// 1. paru, which is the fastest;
/// 2. makepkg, which builds well where paru trips over the sources;
/// 3. makepkg with an older compiler, when the compiler crashed.
pub fn upgrade_one(ctx: &mut Ctx, gate: Option<&Gate>, pkg: &Installed, reviewed: bool) -> Result<(), Trouble> {
    let (name, base) = (pkg.name.as_str(), pkg.base.as_str());
    ctx.package(Phase::Aur, name, Progress::Building);
    let mut cmd = ctx.sys.cmd("paru").args(["-S", "--noconfirm", "--skipreview", "--nocheck", "--color", "never"]);
    if let Some(g) = gate {
        cmd = cmd.arg("--makepkg").arg(g.makepkg());
    }
    let mut f = Follow::new(Phase::Aur);
    let first = ctx.pty(&cmd.arg(name), |c, l| f.line(c, l));
    if first.ok() {
        return Ok(());
    }
    let mut said = first.lines;

    // The copy that was reviewed is built as it is, even when the AUR has something newer by now
    // that the gate stopped.
    ctx.step(t!("{name}: trying with makepkg", "{name}: pruebo con makepkg"));
    let dir = if reviewed { Ok(checkout(&ctx.sys, base)) } else { fetch(&ctx.sys, name, base) };
    match dir {
        Ok(dir) => {
            let second = with_makepkg(ctx, gate, &dir, name, None);
            if second.ok() {
                return Ok(());
            }
            said.extend(second.lines);
            if let Some(what) = gate.and_then(|g| g.held(base)) {
                return Err(Trouble::Danger(what));
            }
            if compiler_crashed(&said) {
                if let Some(cc) = older_compiler(&ctx.sys) {
                    ctx.step(t!("{name}: trying with {cc}", "{name}: pruebo con {cc}"));
                    let third = with_makepkg(ctx, gate, &dir, name, Some(&cc));
                    if third.ok() {
                        return Ok(());
                    }
                }
                return Err(Trouble::Compiler);
            }
        }
        Err(why) => {
            ctx.say(&why);
            said.push(why);
        }
    }
    let files = blocking_files(&said);
    if !files.is_empty() {
        for f in &files {
            let owner = ctx.sys.cmd("pacman").args(["-Qoq", f]).capture();
            let owner = owner.out.trim().to_string();
            ctx.say(&if owner.is_empty() {
                t!("{f} belongs to no package", "{f} no es de ningún paquete")
            } else {
                t!("{f} belongs to {owner}", "{f} es de {owner}")
            });
        }
        return Err(Trouble::Files(files));
    }
    Err(if network_failed(&said) { Trouble::Network } else { Trouble::Build })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sys(d: &Path) -> Sys {
        Sys { cache: d.join("cache"), ..Sys::real() }
    }

    fn lines(s: &str) -> Vec<String> {
        s.lines().map(Into::into).collect()
    }

    #[test]
    fn remembers_a_failure_until_something_changes() {
        let d = tempfile::tempdir().unwrap();
        let s = sys(d.path());
        assert_eq!(failed_before(&s, "ul-a", "1-1"), None);
        remember_failure(&s, "ul-a", "1-1", &Trouble::Compiler);
        remember_failure(&s, "ul-b", "1-1", &Trouble::Build);
        assert_eq!(failed_before(&s, "ul-a", "1-1").unwrap().0, "compiler error");
        assert_eq!(failed_before(&s, "ul-a", "1-2"), None);
        forget_failure(&s, "ul-a");
        assert_eq!((failed_before(&s, "ul-a", "1-1"), failed_before(&s, "ul-b", "1-1").is_some()), (None, true));

        // With another compiler, or after a week, it is worth trying again.
        let line = |cc: &str, days: u64| format!("ul-c\t1-1\t{cc}\tbuild failed\t{}\n", Local::now().date_naive() - Days::new(days));
        for (cc, days, held) in [(toolchain(&s), 6, true), (toolchain(&s), 7, false), ("gcc-1.0".into(), 0, false)] {
            write_whole(&failures_file(&s), &line(&cc, days)).unwrap();
            assert_eq!(failed_before(&s, "ul-c", "1-1").is_some(), held, "{cc} {days}");
        }
    }

    #[test]
    fn tells_the_failures_apart() {
        assert!(compiler_crashed(&lines("x.c:1: internal compiler error: Segmentation fault")));
        assert!(network_failed(&lines("curl: (6) Could not resolve host: github.com")));
        assert!(network_failed(&lines("fatal: unable to access 'x': Failed to connect to github.com port 443")));
        assert!(!network_failed(&lines("curl: (22) The requested URL returned error: 404")));
        assert_eq!(
            blocking_files(&lines("foo: /usr/bin/b exists in filesystem\nfoo: /usr/bin/a exists in filesystem (owned by x)\nok")),
            ["/usr/bin/a", "/usr/bin/b"]
        );
    }

    #[test]
    fn checks_what_a_repository_builds() {
        let info = "pkgbase = surge-cli\n\tpkgver = 1\n\npkgname = surge\n";
        assert!(builds(info, "surge") && !builds(info, "surge-cli"));
    }
}
