//! The news of archlinux.org, where upgrades that need the user's hand are announced.

use std::path::PathBuf;

use chrono::{DateTime, FixedOffset};

use super::localdb;
use crate::sys::{Sys, write_whole};
use crate::t;

const FEED: &str = "https://archlinux.org/feeds/news/";

#[derive(Clone, Debug, PartialEq)]
pub struct News {
    pub title: String,
    pub link: String,
    pub date: DateTime<FixedOffset>,
    /// Plain text, with a blank line between paragraphs.
    pub body: String,
    /// Published after the last upgrade, and not read yet.
    pub fresh: bool,
}

/// The latest news. Without a network, the last ones that could be read, and the reason.
pub fn latest(sys: &Sys) -> (Vec<News>, Option<String>) {
    let kept = sys.cache.join("news.xml");
    let o = sys.cmd("curl").args(["-fsSL", "--max-time", "8", "-A", "updatelite", FEED]).capture();
    let (text, problem) = if o.ok() && o.out.contains("<item>") {
        let _ = write_whole(&kept, &o.out);
        (o.out, None)
    } else {
        (
            std::fs::read_to_string(kept).unwrap_or_default(),
            Some(t!("the news could not be downloaded", "no se pudieron descargar las noticias")),
        )
    };
    let since = [localdb::last_upgrade(sys), read_until(sys)].into_iter().flatten().max();
    let mut all = parse(&text);
    // The first time there is nothing to compare with, and old news is not news.
    all.iter_mut().for_each(|n| n.fresh = since.is_some_and(|s| n.date > s));
    (all, problem)
}

fn mark_file(sys: &Sys) -> PathBuf {
    sys.state.join("news-read")
}

fn read_until(sys: &Sys) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(std::fs::read_to_string(mark_file(sys)).ok()?.trim()).ok()
}

/// The user has seen these.
pub fn mark_read(sys: &Sys, news: &[News]) {
    if let Some(last) = news.iter().map(|n| n.date).max()
        && read_until(sys).is_none_or(|r| r < last)
    {
        let _ = write_whole(&mark_file(sys), &last.to_rfc3339());
    }
}

fn parse(xml: &str) -> Vec<News> {
    let tag = |item: &str, name: &str| -> Option<String> {
        let (_, rest) = item.split_once(&format!("<{name}>"))?;
        Some(entities(rest.split_once(&format!("</{name}>"))?.0))
    };
    let items = xml.split("<item>").skip(1).map(|i| i.split("</item>").next().unwrap_or(i));
    items
        .filter_map(|i| {
            let date = DateTime::parse_from_rfc2822(&tag(i, "pubDate")?).ok()?;
            Some(News {
                title: entities(&tag(i, "title")?),
                link: tag(i, "link")?,
                date,
                body: plain(&tag(i, "description").unwrap_or_default()),
                fresh: false,
            })
        })
        .collect()
}

fn entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|e| *e <= 10);
        let c = end.and_then(|e| match &rest[1..e] {
            "lt" => Some('<'),
            "gt" => Some('>'),
            "amp" => Some('&'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            n => n
                .strip_prefix('#')
                .and_then(|n| n.strip_prefix('x').map_or_else(|| n.parse().ok(), |h| u32::from_str_radix(h, 16).ok()))
                .and_then(char::from_u32),
        });
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// HTML to text. A blank line separates the paragraphs.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    let mut code = false;
    while let Some(i) = rest.find('<') {
        push(&mut out, &rest[..i], code);
        let Some(end) = rest[i..].find('>') else { break };
        let tag = rest[i + 1..i + end].to_lowercase();
        rest = &rest[i + end + 1..];
        match tag.split_whitespace().next().unwrap_or("") {
            "br" | "br/" => newline(&mut out),
            "p" | "/p" | "ul" | "ol" | "/ul" | "/ol" | "h1" | "h2" | "h3" | "/h1" | "/h2" | "/h3" if !out.ends_with("· ") => {
                newline(&mut out);
                if !out.is_empty() && !out.ends_with("\n\n") {
                    out.push('\n');
                }
            }
            "li" => {
                newline(&mut out);
                out.push_str("· ");
            }
            "pre" => {
                newline(&mut out);
                code = true;
            }
            "/pre" => {
                newline(&mut out);
                code = false;
            }
            "code" => code = true,
            "/code" => code = false,
            _ => {}
        }
    }
    push(&mut out, rest, code);
    let out = entities(&out);
    let mut lines: Vec<&str> = out.trim().lines().map(str::trim_end).collect();
    // The points of a list go together, whatever its HTML looks like.
    let point = |l: Option<&&str>| l.is_some_and(|l| l.starts_with('·'));
    let mut i = 1;
    while i + 1 < lines.len() {
        if lines[i].is_empty() && (lines[i + 1].is_empty() || point(lines.get(i - 1)) && point(lines.get(i + 1))) {
            lines.remove(i);
        } else {
            i += 1;
        }
    }
    lines.join("\n")
}

/// Line feeds only mean something inside code.
fn push(out: &mut String, text: &str, code: bool) {
    if code {
        out.push_str(text);
        return;
    }
    for (i, w) in text.split(char::is_whitespace).enumerate() {
        if i > 0 && !out.is_empty() && !out.ends_with([' ', '\n']) {
            out.push(' ');
        }
        out.push_str(w);
    }
}

fn newline(out: &mut String) {
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<rss><channel><title>Arch Linux</title><item><title>a &amp;amp; b need care</title><link>https://archlinux.org/news/a/</link><description>&lt;p&gt;Run
&lt;code&gt;pacman -Syu
x&lt;/code&gt; now, &lt;a href="x"&gt;please&lt;/a&gt;.&lt;/p&gt;
&lt;ul&gt;&lt;li&gt;one&lt;/li&gt;&lt;li&gt;two &amp;lt;3&lt;/li&gt;&lt;/ul&gt;</description><pubDate>Thu, 24 Dec 2026 19:10:55 +0000</pubDate></item><item><title>older</title><link>l</link><description></description><pubDate>Thu, 01 Jan 2026 00:00:00 +0000</pubDate></item><item><title>broken</title></item></channel></rss>"#;

    #[test]
    fn reads_the_feed() {
        let n = parse(XML);
        assert_eq!(n.len(), 2);
        assert_eq!((n[0].title.as_str(), n[0].link.as_str()), ("a & b need care", "https://archlinux.org/news/a/"));
        assert_eq!(n[0].body, "Run pacman -Syu\nx now, please.\n\n· one\n· two <3");
        assert_eq!(entities("&#39;&#x41;&nope; & &"), "'A&nope; & &");
    }

    #[test]
    fn only_what_came_after_the_last_upgrade_is_fresh() {
        let d = tempfile::tempdir().unwrap();
        let sys = Sys { root: d.path().into(), cache: d.path().join("c"), state: d.path().join("s"), path: "".into(), ..Sys::real() };
        write_whole(&sys.cache.join("news.xml"), XML).unwrap();
        let fresh = |s: &Sys| latest(s).0.iter().filter(|n| n.fresh).count();
        assert_eq!(fresh(&sys), 0);
        write_whole(&d.path().join("var/log/pacman.log"), "[2026-12-20T10:00:00+0100] [PACMAN] starting full system upgrade\n").unwrap();
        let (news, problem) = latest(&sys);
        assert!(problem.is_some());
        assert_eq!(news.iter().map(|n| n.fresh).collect::<Vec<_>>(), [true, false]);
        mark_read(&sys, &news);
        assert_eq!(fresh(&sys), 0);
    }
}
