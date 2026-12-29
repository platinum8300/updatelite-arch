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

#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Same(String),
    /// Only in the file in use.
    Mine(String),
    /// Only in the new one.
    New(String),
    Skip,
}

/// What would stop working with the new file in the place of the user's, when it can be told.
pub fn stakes(in_use: &Path, diff: &[Line]) -> Option<String> {
    // What a kind of line names in the user's file and not in the new one.
    let lost = |names: fn(&str) -> Vec<String>| -> Vec<String> {
        let new: Vec<String> = diff.iter().filter_map(|l| if let Line::New(s) = l { Some(names(s)) } else { None }).flatten().collect();
        let mine = diff.iter().filter_map(|l| if let Line::Mine(s) = l { Some(names(s)) } else { None }).flatten();
        mine.filter(|x| !new.contains(x)).collect()
    };
    if in_use.file_name().is_some_and(|n| n == "pacman.conf") {
        let repos = lost(|s| s.trim().strip_prefix('[').and_then(|s| s.strip_suffix(']')).map(Into::into).into_iter().collect());
        let list = repos.join(", ");
        return (!repos.is_empty()).then(|| {
            t!(
                "The new one does not have these repositories: {list}. What you installed from them would no longer be updated. Better edit both.",
                "El nuevo no tiene estos repositorios: {list}. Lo que instalaste desde ellos dejaría de actualizarse. Mejor edita los dos."
            )
        });
    }
    const BOOT: [&str; 9] = [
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
    if !BOOT.iter().any(|f| in_use.starts_with(f)) {
        return None;
    }
    let hooks = lost(|s| {
        let list = s.strip_prefix("HOOKS=(").and_then(|s| s.split(')').next()).unwrap_or("");
        list.split_whitespace().map(Into::into).collect()
    });
    let list = hooks.join(", ");
    Some(if hooks.iter().any(|h| h == "encrypt" || h == "sd-encrypt") {
        t!(
            "Yours opens an encrypted disk and the new one does not: with it, the computer would not start. It lacks {list}. Edit both.",
            "El tuyo abre un disco cifrado y el nuevo no: con él, el equipo no arrancaría. Le falta {list}. Edita los dos."
        )
    } else if !hooks.is_empty() {
        t!(
            "The computer needs this file to start, and the new one lacks {list}. Better edit both.",
            "El equipo necesita este fichero para arrancar, y al nuevo le falta {list}. Mejor edita los dos."
        )
    } else {
        t!(
            "The computer needs this file to start. If yours has something of your own, the new one may leave it unable to start. Better edit both.",
            "El equipo necesita este fichero para arrancar. Si el tuyo tiene algo propio, con el nuevo puede no arrancar. Mejor edita los dos."
        )
    })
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

    #[test]
    fn says_what_would_be_lost() {
        let d = |s: &str| {
            let line = |l: &str| if let Some(l) = l.strip_prefix('-') { Line::Mine(l.into()) } else { Line::New(l[1..].into()) };
            s.lines().map(line).collect::<Vec<_>>()
        };
        let say = |f: &str, s: &str| stakes(Path::new(f), &d(s));
        let conf = "-[cachyos]\n-Include = x\n-[multilib]\n+#[multilib]\n-[extra]\n+[extra]";
        assert!(say("/etc/pacman.conf", conf).unwrap().contains("repositories: cachyos, multilib. "));
        assert_eq!(say("/etc/pacman.conf", "-Color\n+#Color"), None);
        let hooks = "-HOOKS=(base plymouth sd-encrypt fsck)\n+HOOKS=(base fsck)\n-#    HOOKS=(old)";
        let text = say("/etc/mkinitcpio.conf", hooks).unwrap();
        assert!(text.contains("would not start") && text.contains("plymouth, sd-encrypt"), "{text}");
        assert!(say("/etc/mkinitcpio.conf", "-HOOKS=(base plymouth)\n+HOOKS=(base)").unwrap().contains("lacks plymouth"));
        assert!(say("/etc/fstab", "-a\n+b").unwrap().contains("something of your own"));
        assert_eq!(say("/etc/locale.gen", "-a\n+b"), None);
    }
}
