//! What is done to the system, with no idea of how it is shown.
//!
//! The engine runs in its own thread and tells what happens through [`Event`]s. The interface and
//! the plain text mode are two readers of the same story.

pub mod aur;
pub mod aurbuild;
pub mod aurscan;
pub mod check;
pub mod cleanup;
pub mod firmware;
pub mod flatpak;
pub mod localdb;
pub mod news;
pub mod pacman;
pub mod pacnew;
pub mod prefer;
pub mod prompts;
pub mod pty;
pub mod reboot;
pub mod run;
pub mod services;
pub mod snapshots;
pub mod sudo;
pub mod term;

use std::path::PathBuf;
use std::sync::mpsc::Sender;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

use crate::t;
use prompts::{Answer, Question};
use sudo::Secret;

/// The stages of a run, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Repos,
    Aur,
    Flatpak,
    Firmware,
    Cleanup,
    Checks,
}

impl Phase {
    pub const ALL: [Phase; 6] = [Phase::Repos, Phase::Aur, Phase::Flatpak, Phase::Firmware, Phase::Cleanup, Phase::Checks];

    pub fn name(self) -> String {
        match self {
            Phase::Repos => t!("Repositories", "Repositorios"),
            Phase::Aur => "AUR".into(),
            Phase::Flatpak => "Flatpak".into(),
            Phase::Firmware => "Firmware".into(),
            Phase::Cleanup => t!("Cleanup", "Limpieza"),
            Phase::Checks => t!("Checks", "Comprobaciones"),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "is", content = "why")]
pub enum Status {
    Waiting,
    Running,
    Done,
    Failed(String),
    Skipped(String),
}

/// What is looked at before proposing anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Check {
    Repos,
    Aur,
    Flatpak,
    Firmware,
    Orphans,
    Cleanup,
    Pacnew,
    News,
}

impl Check {
    pub fn name(self) -> String {
        match self {
            Check::Repos => t!("repositories", "repositorios"),
            Check::Aur => "AUR".into(),
            Check::Flatpak => "Flatpak".into(),
            Check::Firmware => "firmware".into(),
            Check::Orphans => t!("orphans", "huérfanos"),
            Check::Cleanup => t!("cache", "caché"),
            Check::Pacnew => ".pacnew".into(),
            Check::News => t!("news", "noticias"),
        }
    }
}

/// Something with a newer version.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub name: String,
    pub old: String,
    pub new: String,
    /// Repository, or package base for the AUR, or application id for Flatpak.
    pub source: String,
    pub size: Option<u64>,
    pub selected: bool,
    /// Why it is not going to be updated.
    pub hold: Option<String>,
    /// The hold can be lifted for this run.
    pub can_force: bool,
    /// Something worth knowing about it.
    pub note: Option<String>,
    /// The AUR commit that was reviewed.
    pub commit: Option<String>,
    /// The installed package that goes away for this one, which came from the AUR. It has the same
    /// name when only the version changes.
    pub instead: Option<String>,
    /// It is written while the computer starts, so it is never ticked by itself.
    pub restart: bool,
}

