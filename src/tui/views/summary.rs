//! How a run went. The same text serves the end of a run, the history and what stays in the
//! terminal.

use ratatui::style::Color;
use ratatui::text::{Line, Span};

use super::super::pieces::{b, fit, t, versions, wrap};
use super::super::theme;
use crate::engine::{Change, Phase, Report, Status, snapshots};
use crate::i18n::{count, duration, size};
use crate::sys::Sys;
use crate::t as tr;

pub fn headline(r: &Report) -> (String, bool) {
    let time = duration(r.seconds());
    if !r.ok() {
        let what = r.failures().map(|(p, _)| p.name()).collect::<Vec<_>>().join(", ");
        return (tr!("Ended with failures: {what}", "Ha terminado con fallos: {what}"), false);
    }
    if r.stopped {
        return (tr!("Stopped by you after {time}", "Lo has parado a los {time}"), true);
    }
    (
        match r.updated() {
            0 if !r.held.is_empty() => {
                let n =
                    count(r.held.len(), &tr!("package held back", "paquete retenido"), &tr!("packages held back", "paquetes retenidos"));
                tr!("Nothing to update, and {n} ({time})", "Nada que actualizar, y {n} ({time})")
            }
            0 => tr!("Everything was already up to date ({time})", "Todo estaba ya al día ({time})"),
            n => {
                let n = count(n, &tr!("update", "actualización"), &tr!("updates", "actualizaciones"));
                tr!("Done: {n} in {time}", "Hecho: {n} en {time}")
            }
        },
        true,
    )
}

/// One of the points of a summary, in as many lines as it needs.
fn say(out: &mut Vec<Line<'static>>, room: usize, color: Color, text: &str) {
    for (i, l) in wrap(text, room.saturating_sub(2)).into_iter().enumerate() {
        out.push(Line::from(vec![t(if i == 0 { "● " } else { "  " }, color), t(l, theme::TEXT)]));
    }
}

fn title(out: &mut Vec<Line<'static>>, text: String) {
    out.push(Line::default());
    out.push(Line::from(vec![t("· ", theme::PINK), Span::styled(text, theme::title())]));
}

/// How it went, and what is left for the user to do.
fn essence(r: &Report, room: usize) -> (Vec<Line<'static>>, Vec<String>) {
    let mut out: Vec<Line> = Vec::new();
    let (text, good) = headline(r);
    let (dot, loud) = if good { (theme::CYAN, theme::neon_cyan()) } else { (theme::PINK, theme::loud_pink()) };
    for (i, l) in wrap(&text, room.saturating_sub(2)).into_iter().enumerate() {
        out.push(Line::from(vec![t(if i == 0 { "● " } else { "  " }, dot), b(l, loud)]));
    }

    for (p, why) in r.failures() {
        let p = p.name();
        say(&mut out, room, theme::PINK, &format!("{p}: {why}"));
    }
    // What pacman's failure held up is part of the failure.
    let mut skipped: Vec<(&str, Vec<String>)> = Vec::new();
    for (p, s) in &r.phases {
        if let Status::Skipped(why) = s {
            match skipped.last_mut().filter(|x| x.0 == why) {
                Some((_, all)) => all.push(p.name()),
                None => skipped.push((why, vec![p.name()])),
            }
        }
    }
    for (why, p) in skipped {
        let p = p.join(", ");
        say(&mut out, room, theme::MUTED, &tr!("{p}: not done, {why}", "{p}: sin hacer, {why}"));
    }

    let mut need = Vec::new();
    if !r.reboot.is_empty() {
        let why = r.reboot.join("; ");
        need.push(tr!("Restart the computer: {why}", "Reinicia el equipo: {why}"));
    }
    if !r.services.is_empty() {
        let which = r.services.join(", ");
        need.push(tr!("Services that failed: {which}", "Servicios que han fallado: {which}"));
    }
    if r.pacnew > 0 {
        need.push(to_review(r.pacnew));
    }
    need.extend(r.notes.iter().cloned());
    (out, need)
}

pub fn to_review(pacnew: usize) -> String {
    let n = count(pacnew, &tr!(".pacnew file", "fichero .pacnew"), &tr!(".pacnew files", "ficheros .pacnew"));
    tr!("{n} to review", "{n} por revisar")
}

