//! The main view: what is going to be done, how it goes, and how it went.

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Color;
use ratatui::text::{Line, Span};

use super::super::app::{App, Hit, Stage};
use super::super::pieces::{b, bar, cut, ends, fit, fit_right, line, mark, panel, scroll_to, spinner, t, thumb, versions, width, wrap};
use super::super::{neon, theme};
use super::summary;
use crate::engine::{Item, Phase, Progress, Status};
use crate::i18n::{count, duration, size};
use crate::plain::plan;
use crate::t as tr;

/// From this width on, the phases have a column of their own.
const WIDE: u16 = 96;
const COLUMN: u16 = 38;

pub fn draw(app: &mut App, buf: &mut Buffer, area: Rect) {
    if app.log_open {
        log(app, buf, area, true);
        return;
    }
    match app.stage {
        Stage::Checking => {}
        Stage::Preview => preview(app, buf, area),
        Stage::Running => running(app, buf, area),
        Stage::Done => done(app, buf, area),
    }
}

// ── Before ─────────────────────────────────────────────────────────────────

fn preview(app: &mut App, buf: &mut Buffer, area: Rect) {
    let notices = notices(app, area.width as usize - 4);
    let room = usize::from(area.height).saturating_sub(3 + 7 + 2);
    let shown = notices.len().min(room).min(8);
    let [body, about, start] =
        Layout::vertical([Constraint::Min(5), Constraint::Length(if shown > 0 { shown as u16 + 2 } else { 0 }), Constraint::Length(3)])
            .areas(area);
    main(app, buf, body);
    if shown > 0 {
        let inside = panel(buf, about, tr!(" Before starting ", " Antes de empezar "), false);
        for (i, l) in notices.iter().take(shown).enumerate() {
            line(buf, inside, i as u16, l);
        }
    }
    starter(app, buf, start);
}

/// What the user should know before starting, already cut in lines.
fn notices(app: &App, room: usize) -> Vec<Line<'static>> {
    let p = &app.preview;
    let mut all: Vec<(Color, String)> = Vec::new();
    if let Some(why) = &p.locked {
        all.push((theme::PINK, why.clone()));
    }
    for n in p.unread_news() {
        let title = &n.title;
        all.push((theme::PINK, tr!("Unread news: {title} (3 to read it)", "Noticia sin leer: {title} (3 para leerla)")));
    }
    for (c, why) in &p.problems {
        let name = c.name();
        all.push((theme::PINK, tr!("Not checked, {name}: {why}", "Sin comprobar, {name}: {why}")));
    }
    if p.is_partial() {
        all.push((
            theme::PINK,
            tr!(
                "Arch does not support updating only some of the repository packages: something may stop working",
                "Arch no admite actualizar solo parte de los paquetes de los repositorios: algo puede dejar de funcionar"
            ),
        ));
    }
    if let Some(days) = p.mirrors {
        all.push((
            theme::ACCENT,
            tr!(
                "The mirrors were ranked {days} days ago: they will be ranked again first, which takes about a minute",
                "Los mirrors se ordenaron hace {days} días: se volverán a ordenar antes, y eso tarda un minuto"
            ),
        ));
    }
    all.extend(p.notices.iter().map(|n| (theme::ACCENT, n.clone())));
    let mut lines = Vec::new();
    for (color, text) in all {
        for (i, l) in wrap(&text, room.saturating_sub(2)).into_iter().enumerate() {
            lines.push(Line::from(vec![t(if i == 0 { "● " } else { "  " }, color), t(l, theme::TEXT)]));
        }
    }
    lines
}

