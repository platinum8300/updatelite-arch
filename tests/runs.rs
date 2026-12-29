//! Whole runs in a fake system: what is proposed, what is done, and what is told afterwards.

#[path = "common/world.rs"]
mod world;

use std::fs;

use updatelite::engine::prompts::{Answer, Kind};
use updatelite::engine::run::Lock;
use updatelite::engine::{Check, Event, Phase, Progress, Status};
use updatelite::history;
use world::{World, names, status};

/// Two repository packages, one from the AUR, and something of everything else.
fn full() -> World {
    let w = World::new();
    w.package("alpha", "1.0-1", Some("2.0-1")).package("beta", "1.0-1", Some("1.1-1")).package("quiet", "3-1", None);
    w.package("lonely", "1-1", None).write("orphans", "lonely\n");
    w.aur("tool-git", &["tool"], "good");
    w.write("flatpaks", "One\torg.one.App\t2.0\n");
    w.write("var/cache/pacman/pkg/alpha-0.1-1-any.pkg.tar.zst", &"x".repeat(4096));
    w.write("etc/thing.conf.pacnew", "new\n");
    w
}

fn skipped(s: &Status) -> bool {
    matches!(s, Status::Skipped(_))
}

fn failed(s: &Status) -> &str {
    match s {
        Status::Failed(why) => why,
        s => panic!("{s:?}"),
    }
}

// ── All goes well ──────────────────────────────────────────────────────────

#[test]
fn everything_is_updated_and_told() {
    let w = full();
    let p = w.look();
    assert_eq!((p.repos.len(), p.aur.len(), p.flatpak.len(), p.orphans.len(), p.pacnew.len()), (2, 1, 1, 1, 1));
    assert_eq!((p.repos[0].source.as_str(), p.repos[0].size, p.updates()), ("extra", Some(1 << 20), 4));
    assert_eq!((p.flatpak[0].old.as_str(), p.waste.cache, p.waste.journal), ("1.0", 4096, 30 << 20));
    assert!(p.phases.contains(&Phase::Firmware), "fwupd is installed here");
    // Looking changes nothing.
    assert_eq!(w.version("alpha").unwrap(), "1.0-1");
    assert!(!w.calls().contains("sudo"), "{}", w.calls());

    let (r, told) = w.go(&p);
    let r = r.unwrap();
    assert!(r.ok(), "{:?}", r.phases);
    assert_eq!(
        (names(&r.repos), names(&r.aur), names(&r.flatpak), names(&r.removed)),
        (vec!["alpha", "beta"], vec!["tool"], vec!["One"], vec!["lonely"])
    );
    assert_eq!((r.repos[0].old.as_str(), r.repos[0].new.as_str()), ("1.0-1", "2.0-1"));
    assert_eq!((r.freed.cache, r.freed.journal, r.pacnew), (4096, 20 << 20, 1));
    assert_eq!(r.snapshots.as_ref().map(|s| (s.before, s.after)), Some((Some(42), Some(43))));
    assert_eq!((w.version("alpha").unwrap(), w.version("tool").unwrap(), w.version("lonely")), ("2.0-1".into(), "2.0-1".into(), None));
    assert!(told.asked.is_empty() && told.passwords.is_empty(), "nothing to ask");

    // Each package was seen moving, and what pacman printed is kept.
    let moved = |name: &str, how: &Progress| told.events.iter().any(|e| matches!(e, Event::Package(_, n, h) if n == name && h == how));
    assert!(moved("alpha", &Progress::Done) && moved("tool", &Progress::Building) && moved("tool", &Progress::Done));
    // The hooks that go before, such as the snapshot, are not the end of the upgrade.
    let far = told.events.iter().position(|e| matches!(e, Event::Advance(f) if *f > 0.95));
    let first = told.events.iter().position(|e| matches!(e, Event::Package(_, n, Progress::Working(_) | Progress::Done) if n == "alpha"));
    assert!(first.is_some() && far > first, "{far:?} {first:?}");
    let log = fs::read_to_string(&r.log).unwrap();
    assert!(log.contains("Starting full system upgrade") && log.contains("Making package: tool-git"), "{log}");
    assert_eq!(history::runs(&w.sys), [r]);
}

