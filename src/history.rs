//! What was done before: a line per run, and pacman's own log for everything older.

use std::io::Write;
use std::path::PathBuf;

use crate::engine::Report;
use crate::engine::localdb::{self, Entry};
use crate::sys::Sys;

fn file(sys: &Sys) -> PathBuf {
    sys.state.join("history.jsonl")
}

pub fn add(sys: &Sys, r: &Report) -> std::io::Result<()> {
    std::fs::create_dir_all(&sys.state)?;
    let mut f = std::fs::File::options().create(true).append(true).open(file(sys))?;
    writeln!(f, "{}", serde_json::to_string(r)?)
}

/// The runs, newest first. A line that cannot be read, cut short by a power failure, is skipped.
pub fn runs(sys: &Sys) -> Vec<Report> {
    let text = std::fs::read_to_string(file(sys)).unwrap_or_default();
    text.lines().rev().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Everything pacman did to the packages whose name contains `text`, newest first.
pub fn search(sys: &Sys, text: &str) -> Vec<Entry> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return vec![];
    }
    let mut all: Vec<Entry> = localdb::log_since(sys, 0).into_iter().filter(|e| e.change.name.to_lowercase().contains(&text)).collect();
    all.reverse();
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Change, Phase, Status};

    #[test]
    fn keeps_every_run() {
        let d = tempfile::tempdir().unwrap();
        let sys = Sys { state: d.path().join("s"), ..Sys::real() };
        assert!(runs(&sys).is_empty());
        let mut r = Report::new();
        r.repos.push(Change { name: "a".into(), old: "1".into(), new: "2".into() });
        r.phases = vec![(Phase::Repos, Status::Done), (Phase::Aur, Status::Failed("x".into()))];
        add(&sys, &r).unwrap();
        std::fs::File::options().append(true).open(file(&sys)).unwrap().write_all(b"{\"version\":\"3\",\"sta\n").unwrap();
        let mut second = r.clone();
        second.version = "9".into();
        add(&sys, &second).unwrap();
        let all = runs(&sys);
        assert_eq!((all.len(), all[0].version.as_str(), &all[1]), (2, "9", &r));
        assert!(!all[1].ok());
    }
}
