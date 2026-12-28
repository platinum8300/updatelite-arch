//! The **purplefly** palette, and its light.
//!
//! 1. **The background is `Color::Reset`**, never black: the transparency is the terminal's.
//! 2. **Three colours with a rank.** Purple holds everything: focus, selection, titles. Pink draws
//!    the structure and brings the bad news. Cyan is what is alive: activity and success.
//! 3. **There is no fourth state.** Whatever went wrong, wholly or in part, is pink.
//! 4. **Every border is rounded.**
//! 5. **Colours are asked for by value**, never by name: the terminal's own palette is themed too.

use std::cell::Cell;

use ratatui::style::{Color, Modifier, Style};

/// Windows.
pub const SURFACE: Color = Color::Rgb(17, 13, 26);
/// The key bar.
pub const SURFACE_HI: Color = Color::Rgb(22, 16, 33);
/// The chosen row.
pub const SURFACE_HI2: Color = Color::Rgb(31, 23, 48);

/// `#b58fff`
pub const ACCENT: Color = Color::Rgb(181, 143, 255);
/// `#d8b4ff`
pub const LAVENDER: Color = Color::Rgb(216, 180, 255);
/// `#e8d8ff`
pub const TEXT: Color = Color::Rgb(232, 216, 255);
/// `#4c3a70`: idle borders and the track of a bar. Too dark for text.
pub const OUTLINE: Color = Color::Rgb(76, 58, 112);
/// `#ff2e8b`
pub const PINK: Color = Color::Rgb(255, 46, 139);
/// `#ff6fae`
pub const PINK_HI: Color = Color::Rgb(255, 111, 174);
/// `#00ffff`
pub const CYAN: Color = Color::Rgb(0, 255, 255);
/// Quiet text that can still be read.
pub const MUTED: Color = Color::Rgb(157, 134, 201);

// ── Light ──────────────────────────────────────────────────────────────────
//
// The interface breathes. What changes is the light and never the hue. With the clock at zero,
// which is what the tests use and what `animation = false` does, every colour is the exact one.

thread_local! {
    static CLOCK_MS: Cell<u64> = const { Cell::new(0) };
    static COLOR: Cell<bool> = const { Cell::new(true) };
}

/// Whether there are colours. Without them, decoration as dark as the rain would be as bright as
/// the text.
pub fn set_color(on: bool) {
    COLOR.with(|c| c.set(on));
}

pub fn color() -> bool {
    COLOR.with(Cell::get)
}

pub fn set_clock(ms: u64) {
    CLOCK_MS.with(|c| c.set(ms));
}

/// Seconds since the program started. Zero means no animation.
pub fn clock() -> f64 {
    CLOCK_MS.with(Cell::get) as f64 / 1000.0
}

fn rgb(c: Color) -> (f64, f64, f64) {
    match c {
        Color::Rgb(r, g, b) => (f64::from(r), f64::from(g), f64::from(b)),
        _ => (0.0, 0.0, 0.0),
    }
}

/// From `a`, with `t` at 0, to `b`, with `t` at 1.
pub fn mix(a: Color, b: Color, t: f64) -> Color {
    let t = t.clamp(0.0, 1.0);
    let ((ar, ag, ab), (br, bg, bb)) = (rgb(a), rgb(b));
    let blend = |x: f64, y: f64| (x + (y - x) * t).round() as u8;
    Color::Rgb(blend(ar, br), blend(ag, bg), blend(ab, bb))
}

/// The same colour with less light.
pub fn dim(c: Color, light: f64) -> Color {
    mix(Color::Rgb(0, 0, 0), c, light)
}

/// A number that looks random and is always the same for the same input.
pub fn noise(n: u64) -> u64 {
    let mut x = n.wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^ (x >> 32)
}

/// Slow breathing, from 1 down to 0 and back.
pub fn breathe(t: f64, period: f64) -> f64 {
    0.5 + 0.5 * (std::f64::consts::TAU * t / period).cos()
}