/// The last panel: the countdown, or what Enter will do.
fn starter(app: &App, buf: &mut Buffer, area: Rect) {
    let inside = panel(buf, area, "", app.countdown.is_some());
    let total = inside.width as usize;
    if let Some(at) = app.countdown {
        let all = f64::from(app.cfg.interface.countdown).max(1.0);
        let left = (at - app.time).max(0.0);
        let n = left.ceil() as u64;
        let mut l = vec![b(tr!("Starting in {n} ", "Empieza en {n} "), theme::neon_accent())];
        let tail = vec![t(tr!("any key stops it", "cualquier tecla la detiene"), theme::MUTED)];
        l.extend(bar(left / all, total.saturating_sub(width(&l) + width(&tail) + 2)));
        line(buf, inside, 0, &ends(l, tail, total));
        return;
    }
    let p = &app.preview;
    if app.opts.dry {
        line(
            buf,
            inside,
            0,
            &ends(
                vec![
                    b(tr!("Preview", "Vista previa"), theme::neon_accent()),
                    t(tr!("  nothing is going to change", "  no se va a cambiar nada"), theme::TEXT),
                ],
                vec![t(plan(p), theme::MUTED)],
                total,
            ),
        );
        return;
    }
    let mut l = vec![b(tr!("Enter ", "Intro "), theme::PINK_HI)];
    l.push(if p.locked.is_some() {
        t(tr!("to try, when pacman is free", "para probar, cuando pacman esté libre"), theme::TEXT)
    } else {
        t(tr!("to start", "para empezar"), theme::TEXT)
    });
    if let Some(why) = app.why_wait().filter(|w| !w.is_empty()) {
        l.push(t(tr!("  it waits because {why}", "  espera porque {why}"), theme::PINK_HI));
    }
    line(buf, inside, 0, &ends(l, vec![t(plan(p), theme::MUTED)], total));
}

// ── The two panels: phases and packages ────────────────────────────────────

fn main(app: &mut App, buf: &mut Buffer, area: Rect) {
    app.narrow = area.width < WIDE;
    // The strip of phases is not a panel: there, the packages always have the focus.
    app.on_items |= app.narrow;
    if area.width >= WIDE {
        let [left, right] = Layout::horizontal([Constraint::Length(COLUMN), Constraint::Min(40)]).areas(area);
        phases(app, buf, left);
        packages(app, buf, right);
    } else {
        let [strip, rest] = Layout::vertical([Constraint::Length(1), Constraint::Min(4)]).areas(area);
        phase_strip(app, buf, strip);
        packages(app, buf, rest);
    }
}

fn phase_sign(app: &App, p: Phase) -> (&'static str, Color) {
    match app.live.status.get(&p) {
        _ if app.stage == Stage::Preview => {
            if app.preview.off.contains(&p) {
                ("○", theme::MUTED)
            } else {
                ("●", theme::ACCENT)
            }
        }
        Some(Status::Running) => (spinner(), theme::neon_cyan()),
        Some(Status::Done) => ("●", theme::CYAN),
        Some(Status::Failed(_)) => ("●", theme::PINK),
        Some(Status::Skipped(_)) => ("○", theme::MUTED),
        Some(Status::Waiting) | None => ("·", theme::MUTED),
    }
}

/// A few words on the right of each phase.
fn phase_note(app: &App, p: Phase) -> (String, Color) {
    let items = app.preview.items(p);
    let (chosen, held) = (items.iter().filter(|i| i.selected).count(), items.iter().filter(|i| i.hold.is_some() && !i.selected).count());
    if app.stage == Stage::Preview {
        if app.preview.off.contains(&p) {
            return (tr!("left out", "excluida"), theme::MUTED);
        }
        return match p {
            Phase::Checks => (String::new(), theme::MUTED),
            Phase::Cleanup => {
                let n = app.preview.orphans.iter().filter(|o| o.selected).count();
                let waste = app.preview.waste.cache + app.preview.waste.user.iter().map(|u| u.1).sum::<u64>();
                let mut parts = Vec::new();
                if n > 0 {
                    parts.push(count(n, &tr!("orphan", "huérfano"), &tr!("orphans", "huérfanos")));
                }
                if waste > 0 {
                    parts.push(size(waste));
                }
                (parts.join(" · "), theme::CYAN)
            }
            _ if held > 0 && chosen == 0 => (count(held, &tr!("held back", "retenido"), &tr!("held back", "retenidos")), theme::PINK_HI),
            _ if chosen == 0 && !items.is_empty() => {
                (count(items.len(), &tr!("not ticked", "sin marcar"), &tr!("not ticked", "sin marcar")), theme::MUTED)
            }
            _ if chosen == 0 => (tr!("up to date", "al día"), theme::MUTED),
            Phase::Repos if app.preview.download() > 0 => (format!("{chosen} · {}", size(app.preview.download())), theme::CYAN),
            _ => (chosen.to_string(), theme::CYAN),
        };
    }
    let took = || app.live.took.get(&p).map(|s| duration(*s as i64)).unwrap_or_default();
    match app.live.status.get(&p) {
        Some(Status::Running) if app.live.advance > 0.0 => (format!("{:.0} %", app.live.advance * 100.0), theme::CYAN),
        Some(Status::Running) => (duration((app.time - app.live.phase_started) as i64), theme::CYAN),
        Some(Status::Done) => (took(), theme::MUTED),
        Some(Status::Failed(_)) => (tr!("failed", "ha fallado"), theme::PINK_HI),
        Some(Status::Skipped(_)) => (tr!("skipped", "sin hacer"), theme::MUTED),
        _ => (String::new(), theme::MUTED),
    }
}

