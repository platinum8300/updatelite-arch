//! A terminal without a bottom edge.
//!
//! pacman redraws its progress by moving the cursor up and down over lines it has already printed.
//! This follows those moves and keeps the text each line ends up with, which is what both the log
//! on screen and the code that reads the progress need. Colours are dropped.

use std::collections::{BTreeSet, VecDeque};

/// Lines kept to look back at. A compile prints many thousands.
const KEEP: usize = 6000;
const WIDEST: usize = 2000;
/// Lines that can wait to go to the log file.
const WAITING: usize = 200;

#[derive(Default)]
enum Mode {
    #[default]
    Text,
    Escape,
    Csi(String),
    Osc(bool),
}

#[derive(Default)]
pub struct Term {
    lines: VecDeque<Vec<char>>,
    /// Number of the first line still kept.
    first: usize,
    row: usize,
    col: usize,
    mode: Mode,
    partial: Vec<u8>,
    changed: BTreeSet<usize>,
    /// Lines the cursor has left by a line feed, and how many of them went to the log file.
    reached: usize,
    written: usize,
}

impl Term {
    pub fn new() -> Term {
        Term { lines: VecDeque::from([Vec::new()]), ..Term::default() }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        self.partial.extend_from_slice(bytes);
        let data = std::mem::take(&mut self.partial);
        let mut rest = &data[..];
        loop {
            match std::str::from_utf8(rest) {
                Ok(s) => {
                    s.chars().for_each(|c| self.put(c));
                    return;
                }
                Err(e) => {
                    let (good, bad) = rest.split_at(e.valid_up_to());
                    std::str::from_utf8(good).unwrap_or("").chars().for_each(|c| self.put(c));
                    match e.error_len() {
                        // A character cut by the end of the read: the rest is still to come.
                        None => {
                            self.partial = bad.to_vec();
                            return;
                        }
                        Some(n) => {
                            self.put('\u{fffd}');
                            rest = &bad[n..];
                        }
                    }
                }
            }
        }
    }

    fn put(&mut self, c: char) {
        match std::mem::take(&mut self.mode) {
            Mode::Text => self.text(c),
            Mode::Escape => {
                self.mode = match c {
                    '[' => Mode::Csi(String::new()),
                    ']' | 'P' | '_' | '^' => Mode::Osc(false),
                    _ => Mode::Text,
                }
            }
            Mode::Csi(mut args) => {
                if ('\u{40}'..='\u{7e}').contains(&c) {
                    self.control(c, &args);
                } else if args.len() < 64 {
                    args.push(c);
                    self.mode = Mode::Csi(args);
                }
            }
            Mode::Osc(escaped) => {
                if !(c == '\u{7}' || escaped && c == '\\') {
                    self.mode = Mode::Osc(c == '\u{1b}');
                }
            }
        }
    }

    fn text(&mut self, c: char) {
        match c {
            '\u{1b}' => self.mode = Mode::Escape,
            '\r' => self.col = 0,
            '\n' => {
                self.go_to(self.row + 1);
                self.reached = self.reached.max(self.row);
            }
            '\t' => self.col = (self.col / 8 + 1) * 8,
            '\u{8}' => self.col = self.col.saturating_sub(1),
            c if c.is_control() => {}
            c if self.col < WIDEST => {
                let col = self.col;
                let line = self.current();
                if line.len() <= col {
                    line.resize(col + 1, ' ');
                }
                line[col] = c;
                self.col += 1;
                self.changed.insert(self.row);
            }
            _ => {}
        }
    }

    fn control(&mut self, what: char, args: &str) {
        let n: usize = args.split(';').next().and_then(|a| a.parse().ok()).unwrap_or(0);
        let steps = n.max(1);
        match what {
            'A' | 'F' => {
                let col = self.col;
                self.go_to(self.row.saturating_sub(steps).max(self.first));
                self.col = if what == 'A' { col } else { 0 };
            }
            'B' | 'E' => {
                let col = self.col;
                self.go_to(self.row + steps.min(500));
                self.col = if what == 'B' { col } else { 0 };
            }
            'C' => self.col += steps.min(WIDEST),
            'D' => self.col = self.col.saturating_sub(steps),
            'G' => self.col = steps - 1,
            'K' => {
                let col = self.col;
                let line = self.current();
                match n {
                    0 => line.truncate(col),
                    1 => line.iter_mut().take(col + 1).for_each(|c| *c = ' '),
                    _ => line.clear(),
                }
                self.changed.insert(self.row);
            }
            _ => {}
        }
    }

    fn current(&mut self) -> &mut Vec<char> {
        let i = self.row - self.first;
        &mut self.lines[i]
    }

    fn go_to(&mut self, row: usize) {
        self.row = row;
        self.col = 0;
        while self.first + self.lines.len() <= row {
            self.lines.push_back(Vec::new());
            self.changed.insert(self.first + self.lines.len() - 1);
        }
        while self.lines.len() > KEEP {
            self.lines.pop_front();
            self.first += 1;
        }
    }

    pub fn line(&self, row: usize) -> String {
        let text = row.checked_sub(self.first).and_then(|i| self.lines.get(i));
        text.map(|l| l.iter().collect::<String>().trim_end().to_string()).unwrap_or_default()
    }

