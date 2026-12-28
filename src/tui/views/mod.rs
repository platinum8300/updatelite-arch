//! Puts each frame together: header, the current view, the key bar and whatever goes on top.

mod history;
mod news;
mod pacnew;
mod splash;
pub mod summary;
mod update;
mod windows;

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};

use super::app::{App, Hit, Stage, View, Window};
use super::pieces::{b, ends, frame, line, t, width, wordmark};
use super::{neon, theme};
use crate::i18n;

/// Below this nothing readable fits.
pub const SMALLEST: (u16, u16) = (60, 16);

pub fn draw(app: &mut App, buf: &mut Buffer) {
    let area = buf.area;
    app.zones.clear();
    if area.width < SMALLEST.0 || area.height < SMALLEST.1 {
        let (w, h) = SMALLEST;
        line(
            buf,
            area,
            area.height / 2,
            &Line::from(t(crate::t!("updateLITE needs at least {w}×{h}", "updateLITE necesita al menos {w}×{h}"), theme::PINK_HI)),
        );
        return;
    }
    if app.stage == Stage::Checking {
        splash::draw(app, buf, area);
    } else {
        let [head, body, foot] = Layout::vertical([Constraint::Length(3), Constraint::Min(5), Constraint::Length(1)]).areas(area);
        header(app, buf, head);
        match app.view {
            View::Update => update::draw(app, buf, body),
            View::Pacnew => pacnew::draw(app, buf, body),
            View::News => news::draw(app, buf, body),
            View::History => history::draw(app, buf, body),
        }
        keys(app, buf, foot);
        neon::light(buf, area);
    }
    windows::draw(app, buf, area);
}

fn header(app: &mut App, buf: &mut Buffer, area: Rect) {
    let inside = frame(buf, area, "");
    let bad = app.report.as_ref().is_some_and(|r| !r.ok()) || app.preview.locked.is_some();
    let mut left = vec![t("● ", if bad { theme::neon_pink() } else { theme::neon_cyan() })];
    left.extend(wordmark());
    if area.width >= 100 {
        left.push(t(format!(" · {}", app.distro), theme::LAVENDER));
    }
    let now = chrono::Local::now();
    left.push(t(" · ", theme::MUTED));
    if area.width >= 80 {
        left.push(t(format!("{} ", i18n::date(now.date_naive())), theme::LAVENDER));
    }
    left.push(b(now.format("%H:%M:%S").to_string(), theme::CYAN));

    let long = area.width >= 116;
    let mut right: Vec<Span> = Vec::new();
    let mut places = Vec::new();
    for (i, v) in View::ALL.iter().enumerate() {
        let active = *v == app.view;
        let mut name = if long || active { format!("{} {}", i + 1, v.name()) } else { (i + 1).to_string() };
        let (count, loud) = match v {
            View::Pacnew => (app.preview.pacnew.len(), false),
            View::News => (app.preview.unread_news().count(), true),
            _ => (0, false),
        };
        if count > 0 && long {
            name += &format!(" {count}");
        }
        places.push((width(&right), name.chars().count(), *v));
        right.push(match (active, loud && count > 0) {
            (true, _) => b(name, theme::neon_accent()),
            (false, true) => b(name, theme::loud_pink()),
            (false, false) => t(name, theme::MUTED),
        });
        right.push(Span::raw(if i == 3 {
            ""
        } else if long {
            "   "
        } else {
            "  "
        }));
    }
    let total = inside.width as usize;
    let taken = width(&right);
    if width(&left) + taken < total {
        app.zones.extend(
            places.into_iter().map(|(x, w, v)| (Rect::new(inside.x + (total - taken + x) as u16, inside.y, w as u16, 1), Hit::View(v))),
        );
    }
    line(buf, inside, 0, &ends(left, right, total));
}

