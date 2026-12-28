//! The installer, in a home of its own and with the network made up.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

struct Home(tempfile::TempDir);

impl Home {
    fn new() -> Home {
        let h = Home(tempfile::tempdir().unwrap());
        fs::create_dir_all(h.at("bin")).unwrap();
        fs::create_dir_all(h.at("target/release")).unwrap();
        // What cargo would leave, and a cargo that does nothing but say that it was called.
        fs::copy(env!("CARGO_BIN_EXE_updatelite"), h.at("target/release/updatelite")).unwrap();
        h.script("bin/cargo", "echo built >> \"$HOME/cargo\"");
        h.script("bin/pacman", "exit 1");
        h.script("bin/sudo", "echo \"$*\" >> \"$HOME/sudo\"");
        h.script("bin/curl", "exit 22");
        for tool in ["paru", "checkupdates"] {
            h.script(&format!("bin/{tool}"), "exit 0");
        }
        h
    }

    fn at(&self, p: &str) -> PathBuf {
        self.0.path().join(p)
    }

    fn script(&self, p: &str, text: &str) {
        fs::create_dir_all(self.at(p).parent().unwrap()).unwrap();
        fs::write(self.at(p), format!("#!/bin/bash\n{text}\n")).unwrap();
        fs::set_permissions(self.at(p), fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn run(&self, script: &str, args: &[&str], typed: &str) -> (bool, String) {
        let mut c = Command::new("bash");
        c.arg(Path::new(env!("CARGO_MANIFEST_DIR")).join(script)).args(args).env_clear();
        c.env("HOME", self.0.path()).env("PATH", format!("{}:/usr/bin:/bin", self.at("bin").display()));
        c.env("CARGO_TARGET_DIR", self.at("target")).env("LANG", "C");
        let mut child = c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), typed.as_bytes()).unwrap();
        let o = child.wait_with_output().unwrap();
        (o.status.success(), format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr)))
    }

    /// A release whose checksum is right, or is not.
    fn publish(&self, honest: bool) {
        fs::copy(env!("CARGO_BIN_EXE_updatelite"), self.at("asset")).unwrap();
        let sum = if honest {
            "$(sha256sum \"$HOME/asset\" | cut -d' ' -f1)"
        } else {
            "0000000000000000000000000000000000000000000000000000000000000000"
        };
        self.script(
            "bin/curl",
            &format!("while [ $# -gt 1 ]; do [ \"$1\" = -o ] && to=$2; shift; done\necho \"$1\" >> \"$HOME/urls\"\ncase $1 in *.sha256) echo \"{sum}  updatelite-x86_64-linux\" > \"$to\" ;; *) cp \"$HOME/asset\" \"$to\" ;; esac"),
        );
    }
}

const COMPLETIONS: [&str; 3] = [
    ".local/share/fish/vendor_completions.d/updatelite.fish",
    ".local/share/bash-completion/completions/updatelite",
    ".local/share/zsh/site-functions/_updatelite",
];

#[test]
fn takes_the_release_when_it_is_whole() {
    let h = Home::new();
    h.publish(true);
    let (ok, said) = h.run("install.sh", &[], "");
    assert!(ok, "{said}");
    assert!(!h.at("cargo").exists() && h.at(".local/bin/updatelite").exists());
    assert!(fs::read_to_string(h.at("urls")).unwrap().contains(concat!(
        "/releases/download/v",
        env!("CARGO_PKG_VERSION"),
        "/updatelite-x86_64-linux\n"
    )));
    for c in COMPLETIONS {
        assert!(fs::read_to_string(h.at(c)).unwrap().contains("retry-failed"), "{c}");
    }
    assert!(!h.at("sudo").exists(), "nothing was missing");
}

#[test]
fn builds_it_when_there_is_no_release_or_it_is_not_whole() {
    let h = Home::new();
    let (ok, said) = h.run("install.sh", &[], "");
    assert!(ok && h.at("cargo").exists() && h.at(".local/bin/updatelite").exists(), "{said}");

    let h = Home::new();
    h.publish(false);
    let (ok, said) = h.run("install.sh", &[], "");
    assert!(ok && h.at("cargo").exists() && said.contains("does not match its SHA-256"), "{said}");
}

#[test]
fn the_version_in_bash_steps_aside() {
    let h = Home::new();
    h.script(".local/bin/updatelite", "echo old");
    let fish = ".config/fish/conf.d/updatelite.fish";
    fs::create_dir_all(h.at(fish).parent().unwrap()).unwrap();
    fs::write(h.at(fish), "# updateLITE Arch Edition - fish shell integration\nfunction updatelite\nend\n").unwrap();
    for _ in 0..2 {
        let (ok, said) = h.run("install.sh", &[], "");
        assert!(ok, "{said}");
        assert!(fs::read_to_string(h.at(".local/bin/updatelite-bash")).unwrap().contains("echo old"));
    }
    assert!(!h.at(fish).exists());
}

#[test]
fn asks_pacman_only_for_what_is_missing() {
    let h = Home::new();
    h.script("bin/pacman", "[ \"$*\" = '-Si paru' ]");
    fs::remove_file(h.at("bin/paru")).unwrap();
    // The real one, further down the PATH, would do.
    if !Path::new("/usr/bin/paru").exists() {
        assert!(h.run("install.sh", &[], "").0);
        assert_eq!(fs::read_to_string(h.at("sudo")).unwrap(), "pacman -S --needed --noconfirm paru\n");
    }
    let (ok, said) = h.run("install.sh", &["--what"], "");
    assert!(!ok && said.contains("Usage"));
}

#[test]
fn uninstalls_and_asks_about_what_is_the_users() {
    let h = Home::new();
    assert!(h.run("install.sh", &[], "").0);
    for d in [".config/updatelite", ".local/state/updatelite", ".cache/updatelite"] {
        fs::create_dir_all(h.at(d)).unwrap();
    }
    assert!(h.run("uninstall.sh", &[], "").0);
    assert!(h.at(".local/bin/updatelite").exists(), "silence is a no");
    assert!(h.run("uninstall.sh", &[], "y\nn\ny\n").0);
    assert!(!h.at(".local/bin/updatelite").exists() && COMPLETIONS.iter().all(|c| !h.at(c).exists()));
    assert_eq!((h.at(".config/updatelite").exists(), h.at(".local/state/updatelite").exists()), (true, false));
}
