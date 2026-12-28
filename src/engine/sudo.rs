//! Running as root.
//!
//! Every command gets its own terminal, and sudo remembers the password per terminal, so asking
//! once with `sudo -v` is not enough. When a password is needed it is kept in memory for the run,
//! handed to sudo each time it asks, and wiped at the end. It never reaches a command line, the
//! environment or the log.

use std::sync::Arc;

use crate::sys::{Cmd, Out, Sys};

/// What sudo prints when it wants the password, so it can be told from anything else a command
/// says. It travels in `SUDO_PROMPT`, so it also reaches the sudo that paru and makepkg call.
pub const MARK: &str = "[updatelite:sudo]";

/// A password that is wiped from memory when it is no longer used, and does not print itself.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Vec<u8>);

impl Secret {
    pub fn new(text: String) -> Secret {
        Secret(text.into_bytes())
    }

    /// The password and a line feed, the way sudo reads it.
    pub fn line(&self) -> Secret {
        let mut v = Vec::with_capacity(self.0.len() + 1);
        v.extend_from_slice(&self.0);
        v.push(b'\n');
        Secret(v)
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        self.0.fill(0);
        std::hint::black_box(&self.0);
    }
}

/// How this user becomes root.
#[derive(Clone, Debug, Default)]
pub struct Sudo {
    pub password: Option<Arc<Secret>>,
}

impl Sudo {
    /// Whether sudo works without a password. `-k` leaves aside one typed a moment ago in this
    /// terminal, which would be of no use in the others.
    pub fn is_free(sys: &Sys) -> bool {
        sys.cmd("sudo").args(["-k", "-n", "true"]).capture().ok()
    }

    pub fn accepts(sys: &Sys, password: &Secret) -> bool {
        sys.cmd("sudo").args(["-k", "-S", "-p", "", "true"]).capture_with(password.line().bytes()).ok()
    }

    /// `name` as root, for a command that runs in a terminal. The name goes bare: sudoers rules
    /// and `secure_path` are sudo's business.
    pub fn cmd(sys: &Sys, name: &str) -> Cmd {
        sys.cmd("sudo").arg(name)
    }

    /// Runs `name` as root without showing it.
    pub fn capture(&self, sys: &Sys, name: &str, args: &[&str]) -> Out {
        match &self.password {
            None => sys.cmd("sudo").args(["-n", name]).args(args).capture(),
            Some(p) => sys.cmd("sudo").args(["-S", "-p", "", name]).args(args).capture_with(p.line().bytes()),
        }
    }
}