fn phases(app: &mut App, buf: &mut Buffer, area: Rect) {
    let focus = !app.on_items && app.stage != Stage::Done;
    let inside = panel(buf, area, tr!(" Phases ", " Fases "), focus);
    let total = inside.width as usize;
    for (i, p) in app.preview.phases.clone().into_iter().enumerate().take(inside.height as usize) {
        let row = Rect { y: inside.y + i as u16, height: 1, ..inside };
        let (sign, color) = phase_sign(app, p);
        let (note, note_color) = phase_note(app, p);
        let chosen = i == app.phase_at && app.stage != Stage::Done;
        let room = total.saturating_sub(p.name().chars().count() + 5);
        let name = if chosen {
            b(p.name(), theme::LAVENDER)
        } else {
            t(p.name(), if matches!(sign, "·" | "○") { theme::MUTED } else { theme::TEXT })
        };
        line(buf, row, 0, &ends(vec![Span::raw(" "), t(sign, color), Span::raw(" "), name], vec![t(cut(&note, room), note_color)], total));
        if chosen {
            mark(buf, row);
        }
        app.zones.push((row, Hit::Phase(i)));
    }
    let used = app.preview.phases.len() as u16 + 1;
    let rest = Rect { y: inside.y + used, height: inside.height.saturating_sub(used), ..inside };
    match app.stage {
        Stage::Running => progress(app, buf, rest),
        Stage::Preview | Stage::Done if rest.height >= 6 => neon::rain(buf, rest, 31, 0.3),
        _ => {}
    }
}

/// Under the phases, during a run: what it is doing and how far it is.
fn progress(app: &App, buf: &mut Buffer, area: Rect) {
    if area.height < 2 {
        return;
    }
    let w = area.width as usize;
    let f = app.advance();
    let label = format!(" {:>3.0} %", f * 100.0);
    let mut l = bar(f, w.saturating_sub(label.chars().count()));
    l.push(t(label, theme::LAVENDER));
    let steps = wrap(&app.live.step, w);
    let bottom = area.height - 1;
    line(buf, area, bottom, &ends(l, vec![], w));
    if bottom >= 1 {
        let time = duration((app.time - app.live.started) as i64);
        line(buf, area, bottom - 1, &Line::from(t(time, theme::MUTED)));
    }
    for (i, s) in steps.into_iter().enumerate().take(bottom.saturating_sub(2) as usize) {
        line(buf, area, i as u16, &Line::from(t(s, theme::TEXT)));
    }
}

/// The phases in a single line, for narrow terminals.
fn phase_strip(app: &mut App, buf: &mut Buffer, area: Rect) {
    let mut l: Vec<Span> = vec![Span::raw(" ")];
    let whole: usize = app.preview.phases.iter().map(|p| p.name().chars().count() + 4).sum();
    let short = whole > area.width as usize;
    for (i, p) in app.preview.phases.clone().into_iter().enumerate() {
        let (sign, color) = phase_sign(app, p);
        let chosen = i == app.phase_at;
        let from = width(&l) as u16;
        l.push(t(format!("{sign} "), color));
        let name = p.name();
        // Only the chosen one keeps its whole name when they do not all fit.
        let name = if short && !chosen { cut(&name, 7) } else { name };
        l.push(if chosen { b(name, theme::neon_accent()) } else { t(name, theme::MUTED) });
        let to = width(&l) as u16;
        app.zones.push((Rect::new(area.x + from, area.y, to - from, 1).intersection(area), Hit::Phase(i)));
        l.push(Span::raw("  "));
    }
    line(buf, area, 0, &Line::from(l));
}

