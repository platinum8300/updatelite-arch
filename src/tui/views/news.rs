//! The news of archlinux.org.

use ratatui::buffer::Buffer;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};

use super::super::app::App;
use super::super::pieces::{b, line, mark, panel, scroll_to, t, thumb, wrap};
use super::super::theme;
use crate::i18n;
use crate::t as tr;

pub fn draw(app: &mut App, buf: &mut Buffer, area: Rect) {
    let news = &app.preview.news;
    if news.is_empty() {
        let inside = panel(buf, area, tr!(" News ", " Noticias "), true);
        line(
            buf,
            inside,
            0,
            &Line::from(vec![
                t("● ", theme::PINK),
                t(
                    tr!("There is no news to show. It may be the connection.", "No hay noticias que enseñar. Puede ser la conexión."),
                    theme::TEXT,
                ),
            ]),
        );
        return;
    }
    let wide = area.width >= 110;
    let [list, body] = if wide {
        Layout::horizontal([Constraint::Percentage(40), Constraint::Min(40)]).areas(area)
    } else {
        Layout::vertical([Constraint::Length((news.len() as u16 + 2).clamp(4, area.height / 3 + 1)), Constraint::Min(6)]).areas(area)
    };
    let inside = panel(buf, list, " archlinux.org ", true);
    let at = app.news_at.min(news.len() - 1);
    let mut first = 0;
    scroll_to(&mut first, at, news.len(), inside.height as usize);
    for (y, (i, n)) in news.iter().enumerate().skip(first).take(inside.height as usize).enumerate() {
        let row = Rect { y: inside.y + y as u16, height: 1, ..inside };
        line(
            buf,
            row,
            0,
            &Line::from(vec![
                Span::raw(" "),
                t(if n.fresh { "● " } else { "  " }, theme::PINK),
                t(format!("{:<12} ", i18n::date(n.date.date_naive())), theme::MUTED),
                t(n.title.clone(), theme::TEXT),
            ]),
        );
        if i == at {
            mark(buf, row);
        }
    }
    thumb(buf, inside, first, news.len());

    let n = &news[at];
    let inside = panel(buf, body, "", false);
    let w = inside.width as usize;
    let mut lines: Vec<Line> = wrap(&n.title, w).into_iter().map(|l| Line::from(b(l, theme::neon_accent()))).collect();
    lines.push(Line::from(t(i18n::date(n.date.date_naive()), theme::MUTED)));
    lines.push(Line::default());
    for p in n.body.lines() {
        lines.extend(wrap(p, w).into_iter().map(|l| Line::from(t(l, theme::TEXT))));
        if p.is_empty() {
            lines.push(Line::default());
        }
    }
    lines.push(Line::default());
    lines.push(Line::from(t(n.link.clone(), theme::CYAN)));
    app.news_scroll = app.news_scroll.min(lines.len().saturating_sub(inside.height as usize));
    for (y, l) in lines.iter().skip(app.news_scroll).take(inside.height as usize).enumerate() {
        line(buf, inside, y as u16, l);
    }
    thumb(buf, inside, app.news_scroll, lines.len());
}
