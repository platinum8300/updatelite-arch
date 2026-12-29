//! The real pacman, as a fake root and in a folder of its own, so that a change in what it prints
//! or asks is noticed here. Skipped where its tools are missing.

#[path = "common/world.rs"]
mod world;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use updatelite::engine::prompts::{Answer, Kind};
use updatelite::engine::{Event, Phase, Progress, Status};
use world::{World, names, status};

/// Builds a tiny package, and adds nothing to any database.
const MAKE: &str = r#"
set -e
repo=$1 name=$2 ver=$3; shift 3
d=$(mktemp -d); mkdir -p "$d/usr/share/ul" "$repo"
echo "$name $ver" > "$d/usr/share/ul/$name"
{ printf 'pkgname = %s\npkgbase = %s\npkgver = %s\npkgdesc = test\nurl = x\nbuilddate = 1700000000\npackager = t\nsize = 10\narch = any\n' "$name" "$name" "$ver"
  for f; do printf '%s = %s\n' "${f%%=*}" "${f#*=}"; done; } > "$d/.PKGINFO"
(cd "$d" && bsdtar -cf - --uid 0 --gid 0 .PKGINFO usr | zstd -q -f -o "$repo/$name-$ver-any.pkg.tar.zst")
rm -rf "$d"
"#;