fn packages(app: &mut App, buf: &mut Buffer, area: Rect) {
    let phase = app.phase();
    let items = app.preview.items(phase).to_vec();
    let mut title = vec![Span::raw(format!(" {} ", phase.name()))];
    if !items.is_empty() {
        let n = items.len();
        let text = if app.stage == Stage::Running {
            let done = items.iter().filter(|i| matches!(app.live.packages.get(&(phase, i.name.clone())), Some(Progress::Done))).count();
            tr!("· {done} of {n} ", "· {done} de {n} ")
        } else {
            format!("· {} ", count(n, &tr!("package", "paquete"), &tr!("packages", "paquetes")))
        };
        title.push(t(text, theme::MUTED));
    }
    let inside = panel(buf, area, Line::from(title), app.on_items);
    if let Some(Status::Skipped(why) | Status::Failed(why)) = app.live.status.get(&phase).filter(|_| app.stage == Stage::Running) {
        let bad = matches!(app.live.status.get(&phase), Some(Status::Failed(_)));
        line(buf, inside, 0, &Line::from(vec![t("● ", if bad { theme::PINK } else { theme::MUTED }), t(why.clone(), theme::TEXT)]));
        if items.is_empty() || !bad {
            return;
        }
    }
    match phase {
        Phase::Cleanup => cleanup(app, buf, inside),
        Phase::Checks => about(
            buf,
            inside,
            &tr!(
                "When everything ends: services that failed, whether a restart is needed, snapshots and .pacnew files.",
                "Cuando acabe todo: servicios que han fallado, si hace falta reiniciar, instantáneas y ficheros .pacnew."
            ),
        ),
        _ if items.is_empty() => about(
            buf,
            inside,
            &if app.preview.problems.iter().any(|(c, _)| c.name() == phase.name().to_lowercase()) {
                tr!("It could not be checked", "No se ha podido comprobar")
            } else {
                tr!("Everything is up to date", "Todo está al día")
            },
        ),
        _ => list(app, buf, inside, &items, phase),
    }
}

/// A few words in the middle of an empty panel, in the rain.
fn about(buf: &mut Buffer, area: Rect, text: &str) {
    if area.height >= 5 {
        neon::rain(buf, area, 17, 0.18);
    }
    let lines = wrap(text, (area.width as usize).saturating_sub(6).min(64));
    let top = area.height.saturating_sub(lines.len() as u16) / 2;
    for (i, l) in lines.into_iter().enumerate() {
        let w = l.chars().count() as u16;
        let x = area.width.saturating_sub(w) / 2;
        let l = format!("  {l}  ");
        let place = Rect { x: area.x + x.saturating_sub(2), width: (w + 4).min(area.width), ..area };
        line(buf, place, top + i as u16, &Line::from(t(l, theme::LAVENDER)));
    }
}