#[test]
fn a_hook_that_fails_is_told_although_pacman_ends_well() {
    let w = full();
    w.write("trouble", "echo '(3/7) Updating linux initcpios...'; echo 'error: command failed to execute correctly'\n");
    let r = w.run();
    assert!(r.ok(), "{:?}", r.phases);
    assert!(r.notes.iter().any(|n| n.contains("before restarting: Updating linux initcpios")), "{:?}", r.notes);
}

#[test]
fn what_an_orphan_takes_along_is_seen_and_chosen_too() {
    let fresh = || {
        let w = World::new();
        w.package("lonely", "1-1", None).package("helper", "1-1", None).package("kept", "1-1", None);
        w.write("orphans", "lonely\n").write("needs", "helper lonely\nkept helper\n");
        w
    };
    let mut w = fresh();
    w.cfg.cleanup.keep_orphans = vec!["kept".into()];
    let p = w.look();
    assert_eq!(p.orphans.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["lonely", "helper"]);
    let r = w.go(&p).0.unwrap();
    assert_eq!((names(&r.removed), w.version("kept").is_some()), (vec!["lonely", "helper"], true));

    // Keeping one keeps what it needs.
    let w = fresh();
    let mut p = w.look();
    assert_eq!(p.orphans.len(), 3);
    p.orphans[0].selected = false;
    let r = w.go(&p).0.unwrap();
    assert!(r.ok() && r.removed.is_empty() && w.version("helper").is_some(), "{:?}", r.phases);
    assert!(r.notes.iter().any(|n| n.contains("something still needs it")), "{:?}", r.notes);
}

#[test]
fn with_nothing_to_update_it_still_cleans() {
    let w = World::new();
    w.package("quiet", "3-1", None).package("lonely", "1-1", None).write("orphans", "lonely\n");
    let r = w.run();
    assert!(r.ok(), "{:?}", r.phases);
    assert_eq!((r.updated(), names(&r.removed)), (0, vec!["lonely"]));
}

// ── The user's choices ─────────────────────────────────────────────────────

#[test]
fn what_is_unticked_is_left_alone() {
    let w = full();
    let mut p = w.look();
    p.repos[1].selected = false;
    p.orphans[0].selected = false;
    p.off = vec![Phase::Flatpak];
    let r = w.go(&p).0.unwrap();
    assert_eq!((names(&r.repos), w.version("beta").unwrap()), (vec!["alpha"], "1.0-1".into()));
    assert!(w.version("lonely").is_some() && r.flatpak.is_empty());
    assert!(skipped(status(&r, Phase::Flatpak)) && r.ok(), "leaving something out is not a failure");
}

#[test]
fn protected_orphans_are_not_even_offered() {
    let mut w = full();
    w.cfg.cleanup.keep_orphans = vec!["lonely".into()];
    assert!(w.look().orphans.is_empty());
    assert!(w.run().ok() && w.version("lonely").is_some());
}

#[test]
fn orphans_that_turn_up_halfway_wait_for_the_next_time() {
    let w = full();
    w.package("newcomer", "1-1", None).write("trouble", "echo newcomer >> \"$W/orphans\"\n");
    let r = w.run();
    assert_eq!(names(&r.removed), ["lonely"]);
    assert!(w.version("newcomer").is_some() && r.notes.iter().any(|n| n.contains("1 new orphan")), "{:?}", r.notes);
}

#[test]
fn modules_that_are_off_or_missing_do_not_show() {
    let mut w = full();
    w.cfg.modules.cleanup = false;
    w.cfg.modules.flatpak = false;
    w.without("fwupdmgr");
    let p = w.look();
    assert_eq!(p.phases, [Phase::Repos, Phase::Aur, Phase::Checks]);
    let w = full();
    w.without("paru");
    let p = w.look();
    assert!(!p.phases.contains(&Phase::Aur) && p.notices.iter().any(|n| n.contains("install paru")));
}

// ── pacman fails ───────────────────────────────────────────────────────────

