//! The light. One pass over the finished frame turns every border into a neon tube, with a current
//! that runs through all of them. Screens know nothing about it.

use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::Color;

use super::theme::{self, ACCENT, CYAN, LAVENDER, OUTLINE, PINK, PINK_HI, dim, mix};

/// Width of the band of light, in cells, and cells it advances per second.
const BAND: f64 = 26.0;
const SPEED: f64 = 62.0;

fn is_tube(symbol: &str) -> bool {
    matches!(symbol, "╭" | "╮" | "╰" | "╯" | "─" | "│" | "├" | "┤" | "┬" | "┴" | "┼")
}

/// Cells left for the current to get here. Negative when it has gone by. Rows count double: a cell
/// is twice as tall as it is wide.
fn ahead(x: u16, y: u16, t: f64, span: f64) -> f64 {
    let head = (t * SPEED) % (span + BAND * 2.0) - BAND;
    f64::from(x) + f64::from(y) * 2.0 - head
}

/// Lights every border of the frame.
pub fn light(buf: &mut Buffer, area: Rect) {
    let t = theme::clock();
    if t == 0.0 {
        return;
    }
    let (beat, breath, quick) = (theme::heartbeat(t, 2.4), theme::breathe(t, 3.2), theme::breathe(t, 1.3));
    let (pink, accent, cyan) = (theme::flicker(t, 11), theme::flicker(t, 3), theme::flicker(t, 23));
    let span = f64::from(area.width) + f64::from(area.height) * 2.0;
    for y in area.top()..area.bottom() {
        for x in area.left()..area.right() {
            let Some(cell) = buf.cell_mut((x, y)) else { continue };
            if !is_tube(cell.symbol()) {
                continue;
            }
            let distance = ahead(x, y, t, span);
            let sweep = if distance.abs() >= BAND { 0.0 } else { (1.0 - distance.abs() / BAND).powi(2) };
            // Cyan at the head and pink behind. The change is short because halfway between the two
            // there is only a dirty blue.
            let current = mix(PINK_HI, CYAN, 0.5 + distance / BAND * 3.0);
            cell.fg = match cell.fg {
                PINK => mix(mix(dim(PINK, 0.55), PINK_HI, (0.28 + 0.72 * beat) * pink), current, sweep * 0.8),
                ACCENT => mix(mix(dim(ACCENT, 0.7), LAVENDER, (0.25 + 0.75 * breath) * accent), current, sweep * 0.8),
                OUTLINE => mix(mix(OUTLINE, ACCENT, 0.12 * breath), current, sweep * 0.95),
                CYAN => mix(mix(Color::Rgb(0, 150, 170), CYAN, (0.3 + 0.7 * quick) * cyan), Color::Rgb(190, 255, 255), sweep * 0.6),
                other => other,
            };
        }
    }
}

/// Rain of data, for the empty margins. It is only decoration, and dark enough never to be taken
/// for information.
pub fn rain(buf: &mut Buffer, area: Rect, seed: u64, density: f64) {
    const GLYPHS: &[u8] = b"0123456789abcdef";
    if !theme::color() {
        return;
    }
    let t = theme::clock();
    for column in 0..area.width {
        let hash = theme::noise(seed.wrapping_add(u64::from(column)));
        if (hash % 1000) as f64 / 1000.0 > density {
            continue;
        }
        let speed = 3.0 + (hash >> 10) as f64 % 9.0;
        let length = 4 + (hash >> 20) % u64::from(area.height.max(5) / 2 + 3);
        let travel = f64::from(area.height) + length as f64 + (hash >> 30) as f64 % 18.0;
        let head = (t * speed + (hash >> 40) as f64 % travel) % travel;
        for row in 0..area.height {
            let behind = head - f64::from(row);
            if behind < 0.0 || behind > length as f64 {
                continue;
            }
            let color =
                if behind < 1.0 { dim(CYAN, 0.75) } else { mix(dim(OUTLINE, 0.5), mix(OUTLINE, PINK, 0.3), 1.0 - behind / length as f64) };
            let tick = (t * (2.0 + (hash >> 50) as f64 % 5.0)) as u64;
            let glyph = GLYPHS[theme::noise(hash ^ u64::from(row) ^ tick.wrapping_mul(31)) as usize % GLYPHS.len()] as char;
            if let Some(cell) = buf.cell_mut((area.x + column, area.y + row)) {
                cell.set_char(glyph);
                cell.fg = color;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Style;

    #[test]
    fn a_still_clock_changes_nothing() {
        theme::set_clock(0);
        let area = Rect::new(0, 0, 8, 1);
        let mut buf = Buffer::empty(area);
        buf.set_string(0, 0, "╭─ ok ─╮", Style::default().fg(PINK));
        let copy = buf.clone();
        light(&mut buf, area);
        assert_eq!(buf, copy);
    }

    #[test]
    fn only_borders_light_up() {
        theme::set_clock(500);
        let area = Rect::new(0, 0, 8, 1);
        let mut buf = Buffer::empty(area);
        buf.set_string(0, 0, "╭─ ok ─╮", Style::default().fg(PINK));
        light(&mut buf, area);
        assert_ne!(buf[(0, 0)].fg, PINK);
        assert_eq!(buf[(3, 0)].fg, PINK);
        theme::set_clock(0);
    }

    #[test]
    fn the_rain_stays_in_its_place() {
        theme::set_clock(900);
        let mut buf = Buffer::empty(Rect::new(0, 0, 20, 10));
        rain(&mut buf, Rect::new(5, 2, 8, 4), 7, 1.0);
        rain(&mut buf, Rect::new(0, 0, 0, 0), 7, 1.0);
        for (x, y) in (0..20).flat_map(|x| (0..10).map(move |y| (x, y))) {
            assert!((5..13).contains(&x) && (2..6).contains(&y) || buf[(x, y)].symbol() == " ", "{x},{y}");
        }
        theme::set_clock(0);
    }
}