fn list(app: &mut App, buf: &mut Buffer, area: Rect, items: &[Item], phase: Phase) {
    let running = app.stage == Stage::Running;
    let state = |i: &Item| app.live.packages.get(&(phase, i.name.clone())).cloned();
    if running && app.follow {
        // Keeps in sight what is moving now.
        let moving = |i: &Item| matches!(state(i), Some(Progress::Working(_) | Progress::Building | Progress::Downloading(_)));
        if let Some(at) = items.iter().rposition(moving) {
            app.item_at = at;
        }
    }
    app.item_at = app.item_at.min(items.len() - 1);
    // Two rows for what is worth knowing about the chosen one.
    let i = &items[app.item_at];
    let force = (i.can_force && !i.selected).then(|| tr!("Space updates it anyway", "Con Espacio se actualiza de todos modos"));
    let note = i.hold.iter().chain(&i.note).chain(&force).map(|s| sentence(s)).collect::<Vec<_>>().join(" ");
    let note = if note.is_empty() || running { vec![] } else { wrap(&note, area.width as usize - 2) };
    let below = if note.is_empty() || area.height < 6 { 0 } else { note.len().min(3) as u16 + 1 };
    let rows = Rect { height: area.height - below, ..area };
    scroll_to(&mut app.item_first, app.item_at, items.len(), rows.height as usize);

    let total = area.width as usize;
    let name_w = items.iter().map(|i| i.name.chars().count()).max().unwrap_or(0).clamp(8, (total * 2 / 5).max(12));
    // The versions matter more than where they come from.
    let source_w = if total >= if running { 90 } else { 74 } && !matches!(phase, Phase::Flatpak | Phase::Firmware) {
        items.iter().filter(|i| i.source != i.name).map(|i| i.source.chars().count()).max().unwrap_or(0).min(16)
    } else {
        0
    };
    let tail_w = if running {
        16
    } else if items.iter().any(|i| i.size.is_some()) {
        9
    } else {
        0
    };
    let middle = total.saturating_sub(3 + name_w + 2 + source_w + 2 + tail_w + 1);
    for (y, (n, i)) in items.iter().enumerate().skip(app.item_first).take(rows.height as usize).enumerate() {
        let row = Rect { y: rows.y + y as u16, height: 1, ..rows };
        let here = state(i);
        let (sign, color) = match &here {
            Some(Progress::Done) => ("●", theme::CYAN),
            Some(Progress::Failed(_) | Progress::Held(_)) => ("●", theme::PINK),
            Some(Progress::Working(_) | Progress::Building | Progress::Downloading(_)) => (spinner(), theme::neon_cyan()),
            Some(Progress::Downloaded) => ("●", theme::ACCENT),
            None if running => ("·", theme::MUTED),
            None if i.selected => ("●", theme::ACCENT),
            None => ("○", if i.hold.is_some() { theme::PINK } else { theme::MUTED }),
        };
        let quiet = !i.selected;
        let mut l = vec![
            Span::raw(" "),
            t(sign, color),
            Span::raw(" "),
            t(fit(&i.name, name_w), if quiet { theme::MUTED } else { theme::TEXT }),
            Span::raw("  "),
        ];
        let why = match &here {
            Some(Progress::Failed(w) | Progress::Held(w)) if !w.is_empty() => Some(w.clone()),
            _ => i.hold.clone().filter(|_| quiet),
        };
        let mid = match why {
            Some(w) => vec![t(cut(&w, middle), theme::PINK_HI)],
            None if i.is_new() && phase != Phase::Flatpak => {
                let mut v = versions("", &i.new, middle);
                if width(&v) + 8 <= middle {
                    v.push(t(tr!("  new", "  nuevo"), theme::MUTED));
                }
                v
            }
            None => {
                let from = i.instead.as_ref().filter(|o| **o != i.name).map(|o| format!("{o} ")).unwrap_or_default();
                let v = versions(&i.old, &i.new, middle);
                if from.chars().count() + width(&v) <= middle { [vec![t(from, theme::MUTED)], v].concat() } else { v }
            }
        };
        let gap = middle.saturating_sub(width(&mid));
        l.extend(mid);
        l.push(Span::raw(" ".repeat(gap + 2)));
        l.push(t(fit(if i.source == i.name { "" } else { &i.source }, source_w), theme::MUTED));
        l.push(Span::raw(" "));
        if running {
            l.extend(moving(&here, tail_w));
        } else if tail_w > 0 {
            l.push(t(fit_right(&i.size.map(size).unwrap_or_default(), tail_w), theme::LAVENDER));
        }
        line(buf, row, 0, &Line::from(l));
        if n == app.item_at && app.on_items {
            mark(buf, row);
        }
        app.zones.push((row, Hit::Row(n)));
    }
    thumb(buf, rows, app.item_first, items.len());
    for (n, l) in note.into_iter().take(below.saturating_sub(1) as usize).enumerate() {
        line(
            buf,
            area,
            rows.height + 1 + n as u16,
            &Line::from(vec![t(if n == 0 { "▸ " } else { "  " }, theme::PINK), t(l, theme::LAVENDER)]),
        );
    }
}

/// With its capital and its full stop.
fn sentence(s: &str) -> String {
    let mut c = s.trim_end_matches('.').chars();
    c.next().map_or(String::new(), |first| format!("{}{}.", first.to_uppercase(), c.as_str()))
}

