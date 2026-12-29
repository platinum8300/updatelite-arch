//! What is installed, read from pacman's local database, and what pacman has done, from its log.

use std::collections::HashMap;
use std::path::PathBuf;

use chrono::{DateTime, FixedOffset};

use super::Change;
use crate::sys::Sys;

/// The fields of a package's `desc` file that are of use here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Installed {
    pub name: String,
    pub version: String,
    pub base: String,
    pub description: String,
    pub size: u64,
    pub packager: String,
    pub provides: Vec<String>,
    /// It has the signature of a repository. What is built here has none.
    pub signed: bool,
    /// It was installed because another package needed it.
    pub dependency: bool,
}

fn folder(sys: &Sys) -> PathBuf {
    let said = sys.cmd("pacman-conf").arg("DBPath").capture();
    let path = if said.ok() { said.out.trim().to_string() } else { String::new() };
    if path.is_empty() { sys.at("/var/lib/pacman/local") } else { sys.at(&path).join("local") }
}

/// Every installed package, by name.
///
/// AUR repositories are named after the package base, not the package. The two often match, which
/// hides the difference until they do not: `surge` is built from `surge-cli.git`, while `surge.git`
/// holds an unrelated synthesizer. No pacman query shows the base, so the files are read directly.
pub fn installed(sys: &Sys) -> HashMap<String, Installed> {
    let entries = std::fs::read_dir(folder(sys)).into_iter().flatten().flatten();
    entries
        .filter_map(|e| std::fs::read_to_string(e.path().join("desc")).ok())
        .map(|t| read_desc(&t))
        .map(|p| (p.name.clone(), p))
        .collect()
}

fn read_desc(text: &str) -> Installed {
    let mut p = Installed::default();
    let mut lines = text.lines();
    while let Some(l) = lines.next() {
        let mut value = || lines.next().unwrap_or("").to_string();
        match l {
            "%NAME%" => p.name = value(),
            "%VERSION%" => p.version = value(),
            "%BASE%" => p.base = value(),
            "%DESC%" => p.description = value(),
            "%SIZE%" => p.size = value().parse().unwrap_or(0),
            "%PACKAGER%" => p.packager = value(),
            "%REASON%" => p.dependency = value() == "1",
            "%VALIDATION%" => p.signed = lines.by_ref().take_while(|l| !l.is_empty()).any(|l| l == "pgp"),
            "%PROVIDES%" => {
                let names = lines.by_ref().take_while(|l| !l.is_empty());
                p.provides = names.map(|l| l.split(['<', '>', '=']).next().unwrap_or("").into()).collect();
            }
            _ => {}
        }
    }
    if p.base.is_empty() {
        p.base = p.name.clone();
    }
    p
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Upgraded,
    Installed,
    Removed,
    Downgraded,
    Reinstalled,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub when: DateTime<FixedOffset>,
    pub action: Action,
    pub change: Change,
}

/// `[2026-12-28T23:31:36+0100] [ALPM] upgraded alpha (1.0-1 -> 2.0-1)`
pub fn read_entry(line: &str) -> Option<Entry> {
    let (when, rest) = line.strip_prefix('[')?.split_once("] [ALPM] ")?;
    let mut words = rest.splitn(3, ' ');
    let action = match words.next()? {
        "upgraded" => Action::Upgraded,
        "installed" => Action::Installed,
        "removed" => Action::Removed,
        "downgraded" => Action::Downgraded,
        "reinstalled" => Action::Reinstalled,
        _ => return None,
    };
    let name = words.next()?.to_string();
    let versions = words.next()?.trim().strip_prefix('(')?.strip_suffix(')')?;
    let (old, new) = match (action, versions.split_once(" -> ")) {
        (_, Some((a, b))) => (a, b),
        (Action::Removed, None) => (versions, ""),
        (_, None) => ("", versions),
    };
    Some(Entry {
        when: DateTime::parse_from_str(when, "%Y-%m-%dT%H:%M:%S%z").ok()?,
        action,
        change: Change { name, old: old.into(), new: new.into() },
    })
}