#[test]
fn after_a_failed_upgrade_nothing_that_depends_on_it_is_done() {
    let w = full();
    w.write(
        "trouble",
        "echo 'error: failed to commit transaction (conflicting files)'; echo 'alpha: /usr/lib/x exists in filesystem'; exit 1\n",
    );
    let r = w.run();
    assert!(!r.ok());
    assert!(failed(status(&r, Phase::Repos)).contains("in the way"), "{:?}", r.phases);
    assert!(skipped(status(&r, Phase::Aur)));
    assert_eq!(status(&r, Phase::Flatpak), &Status::Done);
    // The packages just downloaded stay, and so do the orphans, which could still change.
    assert!(w.version("lonely").is_some() && r.freed.cache == 0 && !w.calls().contains("paccache -r"));
    assert!(!w.calls().contains("paru -Sua"));
    assert!(r.notes.iter().any(|n| n.contains("pacman -Qo")), "{:?}", r.notes);
}

#[test]
fn what_was_installed_before_the_failure_is_counted() {
    let w = full();
    w.write("trouble", "move alpha 2.0-1; echo 'error: something odd'; exit 1\n");
    let r = w.run();
    assert_eq!(names(&r.repos), ["alpha"]);
    assert_eq!(failed(status(&r, Phase::Repos)), "pacman: something odd");
}

#[test]
fn a_bad_signature_renews_the_keys_and_tries_again() {
    let w = full();
    w.write("trouble", "[ -f \"$W/keys-renewed\" ] || { echo 'error: alpha: signature from \"X\" is unknown trust'; echo 'error: failed to commit transaction (invalid or corrupted package (PGP signature))'; exit 1; }\n");
    let r = w.run();
    assert!(r.ok(), "{:?}", r.phases);
    assert!(w.calls().contains("pacman -S --color never archlinux-keyring"));

    // Once and no more.
    let w = full();
    w.write("trouble", "echo 'error: failed to commit transaction (invalid or corrupted package (PGP signature))'; exit 1\n");
    let r = w.run();
    assert!(failed(status(&r, Phase::Repos)).contains("signature"));
    assert_eq!(w.calls().matches("\npacman -Syu").count(), 2);
}

#[test]
fn it_never_starts_over_a_lock_or_over_itself() {
    let w = full();
    w.write("var/lib/pacman/db.lck", "");
    let p = w.look();
    assert!(p.locked.as_ref().unwrap().contains("sudo rm"));
    let (r, told) = w.go(&p);
    assert!(r.is_none() && told.refused.is_some());

    let w = full();
    let _other = Lock::take(&w.sys).unwrap();
    let (r, told) = w.go(&w.look());
    assert!(r.is_none() && told.refused.unwrap().contains("already running"));
    assert_eq!(w.version("alpha").unwrap(), "1.0-1");
}

#[test]
fn without_a_network_it_says_so_and_does_not_guess() {
    let w = full();
    w.write("offline", "").write("aur-down", "");
    let p = w.look();
    let problem = |c: Check| p.problems.iter().find(|x| x.0 == c).map(|x| x.1.as_str());
    assert_eq!(problem(Check::Repos), Some("Cannot fetch updates"));
    assert!(problem(Check::Aur).unwrap().contains("could not reach"));
    assert!(problem(Check::News).is_some());
}

// ── The repositories before the AUR ────────────────────────────────────────

/// `desk-bin` and `player` came from the AUR, and `lib` was built here ahead of the repositories.
fn mixed_up() -> World {
    let mut w = full();
    w.cfg.pacman.prefer_repos = true;
    let desc = |name: &str, version: &str, rest: &str| {
        let text = format!("%NAME%\n{name}\n\n%VERSION%\n{version}\n\n%BASE%\n{name}\n\n%DESC%\nx\n\n{rest}");
        w.write(&format!("var/lib/pacman/local/{name}-{version}/desc"), &text);
    };
    let signed = "%VALIDATION%\nsha256\npgp\n\n";
    desc("desk-bin", "1.5-2", "%REASON%\n1\n\n%VALIDATION%\nnone\n\n%PROVIDES%\ndesk=1.5\n\n");
    desc("player", "1.0-1", &format!("%PACKAGER%\nBuilder\n\n{signed}"));
    desc("lib", "3.0-1", "%VALIDATION%\nnone\n\n");
    // Ahead of a mirror that is late, a name that only looks like the same, and one to keep.
    desc("fresh", "9.0-1", &format!("%PACKAGER%\nArch\n\n{signed}"));
    desc("other-bin", "1.0-1", "%VALIDATION%\nnone\n\n");
    desc("mine-git", "1.0-1", "%VALIDATION%\nnone\n\n%PROVIDES%\nmine\n\n");
    w.write(
        "more",
        "desk 1.4-1 box desk-bin\nplayer-bin 1.1-1 box player\nlib 2.0-1 box\nfresh 8.0-1 box\nother 1.0-1 box\nmine 1.0-1 box\nplayer 1.0-1 chaotic-aur\nfresh 9.0-1 chaotic-aur\n",
    );
    w.write("info/player-bin", "Name            : player-bin\nProvides        : player=1.1\nDownload Size   : 1.50 MiB\n");
    w.write("info/fresh", "Name            : fresh\nPackager        : Builder\n");
    w.cfg.aur.keep = vec!["mine-git".into()];
    w
}

