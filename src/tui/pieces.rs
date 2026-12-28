//! Shared pieces: frames, the wordmark, text cut to size.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Widget};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use super::theme::{self, ACCENT, CYAN, MUTED, OUTLINE, PINK, TEXT};

pub fn t(text: impl Into<String>, color: Color) -> Span<'static> {
    Span::styled(text.into(), Style::default().fg(color))
}

pub fn b(text: impl Into<String>, color: Color) -> Span<'static> {
    Span::styled(text.into(), Style::default().fg(color).add_modifier(Modifier::BOLD))
}

fn block<'a>(title: impl Into<Line<'a>>, border: Style, style: Style) -> Block<'a> {
    Block::default().borders(Borders::ALL).border_type(BorderType::Rounded).border_style(border).title(title.into()).title_style(style)
}

/// Draws a panel and returns what is inside, with a column of air at each side.
pub fn panel(buf: &mut Buffer, area: Rect, title: impl Into<Line<'static>>, focus: bool) -> Rect {
    let p = if focus {
        block(title, Style::default().fg(ACCENT).add_modifier(Modifier::BOLD), theme::title_focused())
    } else {
        block(title, Style::default().fg(OUTLINE), theme::title())
    };
    framed(buf, area, p)
}

/// The pink frame of the structure: the header and the windows.
pub fn frame(buf: &mut Buffer, area: Rect, title: impl Into<Line<'static>>) -> Rect {
    framed(buf, area, block(title, Style::default().fg(PINK), theme::title_focused()))
}

fn framed(buf: &mut Buffer, area: Rect, block: Block) -> Rect {
    let r = block.inner(area);
    block.render(area, buf);
    Rect { x: r.x + 1, width: r.width.saturating_sub(2), ..r }
}

/// A centred window over everything else.
pub fn window(buf: &mut Buffer, area: Rect, width: u16, height: u16, title: &str) -> Rect {
    let (w, h) = (width.min(area.width.saturating_sub(2)), height.min(area.height.saturating_sub(2)));
    let place = Rect::new(area.x + (area.width - w) / 2, area.y + (area.height - h) / 2, w, h);
    Clear.render(place, buf);
    framed(
        buf,
        place,
        block(format!(" {title} "), Style::default().fg(PINK), theme::title_focused()).style(Style::default().bg(theme::SURFACE)),
    )
}

/// `update` in purple, `LITE` in pink and the cyan block.
pub fn wordmark() -> Vec<Span<'static>> {
    vec![b("update", theme::neon_accent()), b("LITE", theme::neon_pink()), t("█", theme::neon_cyan())]
}

/// Cuts on the right, with an ellipsis.
pub fn cut(s: &str, width: usize) -> String {
    if s.width() <= width {
        return s.to_string();
    }
    let (mut out, mut w) = (String::new(), 0);
    for c in s.chars() {
        let x = c.width().unwrap_or(0);
        if w + x + 1 > width {
            break;
        }
        out.push(c);
        w += x;
    }
    if width > 0 {
        out.push('…');
    }
    out
}

/// Exactly that width: cuts it or fills it.
pub fn fit(s: &str, width: usize) -> String {
    let s = cut(s, width);
    let gap = width.saturating_sub(s.width());
    s + &" ".repeat(gap)
}

/// The same, against the right.
pub fn fit_right(s: &str, width: usize) -> String {
    let s = cut(s, width);
    " ".repeat(width.saturating_sub(s.width())) + &s
}

/// Splits a text in lines of that width, by words. What does not fit in a line is broken.
pub fn wrap(s: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    let mut out = Vec::new();
    for paragraph in s.lines() {
        let mut line = String::new();
        for word in paragraph.split(' ') {
            let mut word = word.to_string();
            if !line.is_empty() && line.width() + 1 + word.width() > width {
                out.push(std::mem::take(&mut line));
            }
            if word.width() > width {
                let mut parts = chop(&word, width);
                word = parts.pop().unwrap_or_default();
                out.extend(parts);
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(&word);
        }
        out.push(line);
    }
    out
}

/// Cuts a line in pieces of a width, spaces included: for text where every character counts.
pub fn chop(s: &str, width: usize) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut used = 0;
    for c in s.chars() {
        let w = c.width().unwrap_or(0);
        if used + w > width.max(1) && used > 0 {
            out.push(String::new());
            used = 0;
        }
        used += w;
        out.last_mut().expect("there is always one").push(c);
    }
    out
}

/// Writes a line inside an area. What does not fit ends in an ellipsis, so it does not look whole.
pub fn line(buf: &mut Buffer, area: Rect, row: u16, l: &Line) {
    if row < area.height && area.width > 0 {
        let (x, _) = buf.set_line(area.x, area.y + row, l, area.width);
        if l.width() > area.width as usize && l.to_string().trim_end().width() > area.width as usize {
            buf[(x.max(area.x + 1) - 1, area.y + row)].set_symbol("…");
        }
    }
}

pub fn width(spans: &[Span]) -> usize {
    spans.iter().map(Span::width).sum()
}

/// Two groups in one line, one at each side. When both do not fit, the left one stays.
pub fn ends(mut left: Vec<Span<'static>>, right: Vec<Span<'static>>, total: usize) -> Line<'static> {
    let (a, b) = (width(&left), width(&right));
    if a + b < total {
        left.push(Span::raw(" ".repeat(total - a - b)));
        left.extend(right);
    }
    Line::from(left)
}

