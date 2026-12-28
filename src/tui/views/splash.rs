//! What is seen while the system is being looked at: the name in neon, and each check as it ends.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Widget};

use super::super::app::App;
use super::super::pieces::{cut, line, spinner, t, width};
use super::super::{neon, theme};

const UPDATE: [&str; 7] = [
    "                   ██          ██         ",
    "██  ██ █████   █████  ████  █████   ████  ",
    "██  ██ ██  ██ ██  ██     ██  ██    ██  ██ ",
    "██  ██ ██  ██ ██  ██  █████  ██    ██████ ",
    "██  ██ █████  ██  ██ ██  ██  ██    ██     ",
    " █████ ██      █████  █████   ███   ████  ",
    "       ██                                 ",
];
const LITE: [&str; 7] = [
    "██      ████  ██████ ██████",
    "██       ██     ██   ██    ",
    "██       ██     ██   █████ ",
    "██       ██     ██   ██    ",
    "██       ██     ██   ██    ",
    "██████  ████    ██   ██████",
    "                           ",
];
const W_UPDATE: u16 = 42;
const W_LITE: u16 = 27;
/// Both words and the cursor.
const W_ALL: u16 = W_UPDATE + W_LITE + 4;

pub fn draw(app: &App, buf: &mut Buffer, area: Rect) {
    neon::rain(buf, area, 7, 0.35);
    // One word over the other when there is no room for both.
    let stacked = area.width < W_ALL + 4;
    let (w, h) = if stacked { (W_UPDATE, 12) } else { (W_ALL, 7) };
    let checks = checks(app, (area.width as usize).saturating_sub(8).min(74));
    let phrase = app.cfg.interface.phrases && area.height as usize >= h as usize + checks.len() + 5;
    let tall = h + 1 + checks.len() as u16 + if phrase { 2 } else { 0 };
    let (x, y) = (area.x + (area.width - w) / 2, area.y + area.height.saturating_sub(tall) / 2);
    let around = Rect::new(x.saturating_sub(3), y.saturating_sub(1), w + 6, h + 1);
    Clear.render(around.intersection(area), buf);

    word(buf, &UPDATE, (x, y), theme::ACCENT, theme::LAVENDER, 0);
    let (lx, ly) = if stacked { (x + (W_UPDATE - W_LITE - 3) / 2, y + 6) } else { (x + W_UPDATE, y) };
    word(buf, &LITE, (lx, ly), theme::PINK, theme::PINK_HI, 6);
    let clock = theme::clock();
    if clock == 0.0 || (clock * 1.6).fract() < 0.6 {
        for r in 0..6 {
            buf.set_string(lx + W_LITE + 1, ly + r, "██", Style::default().fg(theme::CYAN));
        }
    }

    let mut row = y + h + 1;
    let mut centred = |buf: &mut Buffer, spans: Vec<Span<'static>>| {
        let w = (width(&spans) as u16).min(area.width);
        let place = Rect::new(area.x + (area.width - w) / 2, row, w, 1);
        Clear.render(Rect::new(place.x.saturating_sub(2), row, w + 4, 1).intersection(area), buf);
        line(buf, place.intersection(area), 0, &Line::from(spans));
        row += 1;
    };
    for l in checks {
        centred(buf, l);
    }
    if phrase {
        centred(buf, vec![]);
        centred(buf, vec![t(cut(app.phrase, area.width as usize - 6), theme::MUTED)]);
    }
}

/// Each letter lights up in its turn, and then a gleam goes over all of them now and then.
fn word(buf: &mut Buffer, rows: &[&str; 7], at: (u16, u16), base: ratatui::style::Color, gleam: ratatui::style::Color, first: u64) {
    let clock = theme::clock();
    for (r, text) in rows.iter().enumerate() {
        for (i, _) in text.chars().enumerate().filter(|(_, c)| *c != ' ') {
            let letter = first + i as u64 / 7;
            let color = if clock == 0.0 {
                base
            } else {
                let on = ((clock - 0.05 * letter as f64) / 0.3).clamp(0.0, 1.0);
                let pass = (1.0 - (f64::from(at.0) + i as f64 - (clock * 55.0) % 200.0).abs() / 9.0).clamp(0.0, 1.0);
                theme::mix(theme::dim(base, 0.15 + 0.85 * on * theme::flicker(clock, letter)), gleam, pass * on)
            };
            if let Some(c) = buf.cell_mut((at.0 + i as u16, at.1 + r as u16)) {
                c.set_char('█').set_fg(color);
            }
        }
    }
}

/// The checks, in as many lines as they need.
fn checks(app: &App, room: usize) -> Vec<Vec<Span<'static>>> {
    let mut lines: Vec<Vec<Span>> = vec![vec![]];
    for (c, how) in &app.checks {
        let name = c.name();
        let more = match how {
            None => vec![t(format!("{} ", spinner()), theme::neon_cyan()), t(name, theme::LAVENDER)],
            Some(Ok(found)) => vec![t("● ", theme::CYAN), t(format!("{name} "), theme::TEXT), t(found.clone(), theme::MUTED)],
            Some(Err(_)) => vec![t("● ", theme::PINK), t(name, theme::PINK_HI)],
        };
        let last = lines.last().map_or(0, |l| width(l));
        if last > 0 && last + 3 + width(&more) > room {
            lines.push(vec![]);
        }
        if let Some(l) = lines.last_mut() {
            if !l.is_empty() {
                l.push(Span::raw("   "));
            }
            l.extend(more);
        }
    }
    lines
}