#[test]
fn what_the_repositories_have_does_not_stay_from_the_aur() {
    let w = mixed_up();
    let p = w.look();
    let own: Vec<_> = p.repos.iter().filter_map(|i| Some((i.instead.as_deref()?, i.name.as_str(), i.new.as_str()))).collect();
    assert_eq!(own, [("desk-bin", "desk", "1.4-1"), ("lib", "lib", "2.0-1"), ("player", "player-bin", "1.1-1")]);
    assert_eq!(p.repos.iter().find(|i| i.name == "player-bin").unwrap().size, Some(1024 * 1024 * 3 / 2));
    assert!(p.notices.iter().any(|n| n.contains("desk-bin → desk")), "{:?}", p.notices);

    let (r, told) = w.go(&p);
    let r = r.unwrap();
    let repos = told.events.iter().take_while(|e| !matches!(e, Event::Phase(Phase::Aur, _)));
    let advance: Vec<f64> = repos.filter_map(|e| if let Event::Advance(f) = e { Some(*f) } else { None }).collect();
    assert!(advance.iter().all(|f| *f <= 0.26), "the upgrade is one of the four transactions: {advance:?}");
    assert!(r.ok() && told.asked.is_empty(), "nobody is asked about what was already in the preview: {:?}", r.phases);
    assert_eq!((w.version("desk").unwrap(), w.version("lib").unwrap()), ("1.4-1".into(), "2.0-1".into()));
    assert!(w.version("desk-bin").is_none() && w.version("player").is_none() && w.version("mine-git").is_some());
    assert!(names(&r.removed).contains(&"desk-bin") && names(&r.repos).contains(&"desk"));
    // What was there because another package needed it still is.
    let calls = w.calls();
    assert!(calls.contains("-S --color never --asdeps box/desk") && calls.contains("-S --color never box/player-bin"), "{calls}");
    assert!(w.look().repos.iter().all(|i| i.instead.is_none()));
}

#[test]
fn a_change_that_fails_does_not_spoil_the_upgrade() {
    let w = mixed_up();
    w.write("breaks-desk", "");
    let r = w.run();
    assert!(r.ok(), "{:?}", r.phases);
    assert_eq!((w.version("alpha").unwrap(), w.version("desk-bin")), ("2.0-1".into(), Some("1.5-2".into())));
    assert!(r.held.iter().any(|(n, why)| n == "desk-bin" && why.contains("Files on disk")), "{:?}", r.held);
}

#[test]
fn the_aur_stays_unless_it_is_asked_for() {
    let mut w = mixed_up();
    w.cfg.pacman.prefer_repos = false;
    assert!(w.look().repos.iter().all(|i| i.instead.is_none()));
    // Unticking one is not a partial upgrade, and the AUR does not build what is going to change.
    w.cfg.pacman.prefer_repos = true;
    w.write("aur", "desk-bin 9.0-1 desk-bin\n");
    let mut p = w.look();
    assert!(p.aur.iter().all(|i| i.name != "desk-bin"));
    p.repos.iter_mut().filter(|i| i.instead.is_some()).for_each(|i| i.selected = false);
    assert!(!p.is_partial());
    w.go(&p);
    assert!(w.version("desk-bin").is_some() && w.version("alpha").unwrap() == "2.0-1");
}

// ── Questions ──────────────────────────────────────────────────────────────