fn sh(script: &str, args: &[&str]) {
    let o = Command::new("bash").args(["-c", script, "-"]).args(args).output().unwrap();
    assert!(o.status.success(), "{args:?}\n{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
}

/// Five packages installed, and a repository with newer ones: `alpha` now needs `bully`, which
/// cannot live with `victim`, and `new-name` replaces `old-name`.
fn world() -> Option<World> {
    if ["pacman", "fakeroot", "repo-add", "bsdtar", "zstd", "bash"].iter().any(|t| !Path::new("/usr/bin").join(t).exists()) {
        eprintln!("skipped: the real pacman and its tools are not here");
        return None;
    }
    let w = World::new();
    let root = w.sys.root.display().to_string();
    let conf = |repo: &str| {
        w.write(
            "pacman.conf",
            &format!(
                "[options]\nRootDir = {root}\nDBPath = {root}/var/lib/pacman/\nCacheDir = {root}/var/cache/pacman/pkg/\nLogFile = {root}/var/log/pacman.log\nGPGDir = {root}/gpg/\nHookDir = {root}/hooks/\nArchitecture = auto\nSigLevel = Never\nDisableSandbox\nVerbosePkgLists\nParallelDownloads = 5\n[box]\nServer = file://{root}/{repo}\n"
            ),
        );
    };
    w.write("gpg/x", "").write("hooks/x", "");
    let make = |repo: &str, rest: &[&str]| sh(MAKE, &[&[format!("{root}/{repo}").as_str()], rest].concat());
    std::thread::scope(|s| {
        for n in ["alpha", "beta", "old-name", "victim"] {
            s.spawn(move || make("repo1", &[n, "1.0-1"]));
        }
        s.spawn(|| make("repo2", &["alpha", "2.0-1", "depend=bully"]));
        s.spawn(|| make("repo2", &["beta", "2.0-1"]));
        s.spawn(|| make("repo2", &["new-name", "2.0-1", "replaces=old-name", "provides=old-name", "conflict=old-name"]));
        s.spawn(|| make("repo2", &["bully", "1.0-1", "conflict=victim"]));
    });
    for r in ["repo1", "repo2"] {
        sh("cd \"$1\" && repo-add -q box.db.tar.gz ./*.zst", &[&format!("{root}/{r}")]);
    }
    let script = |name: &str, text: &str| {
        w.write(&format!("bin/{name}"), text);
        std::fs::set_permissions(w.at("bin").join(name), std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    script("pacman", &format!("#!/bin/sh\nPATH=/usr/bin exec fakeroot /usr/bin/pacman --config '{root}/pacman.conf' \"$@\"\n"));
    script(
        "checkupdates",
        "#!/bin/sh\ndb=$CHECKUPDATES_DB\nmkdir -p \"$db/sync\"\nln -sfn \"$W/var/lib/pacman/local\" \"$db/local\"\npacman -Sy --dbpath \"$db\" >/dev/null 2>&1 || exit 1\npacman -Qu --dbpath \"$db\" || exit 2\n",
    );
    conf("repo1");
    sh("\"$1\" -Sy --noconfirm alpha beta old-name victim", &[&format!("{root}/bin/pacman")]);
    // pacman only downloads a database that is newer than its own.
    sh("touch -d '+1 minute' \"$1\"/box.db*", &[&format!("{root}/repo2")]);
    conf("repo2");
    Some(w)
}

#[test]
fn upgrades_asking_only_about_the_real_conflict() {
    let Some(mut w) = world() else { return };
    let p = w.look();
    let versions: Vec<_> = p.repos.iter().map(|i| (i.name.as_str(), i.old.as_str(), i.new.as_str(), i.source.as_str())).collect();
    assert!(
        versions.contains(&("alpha", "1.0-1", "2.0-1", "box")) && versions.contains(&("beta", "1.0-1", "2.0-1", "box")),
        "{versions:?}"
    );
    assert_eq!(w.version("alpha").unwrap(), "1.0-1", "looking changes nothing");

    w.answer = Some(|_| Answer::Yes);
    let (r, told) = w.go(&p);
    let r = r.unwrap();
    assert!(r.ok(), "{:?}\n{}", r.phases, told.log.join("\n"));
    let asked: Vec<_> = told.asked.iter().map(|q| q.kind.clone()).collect();
    assert_eq!(asked, [Kind::Conflict { incoming: "bully".into(), victim: "victim".into() }]);
    let (mut new, mut gone) = (names(&r.repos), names(&r.removed));
    new.sort();
    gone.sort();
    assert_eq!((new, gone), (vec!["alpha", "beta", "bully", "new-name"], vec!["old-name", "victim"]));
    assert_eq!((w.version("alpha").unwrap(), w.version("victim")), ("2.0-1".into(), None));
    // What pacman prints is understood: the packages move, and so does the whole.
    let done = |n: &str| told.events.iter().any(|e| matches!(e, Event::Package(Phase::Repos, x, Progress::Done) if x == n));
    assert!(done("alpha") && done("beta"));
    assert!(told.events.iter().any(|e| matches!(e, Event::Advance(f) if *f > 0.5)));
    assert!(w.look().repos.is_empty());
}

#[test]
fn a_no_leaves_everything_as_it_was() {
    let Some(mut w) = world() else { return };
    w.answer = Some(|_| Answer::No);
    let r = w.run();
    let Status::Failed(why) = status(&r, Phase::Repos) else { panic!("{:?}", r.phases) };
    assert!(why.contains("Conflict between packages") && why.contains("victim"), "{why}");
    assert_eq!((w.version("alpha").unwrap(), w.version("beta").unwrap()), ("1.0-1".into(), "1.0-1".into()));
    assert!(w.version("victim").is_some() && w.version("old-name").is_some());
}

#[test]
fn a_file_in_the_way_is_explained() {
    let Some(mut w) = world() else { return };
    w.write("usr/share/ul/bully", "not from any package\n");
    w.answer = Some(|_| Answer::Yes);
    let r = w.run();
    let Status::Failed(why) = status(&r, Phase::Repos) else { panic!("{:?}", r.phases) };
    assert!(why.contains("Files on disk are in the way"), "{why}");
    assert_eq!(w.version("alpha").unwrap(), "1.0-1");
}

#[test]
fn removes_the_orphans_that_were_seen_and_no_more() {
    let Some(mut w) = world() else { return };
    let root = w.sys.root.display().to_string();
    let repo = format!("{root}/repo2");
    sh(MAKE, &[&repo, "lonely", "1-1", "depend=helper", "depend=kept"]);
    sh(MAKE, &[&repo, "helper", "1-1"]);
    sh(MAKE, &[&repo, "kept", "1-1"]);
    let pacman = format!("{root}/bin/pacman");
    sh(
        "p=$1; cd \"$2\"; shift 2; \"$p\" -U --noconfirm --asdeps \"$@\"",
        &[&pacman, &repo, "lonely-1-1-any.pkg.tar.zst", "helper-1-1-any.pkg.tar.zst", "kept-1-1-any.pkg.tar.zst"],
    );
    w.cfg.cleanup.keep_orphans = vec!["kept".into()];
    w.answer = Some(|_| Answer::Yes);
    let p = w.look();
    assert_eq!(p.orphans.iter().map(|o| o.name.as_str()).collect::<Vec<_>>(), ["lonely", "helper"]);
    let (r, told) = w.go(&p);
    let r = r.unwrap();
    assert!(r.ok(), "{:?}\n{}", r.phases, told.log.join("\n"));
    assert!(w.version("lonely").is_none() && w.version("helper").is_none() && w.version("kept").is_some());
}

#[test]
fn a_hook_that_fails_does_not_go_unseen() {
    let Some(mut w) = world() else { return };
    // Without being root, pacman cannot enter the root of this system, so any hook fails.
    w.write("hooks/boot.hook", "[Trigger]\nOperation = Upgrade\nType = Package\nTarget = *\n[Action]\nDescription = Making the boot image...\nWhen = PostTransaction\nExec = /bin/false\n");
    w.answer = Some(|_| Answer::Yes);
    let r = w.run();
    assert!(r.ok(), "{:?}", r.phases);
    assert!(r.notes.iter().any(|n| n.contains("before restarting: Making the boot image")), "{:?}", r.notes);
}

#[test]
fn an_aur_build_gives_way_to_the_repositories() {
    let Some(mut w) = world() else { return };
    let root = w.sys.root.display().to_string();
    let (repo, here, pacman) = (format!("{root}/repo2"), format!("{root}/here"), format!("{root}/bin/pacman"));
    sh(MAKE, &[&here, "desk-bin", "1.5-2", "provides=desk", "conflict=desk"]);
    sh(MAKE, &[&here, "lib", "3.0-1"]);
    sh(MAKE, &[&repo, "desk", "1.4-1"]);
    sh(MAKE, &[&repo, "lib", "2.0-1"]);
    sh("cd \"$1\" && repo-add -q box.db.tar.gz ./desk-*.zst ./lib-*.zst && touch -d '+2 minutes' box.db*", &[&repo]);
    sh("\"$1\" -U --noconfirm \"$2\"/lib-*.zst && \"$1\" -U --noconfirm --asdeps \"$2\"/desk-bin-*.zst", &[&pacman, &here]);

    w.cfg.pacman.prefer_repos = true;
    w.cfg.cleanup.orphans = false;
    w.answer = Some(|_| Answer::Yes);
    let (r, told) = w.go(&w.look());
    let r = r.unwrap();
    assert!(r.ok() && r.held.is_empty(), "{:?} {:?}\n{}", r.phases, r.held, told.log.join("\n"));
    assert_eq!((w.version("desk").unwrap(), w.version("lib").unwrap(), w.version("desk-bin")), ("1.4-1".into(), "2.0-1".into(), None));
    // The only question was the other one.
    assert_eq!(told.asked.len(), 1);
    assert!(updatelite::engine::localdb::installed(&w.sys)["desk"].dependency);
    assert!(w.look().repos.is_empty());
}
