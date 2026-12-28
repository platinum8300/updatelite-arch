//! The `.pacnew` files, with what changes in each one.

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};

use super::super::app::App;
use super::super::pieces::{chop, cut, line, mark, panel, scroll_to, t, thumb};
use super::super::{neon, theme};
use crate::engine::pacnew::{Line as Diff, in_use};
use crate::i18n::count;
use crate::t as tr;

pub fn draw(app: &mut App, buf: &mut Buffer, area: Rect) {
    let files = app.preview.pacnew.clone();
    if files.is_empty() {
        let inside = panel(buf, area, " .pacnew ", true);
        neon::rain(buf, inside, 5, 0.25);
        let text = tr!("  No configuration files to review  ", "  No hay ficheros de configuración por revisar  ");
        let x = inside.width.saturating_sub(text.chars().count() as u16) / 2;
        line(buf, Rect { x: inside.x + x, width: inside.width - x, ..inside }, inside.height / 2, &Line::from(t(text, theme::LAVENDER)));
        return;
    }
    let wide = area.width >= 110;
    let [list, diff] = if wide {
        Layout::horizontal([Constraint::Percentage(36), Constraint::Min(40)]).areas(area)
    } else {
        Layout::vertical([Constraint::Length((files.len() as u16 + 2).clamp(4, area.height / 3 + 1)), Constraint::Min(6)]).areas(area)
    };

    let title = Line::from(vec![
        Span::raw(" .pacnew "),
        t(format!("· {} ", count(files.len(), &tr!("file", "fichero"), &tr!("files", "ficheros"))), theme::MUTED),
    ]);
    let inside = panel(buf, list, title, true);
    scroll_to(&mut app.pacnew.first, app.pacnew.at, files.len(), inside.height as usize);
    for (y, (i, f)) in files.iter().enumerate().skip(app.pacnew.first).take(inside.height as usize).enumerate() {
        let row = Rect { y: inside.y + y as u16, height: 1, ..inside };
        let mine = in_use(f);
        let folder = mine.parent().map(|p| p.display().to_string() + "/").unwrap_or_default();
        let name = mine.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // The name matters more than the folder, which gives way first.
        let folder = cut(&folder, (row.width as usize).saturating_sub(name.chars().count() + 3));
        line(buf, row, 0, &Line::from(vec![Span::raw("  "), t(folder, theme::MUTED), t(name, theme::TEXT)]));
        if i == app.pacnew.at {
            mark(buf, row);
        }
    }
    thumb(buf, inside, app.pacnew.first, files.len());

    let Some((path, how)) = &app.pacnew.diff else { return };
    let title = Line::from(vec![
        Span::raw(format!(" {} ", in_use(path).file_name().unwrap_or_default().to_string_lossy())),
        t("· ", theme::MUTED),
        t(tr!("- yours", "- el tuyo"), theme::PINK_HI),
        t("  ", theme::MUTED),
        t(tr!("+ the new one ", "+ el nuevo "), theme::CYAN),
    ]);
    let inside = panel(buf, diff, title, false);
    match how {
        Err(why) => line(buf, inside, 0, &Line::from(vec![t("● ", theme::PINK), t(why.clone(), theme::TEXT)])),
        Ok(l) if l.is_empty() => line(
            buf,
            inside,
            0,
            &Line::from(vec![
                t("● ", theme::CYAN),
                t(tr!("They are the same: m removes the .pacnew", "Son iguales: con m se quita el .pacnew"), theme::TEXT),
            ]),
        ),
        Ok(l) => {
            // Whole lines: what changes can be at the very end of one.
            let room = (inside.width as usize).saturating_sub(3);
            let rows: Vec<Span> = l
                .iter()
                .flat_map(|d| {
                    let (sign, text, color) = match d {
                        Diff::Same(s) => (' ', s.as_str(), theme::MUTED),
                        Diff::Mine(s) => ('-', s.as_str(), theme::PINK_HI),
                        Diff::New(s) => ('+', s.as_str(), theme::CYAN),
                        Diff::Skip => (' ', "···", theme::MUTED),
                    };
                    let parts = chop(text, room).into_iter().enumerate();
                    parts.map(move |(i, p)| t(format!("{} {p}", if i == 0 { sign } else { ' ' }), color))
                })
                .collect();
            app.pacnew.scroll = app.pacnew.scroll.min(rows.len().saturating_sub(inside.height as usize));
            for (y, r) in rows.iter().skip(app.pacnew.scroll).take(inside.height as usize).enumerate() {
                line(buf, inside, y as u16, &Line::from(r.clone()));
            }
            thumb(buf, inside, app.pacnew.scroll, rows.len());
        }
    }
}