/// How far a package is, in the last column.
fn moving(how: &Option<Progress>, w: usize) -> Vec<Span<'static>> {
    let gauge = |p: u8| {
        let mut v = bar(f64::from(p) / 100.0, w - 5);
        v.push(t(format!("{p:>4}%"), theme::LAVENDER));
        v
    };
    let word = |s: String, c| vec![t(fit_right(&s, w), c)];
    match how {
        Some(Progress::Downloading(p) | Progress::Working(p)) if *p > 0 => gauge(*p),
        Some(Progress::Downloading(_)) => word(tr!("downloading", "descargando"), theme::LAVENDER),
        Some(Progress::Working(_)) => word(tr!("working", "en ello"), theme::LAVENDER),
        Some(Progress::Building) => word(tr!("building", "compilando"), theme::neon_cyan()),
        Some(Progress::Downloaded) => word(tr!("downloaded", "descargado"), theme::MUTED),
        Some(Progress::Done) => word(tr!("done", "hecho"), theme::CYAN),
        Some(Progress::Failed(_)) => word(tr!("failed", "ha fallado"), theme::PINK_HI),
        Some(Progress::Held(_)) => word(tr!("held back", "retenido"), theme::PINK_HI),
        None => vec![],
    }
}

fn cleanup(app: &mut App, buf: &mut Buffer, area: Rect) {
    let total = area.width as usize;
    let c = &app.cfg.cleanup;
    let w = &app.preview.waste;
    let mut facts: Vec<(String, String)> = Vec::new();
    if c.cache {
        let n = c.cache_versions;
        let s = size(w.cache);
        facts.push((
            tr!("pacman's cache", "caché de pacman"),
            if w.cache > 0 {
                tr!("{s} to free, keeping {n} versions", "{s} por liberar, conservando {n} versiones")
            } else {
                tr!("nothing to remove, {n} versions kept", "nada que quitar, se conservan {n} versiones")
            },
        ));
    }
    if c.journal {
        let (d, s) = (c.journal_days, size(w.journal));
        facts.push((
            tr!("system journal", "registro del sistema"),
            tr!("takes {s}, the last {d} days are kept", "ocupa {s}, se conservan los últimos {d} días"),
        ));
    }
    facts.extend(w.user.iter().map(|(name, n)| (name.clone(), size(*n))));

    let orphans = app.preview.orphans.clone();
    let room = (area.height as usize).saturating_sub(facts.len() + 1).max(2);
    let shown = orphans.len().min(room);
    app.item_at = app.item_at.min(orphans.len().saturating_sub(1));
    scroll_to(&mut app.item_first, app.item_at, orphans.len(), shown);
    if orphans.is_empty() && c.orphans {
        line(buf, area, 0, &Line::from(vec![Span::raw(" "), t("● ", theme::CYAN), t(tr!("no orphans", "no hay huérfanos"), theme::TEXT)]));
    }
    let name_w = orphans.iter().map(|o| o.name.chars().count()).max().unwrap_or(0).clamp(8, total * 2 / 5);
    for (y, (n, o)) in orphans.iter().enumerate().skip(app.item_first).take(shown).enumerate() {
        let row = Rect { y: area.y + y as u16, height: 1, ..area };
        let gone = matches!(app.live.packages.get(&(Phase::Cleanup, o.name.clone())), Some(Progress::Done));
        let (sign, color) = match (gone, o.selected) {
            (true, _) => ("●", theme::CYAN),
            (_, true) => ("●", theme::ACCENT),
            _ => ("○", theme::MUTED),
        };
        let left = vec![
            Span::raw(" "),
            t(format!("{sign} "), color),
            t(fit(&o.name, name_w), if o.selected { theme::TEXT } else { theme::MUTED }),
            t(format!("  {}", cut(&o.description, total.saturating_sub(name_w + 16))), theme::MUTED),
        ];
        line(buf, row, 0, &ends(left, vec![t(size(o.size), theme::LAVENDER)], total));
        if n == app.item_at && app.on_items && app.stage == Stage::Preview {
            mark(buf, row);
        }
        app.zones.push((row, Hit::Row(n)));
    }
    let from = shown.max(1) as u16 + 1;
    let facts_w = facts.iter().map(|f| f.0.chars().count()).max().unwrap_or(0);
    for (i, (name, what)) in facts.into_iter().enumerate() {
        line(
            buf,
            area,
            from + i as u16,
            &Line::from(vec![Span::raw(" "), t("· ", theme::PINK), t(fit(&name, facts_w + 2), theme::LAVENDER), t(what, theme::TEXT)]),
        );
    }
}

// ── During ─────────────────────────────────────────────────────────────────