    /// The line the cursor is on: a question waits here, without its line feed.
    pub fn cursor(&self) -> (usize, String) {
        (self.row, self.line(self.row))
    }

    /// Up to `n` lines above the cursor.
    pub fn above(&self, n: usize) -> Vec<String> {
        (self.row.saturating_sub(n).max(self.first)..self.row).map(|r| self.line(r)).collect()
    }

    /// Lines that changed since the last call, in order.
    pub fn changes(&mut self) -> Vec<(usize, String)> {
        std::mem::take(&mut self.changed).into_iter().map(|r| (r, self.line(r))).collect()
    }

    /// Lines that are finished, for the log file, each one only once. pacman's downloads are
    /// indented and it goes back to them until something else comes after, so they wait.
    pub fn left(&mut self) -> Vec<String> {
        let ends = |r: &usize| !matches!(self.line(*r).chars().next(), None | Some(' '));
        let done = (self.written..self.reached).rev().find(ends).map_or(self.written, |r| r + 1);
        self.write_up_to(done.max(self.reached.saturating_sub(WAITING)))
    }

    /// What `left` has not given yet, once there is nothing more to come.
    pub fn rest(&mut self) -> Vec<String> {
        let last = (self.written..self.len()).rev().find(|r| !self.line(*r).is_empty()).map_or(self.written, |r| r + 1);
        self.write_up_to(last)
    }

    fn write_up_to(&mut self, end: usize) -> Vec<String> {
        let from = self.written;
        self.written = from.max(end);
        (from..self.written).map(|r| self.line(r)).collect()
    }

    /// How many lines there have been in all.
    pub fn len(&self) -> usize {
        self.first + self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 1 && self.lines[0].is_empty()
    }

    pub fn all(&self) -> Vec<String> {
        (self.first..self.len()).map(|r| self.line(r)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(chunks: &[&str]) -> Vec<String> {
        let mut t = Term::new();
        chunks.iter().for_each(|c| t.feed(c.as_bytes()));
        t.all()
    }

    /// Taken from pacman 7.1: names first, then the cursor goes back up to fill in the progress.
    #[test]
    fn follows_pacman_back_up_the_screen() {
        let lines = after(&[
            ":: Retrieving packages...\r\n one-1-1-any\r\n two-1-1-any\r\n Total (0/2)  0%\r\r\n",
            "\x1b[3F one-1-1-any  310 B 100%\r\x1b[2E Total (1/2)  50%\r\x1b[1E",
        ]);
        assert_eq!(lines, [":: Retrieving packages...", " one-1-1-any  310 B 100%", " two-1-1-any", " Total (1/2)  50%", ""]);
    }

    #[test]
    fn colours_titles_and_cut_characters_do_not_show() {
        let euro = "€".as_bytes();
        let mut t = Term::new();
        t.feed(b"\x1b]0;title\x07\x1b[1;33mC\x1b[m \x1b[?25l");
        t.feed(&euro[..1]);
        t.feed(&euro[1..]);
        t.feed(b"\xff!");
        assert_eq!(t.cursor().1, "C €\u{fffd}!");
    }

    #[test]
    fn a_redrawn_line_is_one_line() {
        assert_eq!(after(&["10%\r\x1b[K20%\r100%\r\nabc\x08d\ttab"]), ["100%", "abd     tab"]);
    }

    #[test]
    fn says_what_changed_and_what_was_left_behind() {
        let mut t = Term::new();
        t.feed(b"one\r\ntwo");
        assert_eq!(t.changes(), [(0, "one".into()), (1, "two".into())]);
        assert_eq!(t.left(), ["one"]);
        t.feed(b"!");
        assert_eq!((t.changes(), t.above(5)), (vec![(1, "two!".into())], vec!["one".into()]));
    }

    /// The log of the first real upgrade said that every download had stayed at 0%.
    #[test]
    fn downloads_are_written_when_they_end() {
        let mut t = Term::new();
        t.feed(b":: Retrieving packages...\r\n one-1-1-any  0%\r\n Total (0/1)  0%\r\n");
        assert_eq!(t.left(), [":: Retrieving packages..."]);
        t.feed(b"\x1b[2F one-1-1-any  100%\r\x1b[1E Total (1/1)  100%\r\x1b[1E");
        assert!(t.left().is_empty());
        t.feed(b"(1/1) checking keys  100%\r\n");
        assert_eq!(t.left(), [" one-1-1-any  100%", " Total (1/1)  100%", "(1/1) checking keys  100%"]);
        t.feed(b"  the end\r\n\r\nno feed");
        assert_eq!((t.left(), t.rest(), t.rest()), (vec![], vec!["  the end".into(), "".into(), "no feed".into()], vec![]));
    }

    #[test]
    fn a_long_build_does_not_grow_without_end() {
        let mut t = Term::new();
        for i in 0..KEEP + 500 {
            t.feed(format!("line {i}\r\n").as_bytes());
        }
        assert_eq!((t.all().len(), t.len()), (KEEP, KEEP + 501));
        assert_eq!(t.line(KEEP + 499), format!("line {}", KEEP + 499));
        t.feed(b"\x1b[99999A up");
        assert!(t.cursor().0 >= t.first);
    }
}
