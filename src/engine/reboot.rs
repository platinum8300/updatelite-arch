//! Whether the system has to be restarted.
//!
//! Several independent signs, any of which is enough: relying on only one misses cases.

use std::os::unix::fs::MetadataExt;

use super::localdb::{self, Action};
use crate::config::Config;
use crate::sys::Sys;
use crate::t;

fn running_kernel(sys: &Sys) -> Option<String> {
    std::fs::read_to_string(sys.at("/proc/sys/kernel/osrelease")).ok().map(|s| s.trim().to_string())
}

/// The package of the kernel in use. Each kernel leaves its name next to its modules.
pub fn running_kernel_package(sys: &Sys) -> Option<String> {
    let file = sys.at("/usr/lib/modules").join(running_kernel(sys)?).join("pkgbase");
    std::fs::read_to_string(file).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn boot_time(sys: &Sys) -> Option<i64> {
    let stat = std::fs::read_to_string(sys.at("/proc/stat")).ok()?;
    stat.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse().ok()
}

/// Reasons to restart. Empty when there are none. `output` is what pacman printed.
pub fn reasons(sys: &Sys, cfg: &Config, output: &[String]) -> Vec<String> {
    let mut why = Vec::new();
    // The distribution's own rule: CachyOS has a hook that says so.
    let said = |l: &String| {
        let l = l.to_lowercase();
        l.find("reboot").is_some_and(|i| ["recommended", "required", "needed"].iter().any(|w| l[i..].find(w).is_some_and(|j| j < 50)))
    };
    if output.iter().any(said) {
        why.push(t!("the distribution recommends it", "lo recomienda la distribución"));
    }
    if let Some(kernel) = running_kernel(sys) {
        let modules = sys.at("/usr/lib/modules");
        match running_kernel_package(sys) {
            None => why.push(t!("the kernel in use is no longer installed ({kernel})", "el kernel en uso ya no está instalado ({kernel})")),
            Some(package) => {
                // Some keep the modules of the kernel in use until the next start. Then the new
                // version is in another folder, with the same package name.
                let newer = std::fs::read_dir(modules).into_iter().flatten().flatten().find(|e| {
                    e.file_name() != kernel.as_str() && std::fs::read_to_string(e.path().join("pkgbase")).is_ok_and(|p| p.trim() == package)
                });
                if let Some(n) = newer {
                    let n = n.file_name().to_string_lossy().into_owned();
                    why.push(t!("there is a new version of the kernel in use ({n})", "hay una versión nueva del kernel en uso ({n})"));
                }
            }
        }
    }
    let Some(boot) = boot_time(sys) else { return why };
    // The change time tells when the file was put there: the modification time is the archive's.
    let replaced = |p: &str| sys.at(p).metadata().is_ok_and(|m| m.ctime() > boot);
    for (path, name) in [("/usr/lib/systemd/systemd", "systemd"), ("/usr/lib/libc.so.6", "glibc")] {
        if replaced(path) {
            why.push(t!("{name} was updated after the last start", "{name} se actualizó después del último arranque"));
        }
    }
    if why.is_empty() {
        let changed =
            |e: &localdb::Entry| e.action == Action::Upgraded && e.when.timestamp() > boot && cfg.pacman.critical.contains(&e.change.name);
        if let Some(e) = localdb::log_since(sys, 0).into_iter().rev().find(changed) {
            let name = e.change.name;
            why.push(t!("{name} was updated after the last start", "{name} se actualizó después del último arranque"));
        }
    }
    why
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    /// A system started long after every file in it was written.
    fn machine(d: &Path, kernel: &str, folders: &[(&str, &str)], boot: i64) -> Sys {
        fs::create_dir_all(d.join("proc/sys/kernel")).unwrap();
        fs::create_dir_all(d.join("var/log")).unwrap();
        fs::write(d.join("proc/sys/kernel/osrelease"), format!("{kernel}\n")).unwrap();
        fs::write(d.join("proc/stat"), format!("cpu 1 2\nbtime {boot}\n")).unwrap();
        for (folder, package) in folders {
            fs::create_dir_all(d.join("usr/lib/modules").join(folder)).unwrap();
            fs::write(d.join("usr/lib/modules").join(folder).join("pkgbase"), format!("{package}\n")).unwrap();
        }
        Sys { root: d.into(), ..Sys::real() }
    }

    const LATER: i64 = 4_000_000_000;

    #[test]
    fn a_kernel_in_place_needs_nothing() {
        // On plain Arch the version in `uname -r` and the package's are written differently, which
        // the Bash version took for a change on every run.
        for (kernel, package) in [("7.4.1-arch1-1", "linux"), ("7.4.0-6-cachyos", "linux-cachyos"), ("7.4.1-zen1-1-zen", "linux-zen")] {
            let d = tempfile::tempdir().unwrap();
            let s = machine(d.path(), kernel, &[(kernel, package), ("6.1.1-1-lts", "linux-lts")], LATER);
            assert_eq!(running_kernel_package(&s).as_deref(), Some(package));
            assert_eq!(reasons(&s, &Config::default(), &[]), Vec::<String>::new(), "{kernel}");
        }
    }

    #[test]
    fn a_kernel_that_changed_does() {
        let d = tempfile::tempdir().unwrap();
        let s = machine(d.path(), "7.4.0-6-cachyos", &[("7.4.1-1-cachyos", "linux-cachyos")], LATER);
        assert!(reasons(&s, &Config::default(), &[])[0].contains("7.4.0-6-cachyos"));
        let d = tempfile::tempdir().unwrap();
        let s = machine(d.path(), "7.4.0-6-cachyos", &[("7.4.0-6-cachyos", "linux-cachyos"), ("7.4.1-1-cachyos", "linux-cachyos")], LATER);
        assert!(reasons(&s, &Config::default(), &[])[0].contains("7.4.1-1-cachyos"));
    }

    #[test]
    fn listens_to_the_hook_and_to_the_log() {
        let d = tempfile::tempdir().unwrap();
        let s = machine(d.path(), "k", &[("k", "linux")], 1_700_000_000);
        let hook = "==> INFO: Reboot is recommended due to the upgrade of core system package(s).".to_string();
        assert_eq!(reasons(&s, &Config::default(), &[hook]).len(), 1);
        assert!(reasons(&s, &Config::default(), &["reboot.service was updated".into()]).is_empty());
        fs::write(
            d.path().join("var/log/pacman.log"),
            "[2020-01-01T00:00:00+0000] [ALPM] upgraded mesa (1 -> 2)\n[2026-01-01T00:00:00+0000] [ALPM] upgraded nano (1 -> 2)\n",
        )
        .unwrap();
        assert!(reasons(&s, &Config::default(), &[]).is_empty());
        fs::write(d.path().join("var/log/pacman.log"), "[2026-01-01T00:00:00+0000] [ALPM] upgraded mesa (1 -> 2)\n").unwrap();
        assert!(reasons(&s, &Config::default(), &[])[0].contains("mesa"));
        // Files written now, in a system started before that.
        fs::write(d.path().join("usr/lib/libc.so.6"), "").unwrap();
        assert!(reasons(&s, &Config::default(), &[])[0].contains("glibc"));
    }
}
