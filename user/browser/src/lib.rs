//! Pure-Rust `#![no_std]` URL normalization, HTTPS-first rules, bookmarks, and navigation
//! history for vibeOS `/bin/browser`.

#![no_std]

extern crate alloc;
#[cfg(test)]
extern crate std;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub struct Bookmark {
    pub label: &'static str,
    pub url: &'static str,
}

pub const BOOKMARKS: &[Bookmark] = &[
    Bookmark {
        label: "Example",
        url: "https://example.com",
    },
    Bookmark {
        label: "DuckDuckGo Lite",
        url: "https://lite.duckduckgo.com/lite/",
    },
    Bookmark {
        label: "Hacker News",
        url: "https://news.ycombinator.com",
    },
    Bookmark {
        label: "Rust (Wikipedia)",
        url: "https://en.wikipedia.org/wiki/Rust_(programming_language)",
    },
    Bookmark {
        label: "vibeOS GitHub",
        url: "https://github.com/robcqm-bot/vibeOS",
    },
];

/// Saved bookmarks kept in `/data/etc/browser-bookmarks.txt`.
pub const MAX_BOOKMARKS: usize = 64;
const MAX_BOOKMARK_URL: usize = 2048;

/// Parses the browser's small newline-delimited bookmark file.
///
/// Invalid lines, control characters, duplicates and entries past [`MAX_BOOKMARKS`] are
/// ignored so a damaged preferences file cannot make the home screen grow without bound.
pub fn parse_bookmarks(data: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for line in data.lines() {
        let url = line.trim();
        if valid_bookmark(url) && !urls.iter().any(|saved| saved == url) {
            urls.push(String::from(url));
            if urls.len() == MAX_BOOKMARKS {
                break;
            }
        }
    }
    urls
}

/// Serializes valid saved URLs, one per line, in stable order.
pub fn serialize_bookmarks(urls: &[String]) -> String {
    let mut out = String::new();
    let mut count = 0;
    for url in urls {
        if valid_bookmark(url) && !out.lines().any(|line| line == url) {
            out.push_str(url);
            out.push('\n');
            count += 1;
            if count == MAX_BOOKMARKS {
                break;
            }
        }
    }
    out
}

fn valid_bookmark(url: &str) -> bool {
    url.len() <= MAX_BOOKMARK_URL
        && (url.starts_with("https://") || url.starts_with("http://"))
        && !url.bytes().any(|b| b.is_ascii_control())
}

/// Normalizes user input into an HTTPS-first URL (or DuckDuckGo Lite search if it looks like a query).
pub fn normalize_url(input: &str) -> Option<String> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    if s.starts_with("https://") || s.starts_with("http://") {
        return Some(s.to_string());
    }
    if !s.contains(' ') && s.contains('.') {
        return Some(format!("https://{s}"));
    }
    // Treat plain words as a privacy-respecting DuckDuckGo Lite search.
    let mut encoded = String::with_capacity(s.len() + 32);
    encoded.push_str("https://lite.duckduckgo.com/lite/?q=");
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            encoded.push(b as char);
        } else if b == b' ' {
            encoded.push('+');
        } else {
            let _ = core::fmt::write(&mut encoded, format_args!("%{:02X}", b));
        }
    }
    Some(encoded)
}

/// Keep link labels compact without slicing through a UTF-8 character.
pub fn compact_link_label(url: &str, max_chars: usize) -> String {
    let mut chars = url.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_none() {
        prefix
    } else if max_chars == 0 {
        String::from("…")
    } else {
        let mut compact = url.chars().take(max_chars - 1).collect::<String>();
        compact.push('…');
        compact
    }
}

#[derive(Default)]
pub struct History {
    stack: Vec<String>,
    cursor: usize,
}

