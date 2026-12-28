//! Earlier runs, and the life of any package.

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};

use super::super::app::App;
use super::super::pieces::{b, fit, line, mark, panel, scroll_to, t, thumb, versions};
use super::super::theme;
use super::summary;
use crate::engine::localdb::Action;
use crate::i18n::{self, count};
use crate::t as tr;

pub fn draw(app: &mut App, buf: &mut Buffer, area: Rect) {
    if app.past.search.is_some() {
        search(app, buf, area);
    } else {
        runs(app, buf, area);
    }
}

fn runs(app: &mut App, buf: &mut Buffer, area: Rect) {
    if app.past.runs.is_empty() {
        let inside = panel(buf, area, tr!(" History ", " Historial "), true);
        line(
            buf,
            inside,
            0,
            &Line::from(vec![
                t("● ", theme::ACCENT),
                t(tr!("Each run will be kept here from now on.", "Aquí se guardará cada ejecución a partir de ahora."), theme::TEXT),
            ]),
        );
        line(
            buf,
            inside,
            1,
            &Line::from(t(
                tr!(
                    "  With / you can look for a package in everything pacman has done.",
                    "  Con / puedes buscar un paquete en todo lo que ha hecho pacman."
                ),
                theme::MUTED,
            )),
        );
        return;
    }
    let wide = area.width >= 100;
    let total = app.past.runs.len();
    let [list, detail] = if wide {
        Layout::horizontal([Constraint::Length(47), Constraint::Min(40)]).areas(area)
    } else {
        Layout::vertical([Constraint::Length((total as u16 + 2).clamp(4, area.height / 3 + 1)), Constraint::Min(6)]).areas(area)
    };
    let inside = panel(buf, list, tr!(" History ", " Historial "), true);
    app.past.at = app.past.at.min(total - 1);
    scroll_to(&mut app.past.first, app.past.at, total, inside.height as usize);
    for (y, (i, r)) in app.past.runs.iter().enumerate().skip(app.past.first).take(inside.height as usize).enumerate() {
        let row = Rect { y: inside.y + y as u16, height: 1, ..inside };
        let what = match r.updated() {
            0 => tr!("nothing new", "nada nuevo"),
            n => count(n, &tr!("update", "actualización"), &tr!("updates", "actualizaciones")),
        };
        let when = format!("{:<12} {}  ", i18n::date(r.start.date_naive()), r.start.format("%H:%M"));
        line(
            buf,
            row,
            0,
            &Line::from(vec![
                Span::raw(" "),
                t("● ", if r.ok() { theme::CYAN } else { theme::PINK }),
                t(when, theme::MUTED),
                t(what, theme::TEXT),
            ]),
        );
        if i == app.past.at {
            mark(buf, row);
        }
    }
    thumb(buf, inside, app.past.first, total);
    let inside = panel(buf, detail, "", false);
    let lines = summary::lines(&app.sys, &app.past.runs[app.past.at], inside.width as usize);
    app.past.scroll = app.past.scroll.min(lines.len().saturating_sub(inside.height as usize));
    for (y, l) in lines.iter().skip(app.past.scroll).take(inside.height as usize).enumerate() {
        line(buf, inside, y as u16, l);
    }
    thumb(buf, inside, app.past.scroll, lines.len());
}

fn search(app: &mut App, buf: &mut Buffer, area: Rect) {
    let text = app.past.search.clone().unwrap_or_default();
    let [top, list] = Layout::vertical([Constraint::Length(3), Constraint::Min(4)]).areas(area);
    let inside = panel(buf, top, tr!(" Search a package ", " Buscar un paquete "), app.past.typing);
    let mut l = vec![b("› ", theme::neon_pink()), b(text.clone(), theme::CYAN)];
    if app.past.typing {
        l.push(t("█", theme::neon_cyan()));
    }
    line(buf, inside, 0, &Line::from(l));

    let total = app.past.found.len();
    let title = if total > 0 { format!(" {} ", count(total, &tr!("change", "cambio"), &tr!("changes", "cambios"))) } else { String::new() };
    let inside = panel(buf, list, title, !app.past.typing);
    if total == 0 {
        let say = if text.trim().is_empty() {
            tr!(
                "Type a name: everything pacman has ever done to it will come up.",
                "Escribe un nombre: saldrá todo lo que pacman ha hecho con él."
            )
        } else {
            tr!("pacman has done nothing with that name.", "pacman no ha hecho nada con ese nombre.")
        };
        line(buf, inside, 0, &Line::from(t(say, theme::MUTED)));
        return;
    }
    scroll_to(&mut app.past.first, app.past.at, total, inside.height as usize);
    let room = inside.width as usize;
    let name_w = app.past.found.iter().map(|e| e.change.name.chars().count()).max().unwrap_or(0).min(room / 3);
    for (y, (i, e)) in app.past.found.iter().enumerate().skip(app.past.first).take(inside.height as usize).enumerate() {
        let row = Rect { y: inside.y + y as u16, height: 1, ..inside };
        let (verb, color) = match e.action {
            Action::Upgraded => (tr!("upgraded", "actualizado"), theme::ACCENT),
            Action::Installed => (tr!("installed", "instalado"), theme::CYAN),
            Action::Removed => (tr!("removed", "quitado"), theme::PINK_HI),
            Action::Downgraded => (tr!("downgraded", "rebajado"), theme::PINK_HI),
            Action::Reinstalled => (tr!("reinstalled", "reinstalado"), theme::MUTED),
        };
        let when = format!("{:<12} {}  ", i18n::date(e.when.date_naive()), e.when.format("%H:%M"));
        let mut l = vec![Span::raw("  "), t(when, theme::MUTED), t(fit(&verb, 12), color), t(fit(&e.change.name, name_w + 2), theme::TEXT)];
        l.extend(if e.change.new.is_empty() {
            vec![t(e.change.old.clone(), theme::MUTED)]
        } else {
            versions(&e.change.old, &e.change.new, room.saturating_sub(name_w + 38))
        });
        line(buf, row, 0, &Line::from(l));
        if i == app.past.at && !app.past.typing {
            mark(buf, row);
        }
    }
    thumb(buf, inside, app.past.first, total);
}