fn running(app: &mut App, buf: &mut Buffer, area: Rect) {
    let wide = area.width >= WIDE;
    // Without a column for the phases, the progress takes a line of its own.
    let log_h = match area.height {
        0..=19 => 0,
        h => (h * 2 / 5).max(7),
    };
    let [body, gauge, below] =
        Layout::vertical([Constraint::Min(6), Constraint::Length(if wide { 0 } else { 2 }), Constraint::Length(log_h)]).areas(area);
    main(app, buf, body);
    if !wide {
        let inside = Rect { x: gauge.x + 2, width: gauge.width.saturating_sub(4), ..gauge };
        let w = inside.width as usize;
        let time = duration((app.time - app.live.started) as i64);
        line(buf, inside, 0, &ends(vec![t(cut(&app.live.step, w.saturating_sub(16)), theme::TEXT)], vec![t(time, theme::MUTED)], w));
        let f = app.advance();
        let mut l = bar(f, w.saturating_sub(6));
        l.push(t(format!(" {:>3.0} %", f * 100.0), theme::LAVENDER));
        line(buf, inside, 1, &Line::from(l));
    }
    if log_h > 0 {
        log(app, buf, below, false);
    }
}

fn log(app: &mut App, buf: &mut Buffer, area: Rect, whole: bool) {
    let mut title = vec![Span::raw(tr!(" Log ", " Registro "))];
    if whole && app.log_up > 0 {
        title.push(t(tr!("· stopped, End to follow it ", "· parado, Fin para seguirlo "), theme::PINK_HI));
    }
    let inside = panel(buf, area, Line::from(title), whole);
    let room = inside.height as usize;
    let rows = &app.log.rows;
    // The cursor waits in an empty line that is not worth a row.
    let end = rows.iter().rposition(|r| !r.is_empty()).map_or(0, |i| i + 1);
    let up = if whole { app.log_up.min(end.saturating_sub(room)) } else { 0 };
    app.log_up = if whole { up } else { app.log_up };
    let from = end.saturating_sub(room + up);
    for (y, text) in rows.iter().skip(from).take(room.min(end)).enumerate() {
        line(buf, inside, y as u16, &Line::from(log_line(text)));
    }
    if whole {
        thumb(buf, inside, from, end);
    }
}

fn log_line(text: &str) -> Vec<Span<'static>> {
    let lower = text.trim_start().to_lowercase();
    let color = match () {
        () if text.starts_with('▸') => theme::ACCENT,
        () if ["error", "fatal", "==> error", "failed"].iter().any(|s| lower.starts_with(s)) => theme::PINK_HI,
        () if lower.starts_with("warning") || lower.starts_with("==> warning") => theme::PINK_HI,
        () if text.starts_with("::") || text.starts_with("==>") || text.starts_with("  ->") => theme::LAVENDER,
        () => theme::MUTED,
    };
    vec![t(text.to_string(), color)]
}

// ── After ──────────────────────────────────────────────────────────────────

fn done(app: &mut App, buf: &mut Buffer, area: Rect) {
    let Some(r) = app.report.clone() else { return };
    let phrase = app.cfg.interface.phrases && area.height >= 14;
    let [body, foot] = Layout::vertical([Constraint::Min(5), Constraint::Length(if phrase { 3 } else { 0 })]).areas(area);
    let right = if area.width >= WIDE {
        let [left, right] = Layout::horizontal([Constraint::Length(COLUMN), Constraint::Min(40)]).areas(body);
        phases(app, buf, left);
        right
    } else {
        body
    };
    let inside = panel(buf, right, tr!(" Summary ", " Resumen "), true);
    let lines = summary::lines(&app.sys, &r, inside.width as usize);
    app.scroll = app.scroll.min(lines.len().saturating_sub(inside.height as usize));
    for (y, l) in lines.iter().skip(app.scroll).take(inside.height as usize).enumerate() {
        line(buf, inside, y as u16, l);
    }
    thumb(buf, inside, app.scroll, lines.len());
    if phrase {
        let inside = panel(buf, foot, "", false);
        let text = cut(app.phrase, inside.width as usize);
        let x = (inside.width as usize).saturating_sub(text.chars().count()) / 2;
        line(buf, inside, 0, &Line::from(vec![Span::raw(" ".repeat(x)), t(text, theme::neon_accent())]));
    }
}