/// What stays in the terminal when the interface closes.
pub fn short(sys: &Sys, r: &Report, room: usize) -> Vec<Line<'static>> {
    let (mut out, need) = essence(r, room);
    need.iter().for_each(|n| say(&mut out, room, theme::PINK_HI, n));
    let held = r.held.iter().map(|h| h.0.as_str()).collect::<Vec<_>>().join(", ");
    if !held.is_empty() {
        say(&mut out, room, theme::PINK_HI, &tr!("AUR, not updated: {held}", "AUR, sin actualizar: {held}"));
    }
    let mut parts: Vec<String> =
        [(Phase::Repos, r.repos.len()), (Phase::Aur, r.aur.len()), (Phase::Flatpak, r.flatpak.len()), (Phase::Firmware, r.firmware.len())]
            .into_iter()
            .filter(|x| x.1 > 0)
            .map(|(p, n)| format!("{} {n}", p.name()))
            .collect();
    if !r.removed.is_empty() {
        parts.push(tr!("removed {}", "quitados {}", r.removed.len()));
    }
    if r.freed.total() > 0 {
        parts.push(tr!("freed {}", "liberados {}", size(r.freed.total())));
    }
    if !parts.is_empty() {
        out.push(Line::from(t(format!("  {}", parts.join(" · ")), theme::LAVENDER)));
    }
    if !r.log.as_os_str().is_empty() {
        out.push(Line::from(t(format!("  {}", sys.short(&r.log)), theme::MUTED)));
    }
    out
}

pub fn lines(sys: &Sys, r: &Report, room: usize) -> Vec<Line<'static>> {
    let (mut out, need) = essence(r, room);
    if !need.is_empty() {
        title(&mut out, tr!("To keep in mind", "A tener en cuenta"));
        need.iter().for_each(|n| say(&mut out, room, theme::PINK_HI, n));
    }
    for (name, list) in [
        (tr!("Repositories", "Repositorios"), &r.repos),
        ("AUR".into(), &r.aur),
        ("Flatpak".into(), &r.flatpak),
        ("Firmware".into(), &r.firmware),
    ] {
        changes(&mut out, name, list, room);
    }
    if !r.held.is_empty() {
        title(&mut out, tr!("AUR, not updated", "AUR, sin actualizar"));
        r.held.iter().for_each(|(n, why)| say(&mut out, room, theme::PINK, &format!("{n}: {why}")));
    }
    changes(&mut out, tr!("Removed", "Quitados"), &r.removed, room);

    if r.freed.total() > 0 {
        title(&mut out, tr!("Freed", "Liberado"));
        let f = &r.freed;
        let all = [
            (tr!("pacman's cache", "caché de pacman"), f.cache),
            (tr!("system journal", "registro del sistema"), f.journal),
            (tr!("your caches", "tus cachés"), f.user),
        ];
        for (name, n) in all.into_iter().filter(|a| a.1 > 0) {
            out.push(Line::from(vec![Span::raw("  "), t(fit(&name, 22), theme::TEXT), t(size(n), theme::CYAN)]));
        }
    }
    if let Some(p) = &r.snapshots {
        title(&mut out, tr!("Snapshots", "Instantáneas"));
        let n = |x: Option<u64>| x.map_or("—".into(), |n| n.to_string());
        let (before, after) = (n(p.before), n(p.after));
        out.push(Line::from(vec![
            Span::raw("  "),
            t(tr!("before {before}, after {after}", "antes {before}, después {after}"), theme::TEXT),
        ]));
        if let Some(how) = snapshots::way_back(sys, p) {
            wrap(&how, room.saturating_sub(2)).into_iter().for_each(|l| out.push(Line::from(t(format!("  {l}"), theme::MUTED))));
        }
    }
    if !r.log.as_os_str().is_empty() {
        out.push(Line::default());
        let log = sys.short(&r.log);
        out.push(Line::from(t(tr!("Log: {log}", "Registro: {log}"), theme::MUTED)));
    }
    out
}

fn changes(out: &mut Vec<Line<'static>>, name: String, list: &[Change], room: usize) {
    if list.is_empty() {
        return;
    }
    title(out, format!("{name} ({})", list.len()));
    let w = list.iter().map(|c| c.name.chars().count()).max().unwrap_or(0).min(room / 2);
    for c in list {
        let mut l = vec![Span::raw("  "), t(fit(&c.name, w + 2), theme::TEXT)];
        l.extend(if c.new.is_empty() {
            vec![t(c.old.clone(), theme::MUTED)]
        } else {
            versions(&c.old, &c.new, room.saturating_sub(w + 4))
        });
        out.push(Line::from(l));
    }
}