impl History {
    pub fn push(&mut self, url: String) {
        if self.stack.get(self.cursor).map(String::as_str) == Some(url.as_str()) {
            return;
        }
        self.stack
            .truncate(self.cursor + usize::from(!self.stack.is_empty()));
        if self.stack.is_empty() {
            self.stack.push(url);
            self.cursor = 0;
        } else {
            self.stack.push(url);
            self.cursor = self.stack.len() - 1;
        }
        if self.stack.len() > 64 {
            self.stack.remove(0);
            self.cursor = self.cursor.saturating_sub(1);
        }
    }

    pub fn back(&mut self) -> Option<String> {
        if !self.can_go_back() {
            return None;
        }
        self.cursor -= 1;
        self.stack.get(self.cursor).cloned()
    }

    pub fn forward(&mut self) -> Option<String> {
        if !self.can_go_forward() {
            return None;
        }
        self.cursor += 1;
        self.stack.get(self.cursor).cloned()
    }

    pub fn can_go_back(&self) -> bool {
        !self.stack.is_empty() && self.cursor > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.cursor + 1 < self.stack.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_https_first_and_queries() {
        assert_eq!(
            normalize_url("example.com").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            normalize_url("https://rust-lang.org").as_deref(),
            Some("https://rust-lang.org")
        );
        assert_eq!(
            normalize_url("vibeOS rust").as_deref(),
            Some("https://lite.duckduckgo.com/lite/?q=vibeOS+rust")
        );
        assert_eq!(normalize_url("   "), None);
    }

    #[test]
    fn history_tracks_back_stack() {
        let mut h = History::default();
        assert!(!h.can_go_back());
        h.push("https://a.test".into());
        h.push("https://b.test".into());
        assert!(h.can_go_back());
        assert_eq!(h.back().as_deref(), Some("https://a.test"));
        assert!(!h.can_go_back());
    }

    #[test]
    fn history_moves_forward_and_discards_the_forward_branch() {
        let mut h = History::default();
        h.push("https://a.test".into());
        h.push("https://b.test".into());
        h.push("https://c.test".into());
        assert_eq!(h.back().as_deref(), Some("https://b.test"));
        assert_eq!(h.back().as_deref(), Some("https://a.test"));
        assert!(h.can_go_forward());
        assert_eq!(h.forward().as_deref(), Some("https://b.test"));
        h.push("https://d.test".into());
        assert!(!h.can_go_forward());
        assert_eq!(h.forward(), None);
        assert_eq!(h.back().as_deref(), Some("https://b.test"));
    }

    #[test]
    fn history_is_bounded_and_keeps_its_cursor_valid() {
        let mut h = History::default();
        for i in 0..70 {
            h.push(format!("https://{i}.test"));
        }
        assert_eq!(h.stack.len(), 64);
        assert_eq!(h.stack.first().map(String::as_str), Some("https://6.test"));
        assert_eq!(h.back().as_deref(), Some("https://68.test"));
    }

    #[test]
    fn saved_bookmarks_round_trip_and_skip_bad_or_duplicate_lines() {
        let parsed = parse_bookmarks(
            "https://example.com\nnot a URL\nhttps://example.com\nhttp://local.test/a\nhttps://bad.test/\tpath\n",
        );
        assert_eq!(
            parsed,
            [
                String::from("https://example.com"),
                String::from("http://local.test/a")
            ]
        );
        assert_eq!(parse_bookmarks(&serialize_bookmarks(&parsed)), parsed);
    }

    #[test]
    fn saved_bookmarks_are_bounded() {
        let input: String = (0..MAX_BOOKMARKS + 10)
            .map(|i| format!("https://{i}.test\n"))
            .collect();
        assert_eq!(parse_bookmarks(&input).len(), MAX_BOOKMARKS);
    }

    #[test]
    fn compact_link_labels_respect_unicode_boundaries_and_length() {
        assert_eq!(compact_link_label("é界abcdef", 5), "é界ab…");
        assert_eq!(compact_link_label("é界", 5), "é界");
        assert_eq!(compact_link_label("long", 0), "…");
    }
}