/// The purplefly progress bar, with a pulse of light that runs through what is done.
pub fn bar(fraction: f64, width: usize) -> Vec<Span<'static>> {
    let full = ((fraction.clamp(0.0, 1.0) * width as f64).round() as usize).min(width);
    let clock = theme::clock();
    let mut out = Vec::new();
    if clock == 0.0 {
        out.push(t("█".repeat(full), ACCENT));
    } else {
        let head = (clock * 18.0) % (width as f64 + 14.0) - 7.0;
        out.extend((0..full).map(|i| {
            let near = (1.0 - (i as f64 - head).abs() / 5.0).clamp(0.0, 1.0);
            t("█", theme::mix(ACCENT, CYAN, near * 0.8))
        }));
    }
    out.push(t("░".repeat(width - full), OUTLINE));
    out
}

/// A turning point, for what is working.
pub fn spinner() -> &'static str {
    const TURN: [&str; 8] = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧"];
    if theme::clock() == 0.0 { "●" } else { TURN[(theme::clock() * 12.0) as usize % TURN.len()] }
}

/// `1.0-1 → 1.2-1`, with what changes in the new one standing out.
pub fn versions(old: &str, new: &str, room: usize) -> Vec<Span<'static>> {
    if old.is_empty() {
        return vec![t(cut(new, room), CYAN)];
    }
    let same = old.char_indices().zip(new.chars()).take_while(|((_, a), b)| a == b).map(|((i, a), _)| i + a.len_utf8()).last().unwrap_or(0);
    // A whole component changes, not half a number: 1.18 → 1.19 marks 19.
    let same = if same == new.len() { 0 } else { new[..same].rfind(|c: char| !c.is_ascii_alphanumeric()).map_or(0, |i| i + 1) };
    let half = room.saturating_sub(3);
    let left = cut(old, half / 2);
    let rest = half - left.width();
    let (kept, changed) = (cut(&new[..same], rest), &new[same..]);
    let changed = cut(changed, rest.saturating_sub(kept.width()));
    vec![t(left, MUTED), t(" → ", MUTED), t(kept, TEXT), t(changed, CYAN)]
}

/// Moves the first visible row so that the chosen one is seen.
pub fn scroll_to(first: &mut usize, at: usize, total: usize, room: usize) {
    if at < *first {
        *first = at;
    }
    if room > 0 && at >= *first + room {
        *first = at + 1 - room;
    }
    *first = (*first).min(total.saturating_sub(room));
}

/// Marks the chosen row.
pub fn mark(buf: &mut Buffer, row: Rect) {
    buf.set_style(row, Style::default().bg(theme::SURFACE_HI2).add_modifier(Modifier::BOLD));
    if let Some(c) = buf.cell_mut((row.x, row.y)) {
        c.set_symbol("▌").set_fg(theme::neon_accent());
    }
}

/// How much there is above and below, on the right border of a panel.
pub fn thumb(buf: &mut Buffer, inside: Rect, first: usize, total: usize) {
    let room = inside.height as usize;
    if total <= room || room == 0 {
        return;
    }
    let size = (room * room / total).max(1);
    let top = first * (room - size) / (total - room).max(1);
    for y in top..(top + size).min(room) {
        if let Some(c) = buf.cell_mut((inside.right() + 1, inside.y + y as u16)) {
            c.set_symbol("┃").set_fg(MUTED);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(v: Vec<Span>) -> String {
        v.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn text_fits_where_it_has_to() {
        assert_eq!((cut("repository", 6), cut("abc", 3), cut("abc", 0)), ("repos…".into(), "abc".into(), String::new()));
        assert_eq!((fit("ab", 4), fit_right("ab", 4)), ("ab  ".into(), "  ab".into()));
        assert_eq!(wrap("one two three", 7), ["one two", "three"]);
        assert_eq!(wrap("a\n\nabcdefgh ij", 4), ["a", "", "abcd", "efgh", "ij"]);
        assert_eq!(wrap("ññññ", 2), ["ññ", "ññ"]);
    }

    #[test]
    fn versions_show_what_changes() {
        let v = versions("7.4.0-6", "7.4.1-1", 40);
        assert_eq!(plain(v.clone()), "7.4.0-6 → 7.4.1-1");
        assert_eq!(v[3].content, "1-1");
        assert_eq!(versions("1.18-1", "1.19-1", 40)[3].content, "19-1");
        assert_eq!(plain(versions("", "2.0-1", 40)), "2.0-1");
        assert_eq!(plain(versions("1-1", "1-1", 40)), "1-1 → 1-1");
        for room in 0..30 {
            assert!(width(&versions("1.2.3.r45.gabcdef-1", "1.2.3.r46.gfedcba-1", room)) <= room.max(4) + 1, "{room}");
        }
    }

    #[test]
    fn a_bar_always_has_the_same_width() {
        for clock in [0, 1234] {
            theme::set_clock(clock);
            for f in [-1.0, 0.0, 0.5, 1.0, 2.0] {
                assert_eq!(width(&bar(f, 10)), 10);
            }
        }
        theme::set_clock(0);
    }

    #[test]
    fn the_chosen_row_is_always_in_sight() {
        let mut first = 0;
        scroll_to(&mut first, 9, 20, 5);
        assert_eq!(first, 5);
        scroll_to(&mut first, 2, 20, 5);
        assert_eq!(first, 2);
        first = 18;
        scroll_to(&mut first, 19, 20, 5);
        assert_eq!(first, 15);
    }
}