fn keys(app: &App, buf: &mut Buffer, area: Rect) {
    use crate::t as tr;
    let open = matches!(app.window, Window::None);
    let sides = || ("←→", if app.narrow { tr!("phase", "fase") } else { tr!("panel", "panel") });
    let pairs: Vec<(&str, String)> = match app.view {
        View::Update if app.log_open => vec![
            ("↑↓", tr!("move", "mover")),
            (i18n::word("End", "Fin"), tr!("follow", "seguir")),
            ("l", tr!("close the log", "cerrar el registro")),
            ("q", if app.stage == Stage::Running { tr!("stop", "parar") } else { tr!("quit", "salir") }),
        ],
        View::Update => match app.stage {
            Stage::Running => vec![
                ("l", tr!("log", "registro")),
                sides(),
                ("↑↓", tr!("move", "mover")),
                ("q", tr!("stop", "parar")),
                ("?", tr!("help", "ayuda")),
            ],
            Stage::Done => vec![
                ("q", tr!("quit", "salir")),
                ("l", tr!("log", "registro")),
                ("↑↓", tr!("move", "mover")),
                ("r", tr!("check again", "comprobar otra vez")),
                ("?", tr!("help", "ayuda")),
            ],
            _ if app.opts.dry => vec![
                ("↑↓", tr!("choose", "elegir")),
                sides(),
                ("r", tr!("check again", "comprobar otra vez")),
                ("?", tr!("help", "ayuda")),
                ("q", tr!("quit", "salir")),
            ],
            _ => vec![
                ("↵", tr!("update", "actualizar")),
                ("↑↓", tr!("choose", "elegir")),
                sides(),
                (i18n::word("Space", "Espacio"), tr!("tick", "marcar")),
                ("p", tr!("leave the phase out", "excluir la fase")),
                ("r", tr!("check again", "comprobar otra vez")),
                ("?", tr!("help", "ayuda")),
                ("q", tr!("quit", "salir")),
            ],
        },
        View::Pacnew if app.preview.pacnew.is_empty() => vec![("Esc", tr!("back", "volver"))],
        View::Pacnew => vec![
            ("↑↓", tr!("choose", "elegir")),
            ("m", tr!("keep mine", "dejar el mío")),
            ("n", tr!("use the new", "usar el nuevo")),
            ("e", tr!("edit both", "editar los dos")),
            (i18n::word("PgDn", "AvPág"), tr!("scroll", "bajar")),
            ("Esc", tr!("back", "volver")),
        ],
        View::News => vec![
            ("↑↓", tr!("choose", "elegir")),
            ("↵", tr!("open in the browser", "abrir en el navegador")),
            (i18n::word("PgDn", "AvPág"), tr!("scroll", "bajar")),
            ("Esc", tr!("back", "volver")),
        ],
        View::History if app.past.typing => {
            vec![("↵", tr!("see the list", "ver la lista")), ("Esc", tr!("leave the search", "dejar de buscar"))]
        }
        View::History => vec![
            ("↑↓", tr!("choose", "elegir")),
            ("/", tr!("search a package", "buscar un paquete")),
            (i18n::word("PgDn", "AvPág"), tr!("scroll", "bajar")),
            ("Esc", tr!("back", "volver")),
        ],
    };
    let base = theme::keybar();
    let right = match &app.message {
        Some((text, bad, _)) => {
            vec![Span::styled(format!("{text} "), base.fg(if *bad { theme::PINK_HI } else { theme::CYAN }).add_modifier(Modifier::BOLD))]
        }
        None if app.stopping() && app.stage == Stage::Running => {
            vec![Span::styled(tr!("stopping after this phase ", "parando al acabar esta fase "), base.fg(theme::PINK_HI))]
        }
        None => vec![Span::styled(format!("v{} ", env!("CARGO_PKG_VERSION")), base.fg(theme::MUTED))],
    };
    let free = (area.width as usize).saturating_sub(width(&right) + 2);
    let mut left = vec![Span::styled(" ", base)];
    for (k, what) in pairs.into_iter().filter(|_| open) {
        let more = [
            Span::styled(k, base.fg(theme::PINK_HI).add_modifier(Modifier::BOLD)),
            Span::styled(format!(" {what}  "), base.fg(theme::LAVENDER)),
        ];
        if width(&left) + width(&more) > free {
            break;
        }
        left.extend(more);
    }
    line(buf, area, 0, &ends(left, right, area.width as usize));
    buf.set_style(area, base);
}