impl Item {
    /// Not installed yet: it comes with the update.
    pub fn is_new(&self) -> bool {
        self.old.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Orphan {
    pub name: String,
    pub version: String,
    pub size: u64,
    pub description: String,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waste {
    /// What pacman's cache would free.
    pub cache: u64,
    pub journal: u64,
    /// Name and bytes that would go, by user cache.
    pub user: Vec<(String, u64)>,
}

/// What a run would do. The user can untick parts of it before it starts.
#[derive(Clone, Debug, Default)]
pub struct Preview {
    pub phases: Vec<Phase>,
    /// Phases the user turned off for this run.
    pub off: Vec<Phase>,
    pub repos: Vec<Item>,
    pub aur: Vec<Item>,
    pub flatpak: Vec<Item>,
    pub firmware: Vec<Item>,
    pub orphans: Vec<Orphan>,
    pub waste: Waste,
    pub news: Vec<news::News>,
    pub pacnew: Vec<PathBuf>,
    /// Checks that could not be made, and why.
    pub problems: Vec<(Check, String)>,
    /// Things to know before starting.
    pub notices: Vec<String>,
    /// Days since the mirrors were ranked, when they are going to be ranked again.
    pub mirrors: Option<u64>,
    /// Another program holds pacman's database.
    pub locked: Option<String>,
}

impl Preview {
    pub fn items(&self, phase: Phase) -> &[Item] {
        match phase {
            Phase::Repos => &self.repos,
            Phase::Aur => &self.aur,
            Phase::Flatpak => &self.flatpak,
            Phase::Firmware => &self.firmware,
            Phase::Cleanup | Phase::Checks => &[],
        }
    }

    pub fn items_mut(&mut self, phase: Phase) -> Option<&mut Vec<Item>> {
        match phase {
            Phase::Repos => Some(&mut self.repos),
            Phase::Aur => Some(&mut self.aur),
            Phase::Flatpak => Some(&mut self.flatpak),
            Phase::Firmware => Some(&mut self.firmware),
            Phase::Cleanup | Phase::Checks => None,
        }
    }

    pub fn chosen(&self, phase: Phase) -> impl Iterator<Item = &Item> {
        self.items(phase).iter().filter(|i| i.selected)
    }

    pub fn updates(&self) -> usize {
        Phase::ALL.iter().filter(|p| !self.off.contains(p)).map(|p| self.chosen(*p).count()).sum()
    }

    pub fn download(&self) -> u64 {
        if self.off.contains(&Phase::Repos) { 0 } else { self.chosen(Phase::Repos).filter_map(|i| i.size).sum() }
    }

    pub fn unread_news(&self) -> impl Iterator<Item = &news::News> {
        self.news.iter().filter(|n| n.fresh)
    }

    /// The user left repository packages out, which Arch does not support.
    pub fn is_partial(&self) -> bool {
        !self.off.contains(&Phase::Repos) && self.repos.iter().any(|i| !i.selected && i.hold.is_none() && i.instead.is_none())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Downloading(u8),
    Downloaded,
    Working(u8),
    Building,
    Done,
    Failed(String),
    Held(String),
}

#[derive(Debug)]
pub enum Event {
    Checking(Check),
    /// A check ended: what it found, in a few words, or why it could not be made.
    Checked(Check, Result<String, String>),
    Ready(Box<Preview>),
    Phase(Phase, Status),
    /// What the current phase is doing.
    Step(String),
    /// How far the current phase is, from 0 to 1.
    Advance(f64),
    Package(Phase, String, Progress),
    /// Packages the transaction brings that the preview did not list.
    Extra(Phase, Vec<Item>),
    /// Line number and the text it has now.
    Log(usize, String),
    Notice(String),
    Ask(Question, Sender<Answer>),
    /// sudo needs the password. True when the previous one was wrong.
    Password(bool, Sender<Option<Secret>>),
    /// The run could not start.
    Refused(String),
    Finished(Box<Report>),
}

/// One package that changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub old: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub new: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Freed {
    pub cache: u64,
    pub journal: u64,
    pub user: u64,
}

impl Freed {
    pub fn total(&self) -> u64 {
        self.cache + self.journal + self.user
    }
}

/// How a run went. This is also what the history keeps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub version: String,
    pub start: DateTime<Local>,
    pub end: DateTime<Local>,
    pub phases: Vec<(Phase, Status)>,
    #[serde(default)]
    pub repos: Vec<Change>,
    #[serde(default)]
    pub aur: Vec<Change>,
    #[serde(default)]
    pub flatpak: Vec<Change>,
    #[serde(default)]
    pub firmware: Vec<Change>,
    #[serde(default)]
    pub removed: Vec<Change>,
    /// AUR packages that failed or were held back, and why.
    #[serde(default)]
    pub held: Vec<(String, String)>,
    #[serde(default)]
    pub freed: Freed,
    #[serde(default)]
    pub reboot: Vec<String>,
    #[serde(default)]
    pub services: Vec<String>,
    #[serde(default)]
    pub snapshots: Option<snapshots::Pair>,
    #[serde(default)]
    pub pacnew: usize,
    #[serde(default)]
    pub notes: Vec<String>,
    /// The user stopped it before the end.
    #[serde(default)]
    pub stopped: bool,
    #[serde(default)]
    pub log: PathBuf,
}

impl Report {
    pub fn new() -> Report {
        let now = Local::now();
        Report {
            version: env!("CARGO_PKG_VERSION").into(),
            start: now,
            end: now,
            phases: vec![],
            repos: vec![],
            aur: vec![],
            flatpak: vec![],
            firmware: vec![],
            removed: vec![],
            held: vec![],
            freed: Freed::default(),
            reboot: vec![],
            services: vec![],
            snapshots: None,
            pacnew: 0,
            notes: vec![],
            stopped: false,
            log: PathBuf::new(),
        }
    }

    pub fn failures(&self) -> impl Iterator<Item = (Phase, &str)> {
        self.phases.iter().filter_map(|(p, s)| match s {
            Status::Failed(why) => Some((*p, why.as_str())),
            _ => None,
        })
    }

    pub fn ok(&self) -> bool {
        self.failures().next().is_none()
    }

    pub fn updated(&self) -> usize {
        self.repos.len() + self.aur.len() + self.flatpak.len() + self.firmware.len()
    }

    pub fn seconds(&self) -> i64 {
        (self.end - self.start).num_seconds()
    }
}

impl Default for Report {
    fn default() -> Self {
        Report::new()
    }
}
