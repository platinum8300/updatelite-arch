//! The btrfs snapshots snap-pac takes around each transaction. updateLITE only tells which ones
//! they are: going back is the user's decision.

use serde::{Deserialize, Serialize};

use crate::sys::Sys;
use crate::t;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pair {
    pub before: Option<u64>,
    pub after: Option<u64>,
}

/// snap-pac says the number of each one while pacman runs:
///
/// ```text
/// Performing snapper pre snapshots for the following configurations...
/// ==> root: 960
/// ```
///
/// With two transactions, the first "before" and the last "after" are the ones that count.
pub fn read(lines: &[String], into: &mut Option<Pair>) {
    let mut post = None;
    for l in lines {
        if l.contains("snapper pre snapshots") {
            post = Some(false);
        } else if l.contains("snapper post snapshots") {
            post = Some(true);
        } else if let (Some(is_post), Some(n)) = (post, l.trim().strip_prefix("==> root: ").and_then(|n| n.trim().parse().ok())) {
            let pair = into.get_or_insert_default();
            if is_post {
                pair.after = Some(n);
            } else if pair.before.is_none() {
                pair.before = Some(n);
            }
            post = None;
        }
    }
}

/// How to go back to before the update.
pub fn way_back(sys: &Sys, p: &Pair) -> Option<String> {
    let before = p.before?;
    let menu = ["limine-snapper-sync", "limine-snapper-list", "grub-btrfsd"].iter().any(|c| sys.has(c));
    Some(match (menu, p.after) {
        (true, _) => t!(
            "To go back, restart and choose snapshot {before} in the boot menu",
            "Para volver atrás, reinicia y elige la instantánea {before} en el menú de arranque"
        ),
        (false, Some(after)) => {
            t!("To go back: sudo snapper undochange {before}..{after}", "Para volver atrás: sudo snapper undochange {before}..{after}")
        }
        (false, None) => t!("To go back: sudo snapper undochange {before}..0", "Para volver atrás: sudo snapper undochange {before}..0"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_numbers_in_what_pacman_prints() {
        let run = |a: u64, b: u64| -> Vec<String> {
            format!("(1/2) Performing snapper pre snapshots for the following configurations...\n==> home: 3\n==> root: {a}\n==> root: 77\n(9/9) Performing snapper post snapshots for the following configurations...\n==> root: {b}\n").lines().map(Into::into).collect()
        };
        let mut p = None;
        read(&["==> root: 5".into()], &mut p);
        assert_eq!(p, None);
        read(&run(960, 961), &mut p);
        read(&run(962, 963), &mut p);
        assert_eq!(p, Some(Pair { before: Some(960), after: Some(963) }));
    }
}
