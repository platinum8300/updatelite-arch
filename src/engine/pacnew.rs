//! The `.pacnew` files: new default configurations pacman leaves next to the ones the user changed.
//!
//! Nothing here decides anything. The user compares and chooses, file by file.

use std::path::{Path, PathBuf};

use super::sudo::Sudo;
use crate::sys::{Out, Sys};
use crate::t;

/// Files pending, such as `/etc/pacman.conf.pacnew`.
pub fn pending(sys: &Sys) -> Result<Vec<PathBuf>, String> {
    if !sys.has("pacdiff") {
        return Err(t!("install pacman-contrib to look for .pacnew files", "instala pacman-contrib para buscar ficheros .pacnew"));
    }
    let o = sys.cmd("pacdiff").arg("-o").capture();
    if !o.ok() {
        return Err(o.complaint());
    }
    let mut all: Vec<PathBuf> = o.out.lines().filter(|l| l.starts_with('/')).map(PathBuf::from).collect();
    all.sort();
    all.dedup();
    Ok(all)
}

/// The file in use that goes with a pending one: the same path without the last ending.
pub fn in_use(pending: &Path) -> PathBuf {
    pending.with_extension("")
}

/// Whether the computer needs this file to start. A default one knows nothing of an encrypted
/// disk, for instance.
pub fn boots(in_use: &Path) -> bool {
    const FILES: [&str; 9] = [
        "/etc/mkinitcpio.conf",
        "/etc/mkinitcpio.d",
        "/etc/dracut.conf",
        "/etc/fstab",
        "/etc/crypttab",
        "/etc/kernel",
        "/etc/default/grub",
        "/etc/default/limine",
        "/boot",
    ];
    FILES.iter().any(|f| in_use.starts_with(f))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Same(String),
    /// Only in the file in use.
    Mine(String),
    /// Only in the new one.
    New(String),
    Skip,
}

/// The differences, with three lines around each one. Both files are read as they are, and through
/// sudo when they are private.
pub fn diff(sys: &Sys, sudo: &Sudo, pending: &Path) -> Result<Vec<Line>, String> {
    let (a, b) = (in_use(pending), pending.to_path_buf());
    let args = ["-U3", "--", &a.to_string_lossy(), &b.to_string_lossy()].map(str::to_string);
    let mut o = sys.cmd("diff").args(&args).capture();
    if o.code == 2 && (a.exists() || sudo_needed(&a)) {
        o = sudo.capture(sys, "diff", &args.iter().map(String::as_str).collect::<Vec<_>>());
    }
    match o.code {
        0 | 1 => Ok(read_diff(&o.out)),
        _ => Err(o.complaint()),
    }
}

fn sudo_needed(p: &Path) -> bool {
    p.metadata().is_err_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied)
}

fn read_diff(text: &str) -> Vec<Line> {
    let mut out = Vec::new();
    for l in text.lines().skip_while(|l| !l.starts_with("@@")) {
        let rest = || l[1..].replace('\t', "    ");
        match l.chars().next() {
            Some('@') => {
                if !out.is_empty() {
                    out.push(Line::Skip);
                }
            }
            Some('-') => out.push(Line::Mine(rest())),
            Some('+') => out.push(Line::New(rest())),
            Some(' ') => out.push(Line::Same(rest())),
            _ => {}
        }
    }
    out
}

/// Keeps the file in use and discards the new one.
pub fn keep(sys: &Sys, sudo: &Sudo, pending: &Path) -> Result<(), String> {
    ended(sudo.capture(sys, "rm", &["--", &pending.to_string_lossy()]))
}

/// Puts the new file in place, and leaves a copy of the one in use. Returns the copy.
pub fn replace(sys: &Sys, sudo: &Sudo, pending: &Path) -> Result<PathBuf, String> {
    let mine = in_use(pending);
    let copy = (0..)
        .map(|n| if n == 0 { format!("{}.bak", mine.display()) } else { format!("{}.bak.{n}", mine.display()) })
        .map(PathBuf::from)
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or_default();
    if mine.symlink_metadata().is_ok() {
        ended(sudo.capture(sys, "cp", &["-a", "--", &mine.to_string_lossy(), &copy.to_string_lossy()]))?;
    }
    ended(sudo.capture(sys, "mv", &["-f", "--", &pending.to_string_lossy(), &mine.to_string_lossy()]))?;
    Ok(copy)
}

fn ended(o: Out) -> Result<(), String> {
    if o.ok() { Ok(()) } else { Err(o.complaint()) }
}

/// The command that opens both files side by side.
pub fn editor(sys: &Sys, chosen: Option<String>, pending: &Path) -> Option<crate::sys::Cmd> {
    let wanted = chosen.filter(|e| !e.trim().is_empty());
    let tool = match &wanted {
        Some(e) => e.clone(),
        None => ["nvim -d", "vimdiff", "vim -d"].iter().find(|c| sys.has(c.split(' ').next().unwrap_or(""))).map(|c| c.to_string())?,
    };
    // sudoedit opens copies as the user and puts them back as root, so the editor and its plugins
    // never run as root.
    Some(sys.cmd("sudo").env("SUDO_EDITOR", tool).arg("-e").arg("--").arg(in_use(pending)).arg(pending))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    /// A sudo that runs the command as the same user.
    fn sys(d: &Path) -> Sys {
        let sudo = d.join("sudo");
        fs::write(&sudo, "#!/bin/sh\nshift\nexec \"$@\"\n").unwrap();
        fs::set_permissions(&sudo, fs::Permissions::from_mode(0o755)).unwrap();
        let mut path = d.as_os_str().to_owned();
        path.push(":/usr/bin");
        Sys { path, ..Sys::real() }
    }

    #[test]
    fn compares_and_applies_what_the_user_chooses() {
        let d = tempfile::tempdir().unwrap();
        let s = sys(d.path());
        let (mine, new) = (d.path().join("a.conf"), d.path().join("a.conf.pacnew"));
        assert_eq!(in_use(&new), mine);
        fs::write(&mine, "one\ntwo\n").unwrap();
        fs::write(&new, "one\nthree\n").unwrap();
        assert_eq!(
            diff(&s, &Sudo::default(), &new).unwrap(),
            [Line::Same("one".into()), Line::Mine("two".into()), Line::New("three".into())]
        );

        fs::write(d.path().join("a.conf.bak"), "an older copy").unwrap();
        let copy = replace(&s, &Sudo::default(), &new).unwrap();
        assert_eq!(copy, d.path().join("a.conf.bak.1"));
        assert_eq!(
            (fs::read_to_string(&mine).unwrap().as_str(), fs::read_to_string(&copy).unwrap().as_str(), new.exists()),
            ("one\nthree\n", "one\ntwo\n", false)
        );
        assert_eq!(fs::read_to_string(d.path().join("a.conf.bak")).unwrap(), "an older copy");

        fs::write(&new, "x").unwrap();
        keep(&s, &Sudo::default(), &new).unwrap();
        assert!(!new.exists() && mine.exists());
        assert!(keep(&s, &Sudo::default(), &new).is_err());
    }

    #[test]
    fn far_apart_changes_are_separated() {
        let l = read_diff("--- a\n+++ b\n@@ -1,1 +1,1 @@\n-a\n+b\n@@ -90,1 +90,1 @@\n-c\n\\ No newline at end of file\n+\td\n");
        assert_eq!(l, [Line::Mine("a".into()), Line::New("b".into()), Line::Skip, Line::Mine("c".into()), Line::New("    d".into())]);
    }
}
