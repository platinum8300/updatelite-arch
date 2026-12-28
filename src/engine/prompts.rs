//! The questions pacman asks, and which of them have only one sensible answer.
//!
//! `--noconfirm` answers everything with its default, which drops the whole upgrade at the first
//! package conflict. Reading each question allows accepting what is routine and handing the rest
//! to the person.

use crate::t;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// Go on with the download, the installation or the removal that was asked for.
    Proceed,
    /// A repository says its package replaces an installed one.
    Replace {
        old: String,
        new: String,
    },
    /// Two packages cannot be installed together.
    Conflict {
        incoming: String,
        victim: String,
    },
    /// A damaged file in the cache, which will be downloaded again.
    DeleteDamaged,
    ImportKey,
    /// Several packages offer the same thing.
    Provider,
    /// Leave out packages whose dependencies cannot be met.
    Skip,
    /// The package is protected by `HoldPkg` or `IgnorePkg`.
    Protected,
    Unknown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    pub kind: Kind,
    pub text: String,
    /// What pacman printed right before, when it matters to decide.
    pub context: Vec<String>,
    /// The choices of a numbered question. Empty for a yes or no.
    pub options: Vec<String>,
    /// The answer pacman suggests.
    pub default: Answer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Yes,
    No,
    /// Counted from 1.
    Option(usize),
}

impl Answer {
    pub fn keys(self) -> String {
        match self {
            Answer::Yes => "y\n".into(),
            Answer::No => "n\n".into(),
            Answer::Option(n) => format!("{n}\n"),
        }
    }
}

/// Reads a question from the line where the cursor waits and the lines above it. None while the
/// line is something else, such as a download in progress.
pub fn read(line: &str, above: &[String]) -> Option<Question> {
    let line = line.trim();
    let bare = line.trim_end_matches(':').trim_end();
    let default = if bare.ends_with("[Y/n]") {
        Answer::Yes
    } else if bare.ends_with("[y/N]") {
        Answer::No
    } else if line.starts_with("Enter a ") && line.contains("(default=") || line.starts_with("Enter a number") {
        let n = line.split_once("(default=").and_then(|(_, r)| r.split(')').next()).and_then(|n| n.parse().ok());
        Answer::Option(n.unwrap_or(1))
    } else {
        return None;
    };
    // The paragraph that leads to the question starts at the last ":: " or "error" line.
    let from =
        above.iter().rposition(|l| l.starts_with(":: ") || l.starts_with("error:") || l.starts_with("warning:")).unwrap_or(above.len());
    let context: Vec<String> = above[from..].iter().filter(|l| !l.trim().is_empty()).cloned().collect();
    let text = bare.trim_end_matches("[Y/n]").trim_end_matches("[y/N]").trim().trim_start_matches(":: ").to_string();
    let options = if matches!(default, Answer::Option(_)) { options(&context) } else { vec![] };
    Some(Question { kind: kind(&text, matches!(default, Answer::Option(_))), text, context, options, default })
}

/// `   1) jack2  2) pipewire-jack`
fn options(context: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for word in context.iter().flat_map(|l| l.split_whitespace()) {
        let number = word.strip_suffix(')').and_then(|n| n.parse::<usize>().ok());
        match number {
            Some(n) if n == found.len() + 1 => found.push(String::new()),
            _ => {
                if let Some(last) = found.last_mut()
                    && !word.starts_with("::")
                    && last.is_empty()
                {
                    *last = word.to_string();
                }
            }
        }
    }
    found
}

fn kind(text: &str, numbered: bool) -> Kind {
    let has = |s: &str| text.contains(s);
    if numbered {
        return Kind::Provider;
    }
    if let Some(rest) = text.strip_prefix("Replace ")
        && let Some((old, new)) = rest.trim_end_matches('?').split_once(" with ")
    {
        return Kind::Replace { old: old.into(), new: new.into() };
    }
    if has(" are in conflict") {
        // ":: <new>-<ver>-<rel> and <old>-<ver>-<rel> are in conflict (why). Remove <old>?"
        let incoming = text.split(" and ").next().map(bare_name).unwrap_or_default();
        let victim = text.rsplit_once("Remove ").map(|(_, v)| v.trim_end_matches('?').trim().to_string()).unwrap_or_default();
        return Kind::Conflict { incoming, victim };
    }
    match () {
        () if has("in IgnorePkg/IgnoreGroup")
            || has("designated as a HoldPkg")
            || text.starts_with("HoldPkg")
            || has("Do you want to continue?") =>
        {
            Kind::Protected
        }
        () if has("Proceed with") || has("Do you want to remove these packages?") => Kind::Proceed,
        () if has("Do you want to delete it?") => Kind::DeleteDamaged,
        () if has("Import PGP key") || has("Import?") => Kind::ImportKey,
        () if has("skip the above package") => Kind::Skip,
        () => Kind::Unknown,
    }
}

/// `name-1.2-3` without its version.
pub fn bare_name(full: &str) -> String {
    let mut parts = full.trim().rsplitn(3, '-');
    let (rel, ver, name) = (parts.next(), parts.next(), parts.next());
    let numbered = |s: Option<&str>| s.is_some_and(|s| s.contains(|c: char| c.is_ascii_digit()));
    match name {
        Some(n) if numbered(rel) && numbered(ver) => n.into(),
        _ => full.trim().into(),
    }
}

impl Question {
    /// The answer when nobody needs to be asked.
    pub fn routine(&self) -> Option<Answer> {
        match self.kind {
            Kind::Proceed | Kind::Replace { .. } | Kind::DeleteDamaged => Some(Answer::Yes),
            _ => None,
        }
    }