#[test]
fn a_real_conflict_is_the_users_choice() {
    let mut w = full();
    w.package("old-jack", "1.0-1", None).write("conflict", "new-jack old-jack\n");
    w.answer = Some(|_| Answer::Yes);
    let (r, told) = w.go(&w.look());
    let r = r.unwrap();
    assert!(r.ok(), "{:?}", r.phases);
    assert_eq!(
        told.asked.iter().map(|q| q.kind.clone()).collect::<Vec<_>>(),
        [Kind::Conflict { incoming: "new-jack".into(), victim: "old-jack".into() }]
    );
    assert_eq!((w.version("old-jack"), w.version("new-jack")), (None, Some("1.0-1".into())));
    assert!(names(&r.removed).contains(&"old-jack"));

    // A no cancels the upgrade, and that is a failure with its reason.
    let mut w = full();
    w.package("old-jack", "1.0-1", None).write("conflict", "new-jack old-jack\n");
    w.answer = Some(|_| Answer::No);
    let r = w.run();
    assert!(failed(status(&r, Phase::Repos)).contains("new-jack-1.0-1 and old-jack-1.0-1"), "{:?}", r.phases);
    assert!(w.version("old-jack").is_some() && w.version("alpha").unwrap() == "1.0-1");
}

#[test]
fn with_nobody_there_the_answer_is_no_and_it_is_told() {
    let w = full();
    w.package("old-jack", "1.0-1", None).write("conflict", "new-jack old-jack\n");
    let (r, told) = w.go(&w.look());
    let r = r.unwrap();
    assert!(told.asked.is_empty() && !r.ok());
    assert!(r.notes.iter().any(|n| n.contains("Nobody answered")), "{:?}", r.notes);
}

#[test]
fn a_verified_rename_is_not_a_question() {
    let w = full();
    w.package("old-jack", "1.0-1", None).write("conflict", "new-jack old-jack\n");
    w.write("info/new-jack", "Name            : new-jack\nProvides        : old-jack\nReplaces        : old-jack\n");
    let (r, told) = w.go(&w.look());
    let r = r.unwrap();
    assert!(r.ok() && told.asked.is_empty());
    assert!(w.version("old-jack").is_none() && r.notes.iter().any(|n| n.contains("its new name")));

    // Never for a critical package, whatever the other one says of itself.
    let mut w = full();
    w.cfg.pacman.critical.push("old-jack".into());
    w.package("old-jack", "1.0-1", None).write("conflict", "new-jack old-jack\n");
    w.write("info/new-jack", "Name            : new-jack\nProvides        : old-jack\nReplaces        : old-jack\n");
    assert!(!w.run().ok() && w.version("old-jack").is_some());
}

#[test]
fn the_password_is_asked_once_and_given_whenever_it_is_needed() {
    let mut w = full();
    w.write("password", "open sesame");
    w.typed = vec!["wrong", "open sesame"];
    let (r, told) = w.go(&w.look());
    let r = r.unwrap();
    assert!(r.ok(), "{:?}", r.phases);
    assert_eq!(told.passwords, [false, true]);
    assert_eq!((names(&r.repos).len(), names(&r.removed)), (2, vec!["lonely"]));
    let log = fs::read_to_string(&r.log).unwrap();
    assert!(!log.contains("sesame") && !told.log.iter().any(|l| l.contains("sesame")));

    // Without anybody to ask, it does not start.
    w.typed = vec![];
    let (r, told) = w.go(&w.look());
    assert!(r.is_none() && told.refused.unwrap().contains("password"));
}

// ── Stopping ───────────────────────────────────────────────────────────────

#[test]
fn stopping_ends_the_phase_and_starts_no_other() {
    let mut w = full();
    w.stop_at = Some(Phase::Repos);
    let r = w.run();
    assert_eq!((w.version("alpha").unwrap(), w.version("beta").unwrap()), ("2.0-1".into(), "1.1-1".into()));
    assert!(r.stopped && r.ok());
    for p in [Phase::Aur, Phase::Flatpak, Phase::Cleanup] {
        assert!(skipped(status(&r, p)), "{p:?}");
    }
    assert_eq!(status(&r, Phase::Checks), &Status::Done);
}

// ── The AUR ────────────────────────────────────────────────────────────────