pub fn log_path(sys: &Sys) -> PathBuf {
    sys.at("/var/log/pacman.log")
}

pub fn log_size(sys: &Sys) -> u64 {
    log_path(sys).metadata().map_or(0, |m| m.len())
}

/// What pacman's log says from a position on.
pub fn log_since(sys: &Sys, from: u64) -> Vec<Entry> {
    // Read as bytes: package scripts can write anything there.
    let bytes = std::fs::read(log_path(sys)).unwrap_or_default();
    // Shorter than before means it was rotated, and then all of it is new.
    let from = if from <= bytes.len() as u64 { from as usize } else { 0 };
    String::from_utf8_lossy(&bytes[from..]).lines().filter_map(read_entry).collect()
}

/// When the last full upgrade started, which is how old the user's idea of the news is.
pub fn last_upgrade(sys: &Sys) -> Option<DateTime<FixedOffset>> {
    let bytes = std::fs::read(log_path(sys)).ok()?;
    let text = String::from_utf8_lossy(&bytes);
    let line = text.lines().rfind(|l| l.contains("[PACMAN] starting full system upgrade"))?;
    DateTime::parse_from_str(line.strip_prefix('[')?.split(']').next()?, "%Y-%m-%dT%H:%M:%S%z").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_base_of_a_package() {
        let p = read_desc("%NAME%\nsurge\n\n%VERSION%\n1.2-1\n\n%BASE%\nsurge-cli\n\n%DESC%\nA thing\n\n%SIZE%\n2048\n");
        assert_eq!(
            p,
            Installed {
                name: "surge".into(),
                version: "1.2-1".into(),
                base: "surge-cli".into(),
                description: "A thing".into(),
                size: 2048,
                ..Installed::default()
            }
        );
        assert_eq!(read_desc("%NAME%\nx\n").base, "x");
    }

    #[test]
    fn reads_the_log_of_pacman() {
        let e = |l: &str| read_entry(l).unwrap();
        let up = e("[2026-12-28T23:31:36+0100] [ALPM] upgraded alpha (1.0-1 -> 2.0-1)");
        assert_eq!((up.action, up.change.old.as_str(), up.change.new.as_str()), (Action::Upgraded, "1.0-1", "2.0-1"));
        assert_eq!(e("[2026-12-28T23:31:36+0100] [ALPM] removed victim (1.0-1)").change.old, "1.0-1");
        assert_eq!(e("[2026-12-28T23:31:36+0100] [ALPM] installed bully (1:1.0-1)").change.new, "1:1.0-1");
        for l in [
            "",
            "[2026-12-28T23:31:36+0100] [ALPM] transaction completed",
            "[2026-12-28T23:31:36+0100] [ALPM-SCRIPTLET] installed x (1)",
            "[bad] [ALPM] installed x (1)",
        ] {
            assert_eq!(read_entry(l), None, "{l}");
        }
    }

    #[test]
    fn reads_only_what_is_new_in_the_log() {
        let d = tempfile::tempdir().unwrap();
        let sys = Sys { root: d.path().into(), ..Sys::real() };
        assert_eq!((log_size(&sys), log_since(&sys, 0).len(), last_upgrade(&sys)), (0, 0, None));
        std::fs::create_dir_all(d.path().join("var/log")).unwrap();
        let old = "[2026-12-27T10:00:00+0100] [PACMAN] starting full system upgrade\n[2026-12-27T10:00:00+0100] [ALPM] installed a (1-1)\n";
        std::fs::write(log_path(&sys), old).unwrap();
        let from = log_size(&sys);
        std::fs::write(log_path(&sys), old.to_string() + "[2026-12-28T10:00:00+0100] [ALPM] installed b (1-1)\n").unwrap();
        assert_eq!(log_since(&sys, from).iter().map(|e| e.change.name.as_str()).collect::<Vec<_>>(), ["b"]);
        assert_eq!(log_since(&sys, 1 << 40).len(), 2);
        assert_eq!(last_upgrade(&sys).unwrap().to_rfc3339(), "2026-12-27T10:00:00+01:00");
    }
}