    /// The answer when there is nobody to ask. A provider cannot be refused, so it is the one
    /// pacman suggests.
    pub fn alone(&self) -> Answer {
        match self.kind {
            Kind::Provider => self.default,
            _ => Answer::No,
        }
    }

    /// The question in the user's language.
    pub fn title(&self) -> String {
        match &self.kind {
            Kind::Conflict { incoming, victim } => {
                t!("{incoming} cannot be installed next to {victim}", "{incoming} no puede convivir con {victim}")
            }
            Kind::Replace { old, new } => t!("Replace {old} with {new}?", "¿Cambiar {old} por {new}?"),
            Kind::ImportKey => t!("Trust a new signing key?", "¿Confiar en una clave de firma nueva?"),
            Kind::Provider => t!("Several packages offer the same", "Varios paquetes ofrecen lo mismo"),
            Kind::Skip => t!("Go on without these packages?", "¿Seguir sin estos paquetes?"),
            Kind::Protected => t!("A protected package", "Un paquete protegido"),
            _ => t!("pacman asks", "pacman pregunta"),
        }
    }

    /// What each answer means.
    pub fn choices(&self) -> (String, String) {
        match &self.kind {
            Kind::Conflict { victim, .. } => (
                t!("Remove {victim} and go on", "Quitar {victim} y seguir"),
                t!("Keep it and cancel the upgrade", "Conservarlo y cancelar la actualización"),
            ),
            Kind::ImportKey => (t!("Import it", "Importarla"), t!("Do not import it", "No importarla")),
            Kind::Skip => (t!("Go on without them", "Seguir sin ellos"), t!("Cancel the upgrade", "Cancelar la actualización")),
            _ => (t!("Yes", "Sí"), t!("No", "No")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn above(s: &str) -> Vec<String> {
        s.lines().map(Into::into).collect()
    }

    /// Every yes or no question of pacman 7.1, as it prints them.
    #[test]
    fn knows_the_questions_of_pacman() {
        let kind = |l: &str| read(l, &[]).unwrap().kind;
        assert_eq!(kind(":: Proceed with installation? [Y/n] "), Kind::Proceed);
        assert_eq!(kind(":: Proceed with download? [Y/n]"), Kind::Proceed);
        assert_eq!(kind(":: Do you want to remove these packages? [Y/n]"), Kind::Proceed);
        assert_eq!(
            kind(":: Replace old-name with box/new-name? [Y/n]"),
            Kind::Replace { old: "old-name".into(), new: "box/new-name".into() }
        );
        let conflict = |victim: &str| Kind::Conflict { incoming: "bully".into(), victim: victim.into() };
        assert_eq!(kind(":: bully-1.0-1 and victim-1.0-1 are in conflict. Remove victim? [y/N]"), conflict("victim"));
        assert_eq!(kind(":: bully-1:1.0-1 and my-old-lib-2-1 are in conflict (libfoo). Remove my-old-lib? [y/N]"), conflict("my-old-lib"));
        assert_eq!(
            kind(":: File /var/cache/pacman/pkg/a.pkg.tar.zst is corrupted (invalid or corrupted package).Do you want to delete it? [Y/n]"),
            Kind::DeleteDamaged
        );
        assert_eq!(kind(":: Import PGP key ABCD, \"Someone <a@b.c>\"? [Y/n]"), Kind::ImportKey);
        assert_eq!(kind(":: Do you want to skip the above package for this upgrade? [y/N]"), Kind::Skip);
        assert_eq!(kind(":: linux is in IgnorePkg/IgnoreGroup. Install anyway? [Y/n]"), Kind::Protected);
        assert_eq!(kind("HoldPkg was found in target list. Do you want to continue? [y/N]"), Kind::Protected);
        assert_eq!(kind(":: Do you want to paint it blue? [y/N]"), Kind::Unknown);
    }

    #[test]
    fn only_routine_questions_answer_themselves() {
        let q = |l: &str| read(l, &[]).unwrap();
        assert_eq!(q(":: Proceed with installation? [Y/n]").routine(), Some(Answer::Yes));
        for l in [":: a-1-1 and b-1-1 are in conflict. Remove b? [y/N]", ":: Import PGP key X? [Y/n]", ":: What? [Y/n]"] {
            assert_eq!((q(l).routine(), q(l).alone()), (None, Answer::No), "{l}");
        }
    }

    #[test]
    fn lists_the_providers() {
        let a = above("resolving\n:: There are 2 providers available for jack:\n:: Repository extra\n   1) jack2  2) pipewire-jack\n");
        let q = read("Enter a number (default=1): ", &a).unwrap();
        assert_eq!(
            (q.kind.clone(), q.options.clone(), q.alone()),
            (Kind::Provider, vec!["jack2".into(), "pipewire-jack".into()], Answer::Option(1))
        );
        assert_eq!(Answer::Option(2).keys(), "2\n");
    }

    #[test]
    fn progress_and_output_are_not_questions() {
        for l in [
            "",
            "(1/5) upgrading alpha  [----] 100%",
            ":: Starting full system upgrade...",
            "Total Download Size: 3 MiB",
            "checking for [Y/n] support... yes",
        ] {
            assert_eq!(read(l, &[]), None, "{l}");
        }
    }

    #[test]
    fn keeps_what_explains_the_question() {
        let a = above("one\nerror: something\n:: The following package cannot be upgraded due to unresolvable dependencies:\n      foo\n");
        assert_eq!(read(":: Do you want to skip the above package for this upgrade? [y/N]", &a).unwrap().context.len(), 2);
    }
}