#[test]
fn a_dangerous_package_is_held_back_and_the_others_go_on() {
    let w = World::new();
    w.aur("good-git", &["good"], "fine").aur("bad-git", &["bad"], "EVIL").aur("odd-git", &["odd"], "ODD");
    let p = w.look();
    let item = |n: &str| p.aur.iter().find(|i| i.name == n).unwrap();
    assert!(item("good").selected && item("odd").selected && !item("bad").selected);
    assert!(!item("bad").can_force, "a key is too easy: it takes the configuration");
    assert!(item("bad").hold.as_ref().unwrap().contains("runs code from the network"));
    assert!(item("odd").note.as_ref().unwrap().contains("odd look"));
    let r = w.go(&p).0.unwrap();
    assert_eq!(names(&r.aur), ["good", "odd"]);
    assert_eq!((r.held.len(), w.version("bad").unwrap()), (1, "1.0-1".into()));
    assert!(r.ok(), "holding back is not failing: {:?}", r.phases);

    // The same warnings are not told in full twice.
    w.write("aur", "odd 3.0-1 odd-git\n").push("odd-git", &["odd"], "3.0-1", "ODD");
    let note = w.look().aur[0].note.clone().unwrap();
    assert!(!note.contains("odd look"), "{note}");
}

#[test]
fn what_changes_between_the_review_and_the_build_is_reviewed_again() {
    let w = World::new();
    w.aur("sly-git", &["sly"], "fine").aur("good-git", &["good"], "fine");
    let p = w.look();
    assert!(p.aur.iter().all(|i| i.selected));
    w.push("sly-git", &["sly"], "2.0-2", "EVIL");
    let r = w.go(&p).0.unwrap();
    assert!(r.held.iter().any(|(n, why)| n == "sly" && why.contains("runs code from the network")), "{:?}", r.held);
    assert_eq!((w.version("sly").unwrap(), names(&r.aur)), ("1.0-1".into(), vec!["good"]));
    let build = w.at("home/.cache/updatelite");
    assert!(!fs::read_dir(build).unwrap().flatten().any(|e| e.file_name().to_string_lossy().starts_with("gate-")), "the gate goes away");
}

#[test]
fn a_build_that_fails_in_the_lot_gets_its_own_chance() {
    let w = World::new();
    w.aur("one-git", &["one"], "fine").aur("two-git", &["two"], "fine").write("bulk-breaks", "");
    let r = w.run();
    assert_eq!((names(&r.aur), r.ok()), (vec!["one", "two"], true));
}

#[test]
fn a_broken_build_is_remembered_until_there_is_something_new() {
    let mut w = World::new();
    w.aur("tool-git", &["tool"], "fine")
        .aur("good-git", &["good"], "fine")
        .write("breaks/tool-git", "echo 'main.c:3: error: no such thing'; exit 1\n");
    let r = w.run();
    assert_eq!(names(&r.aur), ["good"]);
    assert!(!r.ok() && failed(status(&r, Phase::Aur)).contains("1 package"));
    let p = w.look();
    assert!(!p.aur[0].selected && p.aur[0].can_force && p.aur[0].hold.is_some(), "{:?}", p.aur);
    // --retry-failed, or a new version, bring it back.
    assert!(w.look_again(true).aur[0].selected);
    w.write("aur", "tool 3.0-1 tool-git\n");
    assert!(w.look().aur[0].selected);
    w.cfg.aur.skip = vec!["tool".into()];
    assert!(w.look().aur[0].hold.as_ref().unwrap().contains("configuration"));
}

#[test]
fn a_build_without_network_is_not_remembered() {
    let w = World::new();
    w.aur("tool-git", &["tool"], "fine").write(
        "breaks/tool-git",
        "echo 'curl: (6) Could not resolve host: example.org'; echo '==> ERROR: Failure while downloading x'; exit 1\n",
    );
    let r = w.run();
    assert!(!r.ok() && r.held[0].1.contains("network"), "{:?}", r.held);
    assert!(w.look().aur[0].selected, "it was not the package's fault");
}

#[test]
fn a_compiler_that_crashes_gives_way_to_the_older_one() {
    let w = World::new();
    w.aur("tool-git", &["tool"], "fine")
        .write("breaks/tool-git", "[ \"$CC\" = gcc-15 ] || { echo 'x.c:1: internal compiler error: Segmentation fault'; exit 1; }\n");
    let r = w.run();
    assert!(r.ok(), "{:?} {:?}", r.phases, r.held);
    assert_eq!(names(&r.aur), ["tool"]);
}

