//! Writes the screens, with sample data, as JSON for `tools/shot.py` to turn into pictures.
//!
//! ```text
//! cargo run --example shots -- FOLDER [COLUMNS ROWS] [es|en]
//! ```

#[path = "../tests/common/sample.rs"]
mod sample;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::style::{Color, Modifier};
use updatelite::i18n::{self, Lang};
use updatelite::tui::app::{App, View};
use updatelite::tui::{theme, views};

fn save(app: &mut App, (w, h): (u16, u16), path: &std::path::Path) {
    let mut t = Terminal::new(TestBackend::new(w, h)).expect("a buffer always works");
    t.draw(|f| views::draw(app, f.buffer_mut())).expect("a buffer always works");
    let hex = |c: Color| match c {
        Color::Rgb(r, g, b) => format!("#{r:02x}{g:02x}{b:02x}"),
        _ => String::new(),
    };
    let b = t.backend().buffer();
    let cells: Vec<_> =
        b.content().iter().map(|c| serde_json::json!([c.symbol(), hex(c.fg), hex(c.bg), c.modifier.contains(Modifier::BOLD)])).collect();
    std::fs::write(path, serde_json::json!({ "w": w, "h": h, "cells": cells }).to_string()).expect("the folder has to exist");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = std::path::PathBuf::from(args.first().expect("a folder"));
    let size = (args.get(1).map_or(140, |n| n.parse().expect("columns")), args.get(2).map_or(38, |n| n.parse().expect("rows")));
    i18n::set(if args.iter().any(|a| a == "en") { Lang::En } else { Lang::Es });
    theme::set_clock(2350);
    let key = |a: &mut App, c| a.key(KeyEvent::new(c, KeyModifiers::NONE));
    let shot = |name: &str, mut t: sample::Table, how: &dyn Fn(&mut App)| {
        how(&mut t.app);
        save(&mut t.app, size, &dir.join(format!("{name}.json")));
    };
    shot("1-splash", sample::checking(), &|_| {});
    shot("2-preview", sample::proposed(), &|a| a.time = 1.6);
    shot("3-preview-aur", sample::proposed(), &|a| {
        key(a, KeyCode::Char(']'));
        key(a, KeyCode::End);
    });
    shot("4-cleanup", sample::proposed(), &|a| (0..3).for_each(|_| key(a, KeyCode::Char(']'))));
    shot("5-running", sample::working(), &|_| {});
    shot("6-question", sample::working(), &|a| drop(sample::ask(a, sample::question())));
    shot("7-done", sample::ended(false), &|_| {});
    shot("8-failed", sample::ended(true), &|_| {});
    shot("9-pacnew", sample::ended(false), &|a| a.go(View::Pacnew));
    shot("10-news", sample::ended(false), &|a| a.go(View::News));
    shot("11-history", sample::ended(false), &|a| a.go(View::History));
    shot("12-search", sample::ended(false), &|a| {
        a.go(View::History);
        "/firefox".chars().for_each(|c| key(a, KeyCode::Char(c)));
    });
    shot("13-help", sample::proposed(), &|a| key(a, KeyCode::Char('?')));
}