/// Two beats and a silence.
pub fn heartbeat(t: f64, period: f64) -> f64 {
    let phase = (t / period).fract();
    let pulse = |at: f64, height: f64| height * (-((phase - at) * 13.0).powi(2)).exp();
    (pulse(0.0, 1.0) + pulse(0.2, 0.62) + pulse(1.0, 1.0)).min(1.0)
}

/// A tube that sputters now and then. Nearly always 1.
pub fn flicker(t: f64, seed: u64) -> f64 {
    const WINDOW: f64 = 8.5;
    let slot = (t / WINDOW).floor() as u64;
    let hash = noise(slot.wrapping_add(seed.wrapping_mul(7919)));
    if hash.is_multiple_of(3) {
        return 1.0;
    }
    let start = 0.6 + (hash >> 8) as f64 % 700.0 / 100.0;
    let since = t - slot as f64 * WINDOW - start;
    if !(0.0..0.34).contains(&since) {
        return 1.0;
    }
    if noise(hash.wrapping_add((since / 0.055) as u64)).is_multiple_of(2) { 0.42 } else { 0.92 }
}

fn tube(low: Color, high: Color, still: Color, light: f64) -> Color {
    if clock() == 0.0 { still } else { mix(low, high, light) }
}

pub fn neon_accent() -> Color {
    let t = clock();
    tube(dim(ACCENT, 0.72), LAVENDER, ACCENT, breathe(t, 3.2) * flicker(t, 3))
}

pub fn neon_pink() -> Color {
    let t = clock();
    tube(dim(PINK, 0.6), PINK_HI, PINK, heartbeat(t, 2.4) * flicker(t, 11))
}

/// The same beat for text that has to be read: it never goes below the exact pink.
pub fn loud_pink() -> Color {
    let t = clock();
    tube(PINK, PINK_HI, PINK, heartbeat(t, 2.4))
}

/// For what is working right now.
pub fn neon_cyan() -> Color {
    let t = clock();
    tube(Color::Rgb(0, 150, 170), CYAN, CYAN, 0.35 + 0.65 * breathe(t, 1.3))
}

// ── Styles ─────────────────────────────────────────────────────────────────

pub fn title() -> Style {
    Style::default().fg(LAVENDER).add_modifier(Modifier::BOLD)
}

pub fn title_focused() -> Style {
    Style::default().fg(neon_accent()).add_modifier(Modifier::BOLD)
}

pub fn keybar() -> Style {
    Style::default().bg(SURFACE_HI)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_is_the_canon() {
        let canon = [
            (SURFACE, "#110d1a"),
            (SURFACE_HI, "#161021"),
            (SURFACE_HI2, "#1f1730"),
            (ACCENT, "#b58fff"),
            (LAVENDER, "#d8b4ff"),
            (TEXT, "#e8d8ff"),
            (OUTLINE, "#4c3a70"),
            (PINK, "#ff2e8b"),
            (PINK_HI, "#ff6fae"),
            (CYAN, "#00ffff"),
        ];
        for (color, hex) in canon {
            let Color::Rgb(r, g, b) = color else { panic!("{hex} has to be explicit") };
            assert_eq!(format!("#{r:02x}{g:02x}{b:02x}"), hex);
        }
    }

    #[test]
    fn a_still_clock_gives_the_exact_colours() {
        set_clock(0);
        assert_eq!((neon_accent(), neon_pink(), neon_cyan()), (ACCENT, PINK, CYAN));
        assert_eq!((mix(ACCENT, PINK, 0.0), mix(ACCENT, PINK, 5.0), dim(CYAN, 1.0)), (ACCENT, PINK, CYAN));
    }

    #[test]
    fn the_light_stays_within_bounds() {
        let mut sputters = 0;
        for t in (0..2400).map(|i| f64::from(i) * 0.05) {
            assert!((0.0..=1.0).contains(&heartbeat(t, 2.4)) && (0.0..=1.0).contains(&breathe(t, 3.2)));
            assert!((0.42..=1.0).contains(&flicker(t, 5)));
            sputters += usize::from(flicker(t, 5) < 1.0);
        }
        // Now and then, never a strobe.
        assert!(sputters > 0 && sputters < 120, "{sputters}");
    }
}