#[test]
fn of_a_split_package_only_what_was_installed_is_installed() {
    let w = World::new();
    w.aur("pair", &["pair-a"], "fine").push("pair", &["pair-a", "pair-b"], "2.0-1", "fine").write("bulk-breaks", "");
    // paru fails on its own too, so it is makepkg that builds both.
    w.write("breaks/pair", "[ \"$1\" = -f ] && exit 1\n");
    let r = w.run();
    assert!(r.ok(), "{:?} {:?}", r.phases, r.held);
    assert_eq!((w.version("pair-a").unwrap(), w.version("pair-b")), ("2.0-1".into(), None));
}

// ── The rest ───────────────────────────────────────────────────────────────

#[test]
fn only_what_flatpak_really_updated_is_told_as_updated() {
    let w = World::new();
    w.write("flatpaks", "One\torg.one.App\t2.0\nTwo\torg.two.App\t3.0\n").write("flatpak-breaks", "");
    let r = w.run();
    assert_eq!(names(&r.flatpak), ["One"]);
    assert!(!r.ok() && failed(status(&r, Phase::Flatpak)).contains("Some applications"));
}

#[test]
fn firmware_that_fails_is_not_an_update() {
    let w = World::new();
    w.write("firmware", r#"{"Devices":[{"Name":"Dock","DeviceId":"d1","Version":"1","Releases":[{"Version":"2"}]}]}"#)
        .write("firmware-breaks", "");
    let r = w.run();
    assert!(r.firmware.is_empty() && failed(status(&r, Phase::Firmware)).contains("Dock"));
    fs::remove_file(w.at("firmware-breaks")).unwrap();
    assert_eq!(names(&w.run().firmware), ["Dock"]);
    assert!(!w.calls().contains("--force"));
}

#[test]
fn the_bios_waits_for_the_user() {
    let w = World::new();
    w.write(
        "firmware",
        r#"{"Devices":[{"Name":"BIOS","DeviceId":"b1","Version":"1","Flags":["internal","needs-reboot"],"Releases":[{"Version":"2"}]}]}"#,
    );
    let mut p = w.look();
    assert!(p.updates() == 0 && p.notices.iter().any(|n| n.contains("BIOS 2")), "{:?}", p.notices);
    assert!(w.go(&p).0.unwrap().firmware.is_empty() && !w.calls().contains("fwupdmgr update"));
    p.firmware[0].selected = true;
    let r = w.go(&p).0.unwrap();
    assert_eq!(names(&r.firmware), ["BIOS"]);
    assert!(r.reboot.iter().any(|x| x.contains("to write the new firmware (BIOS 2)")), "{:?}", r.reboot);
    // -y would also accept sending a report of the computer.
    assert!(w.calls().contains("--no-unreported-check"));
}

#[test]
fn the_end_says_what_is_left_to_do() {
    let w = full();
    w.write("broken-services", "bluetooth.service loaded failed failed Bluetooth\n");
    w.write("trouble", "rm -r \"$W/usr/lib/modules/7.0-1-test\"\n");
    let r = w.run();
    assert_eq!(r.services, ["bluetooth.service"]);
    assert!(r.reboot[0].contains("kernel in use is no longer installed"), "{:?}", r.reboot);
}

#[test]
fn news_after_the_last_upgrade_are_new_until_a_run() {
    let w = full();
    w.write(
        "var/log/pacman.log",
        "[2026-12-01T10:00:00+0100] [PACMAN] starting full system upgrade\n[2026-12-01T10:00:00+0100] [ALPM] upgraded x (1 -> 2)\n",
    );
    let item = |t: &str, d: &str| {
        format!(
            "<item><title>{t}</title><link>https://a/{t}</link><description>&lt;p&gt;hi&lt;/p&gt;</description><pubDate>{d}</pubDate></item>"
        )
    };
    w.write(
        "news.xml",
        &format!("<rss>{}{}</rss>", item("late", "Thu, 10 Dec 2026 10:00:00 +0000"), item("early", "Sun, 01 Nov 2026 10:00:00 +0000")),
    );
    let p = w.look();
    assert_eq!(p.unread_news().map(|n| n.title.as_str()).collect::<Vec<_>>(), ["late"]);
    w.go(&p);
    assert_eq!(w.look().unread_news().count(), 0);
}
