//! Feed source definitions and the pure merge/dedupe logic.
//! Port of FeedSource.java; endpoints and rationale unchanged:
//! Reddit combined multireddit RSS (rate limits), Wykop news RSS,
//! Wykop mikroblog/tags via official API v3 with the user's own
//! credentials (no mikroblog RSS exists), generic https feeds.

use crate::model::{Category, FeedItem};
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Reddit,
    WykopNews,
    WykopMikroblog,
    WykopTag,
    Generic,
}

#[derive(Clone, Debug, PartialEq)]
pub struct FeedSource {
    pub kind: Kind,
    pub category: Category,
    /// Wykop tag for WykopTag sources, else empty.
    pub tag: String,
    pub label: String,
    pub url: String,
    pub item_source_label: String,
}

pub const MAX_SUBREDDITS: usize = 10;
pub const MAX_TAGS: usize = 5;
pub const MAX_ITEMS: usize = 150;
pub const MAX_GENERIC: usize = 20;

impl FeedSource {
    fn new(kind: Kind, label: String, url: String, item_source_label: String, tag: String) -> Self {
        let category = match kind {
            Kind::Reddit => Category::Reddit,
            Kind::WykopNews => Category::News,
            Kind::WykopMikroblog | Kind::WykopTag => Category::Mikroblog,
            Kind::Generic => Category::Custom,
        };
        FeedSource {
            kind,
            category,
            tag,
            label,
            url,
            item_source_label,
        }
    }

    pub fn is_wykop_api(&self) -> bool {
        matches!(self.kind, Kind::WykopMikroblog | Kind::WykopTag)
    }

    pub fn build(
        reddit_enabled: bool,
        subreddits: &[String],
        wykop_enabled: bool,
        wykop_tags: &[String],
        wykop_api_configured: bool,
        generic_urls: &[String],
    ) -> Vec<FeedSource> {
        let mut out = Vec::new();
        if reddit_enabled && !subreddits.is_empty() {
            let subs = &subreddits[..subreddits.len().min(MAX_SUBREDDITS)];
            let url = format!("https://www.reddit.com/r/{}/.rss", subs.join("+"));
            let item_label = if subs.len() == 1 {
                format!("r/{}", subs[0])
            } else {
                String::new()
            };
            out.push(FeedSource::new(
                Kind::Reddit,
                "Reddit".into(),
                url,
                item_label,
                String::new(),
            ));
        }
        if wykop_enabled {
            if wykop_api_configured {
                out.push(FeedSource::new(
                    Kind::WykopMikroblog,
                    "Wykop mikroblog".into(),
                    "https://wykop.pl/api/v3/entries?sort=hot&limit=50".into(),
                    "Wykop mikroblog".into(),
                    String::new(),
                ));
                for tag in wykop_tags.iter().take(MAX_TAGS) {
                    out.push(FeedSource::new(
                        Kind::WykopTag,
                        format!("Wykop #{tag}"),
                        format!(
                            "https://wykop.pl/api/v3/tags/{}/stream?type=entry&sort=all&limit=50",
                            encode_path_segment(tag)
                        ),
                        format!("Wykop #{tag}"),
                        tag.clone(),
                    ));
                }
            }
            out.push(FeedSource::new(
                Kind::WykopNews,
                "Wykop news".into(),
                "https://wykop.pl/rss/".into(),
                "Wykop news".into(),
                String::new(),
            ));
        }
        for url in generic_urls.iter().take(MAX_GENERIC) {
            let url = url.trim();
            if !url.starts_with("https://") {
                continue;
            }
            out.push(FeedSource::new(
                Kind::Generic,
                host_label(url),
                url.to_string(),
                host_label(url),
                String::new(),
            ));
        }
        out
    }
}

pub fn host_label(url: &str) -> String {
    let s = url.split("://").nth(1).unwrap_or(url);
    let host = s.split('/').next().unwrap_or("");
    if host.is_empty() {
        "Feed".into()
    } else {
        host.to_string()
    }
}

/// Parse user feed URLs (one per line / comma separated).
pub fn parse_urls(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split(|c: char| c == ',' || c == ';' || c.is_whitespace()) {
        let u = part.trim();
        if u.starts_with("https://") && u.len() > 10 && !out.iter().any(|x| x == u) {
            out.push(u.to_string());
        }
    }
    out
}

/// Parse a user-edited list (comma / whitespace / newline
/// separated). "r/" and "#" prefixes are stripped; invalid
/// entries are dropped here and reported by `invalid_entries`.
pub fn parse_list(raw: &str, subreddits: bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in tokens(raw) {
        if let Some(name) = normalize_name(&token, subreddits) {
            if !out.contains(&name) {
                out.push(name);
            }
        }
    }
    out
}

pub fn invalid_entries(raw: &str, subreddits: bool) -> Vec<String> {
    tokens(raw)
        .into_iter()
        .filter(|t| normalize_name(t, subreddits).is_none())
        .collect()
}

fn tokens(raw: &str) -> Vec<String> {
    raw.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect()
}

fn normalize_name(token: &str, subreddit: bool) -> Option<String> {
    let mut name = token.trim();
    if let Some(rest) = name.strip_prefix('#') {
        name = rest;
    }
    if name.len() > 2 && (name.starts_with("r/") || name.starts_with("R/")) {
        name = &name[2..];
    }
    if name.is_empty() || name.chars().count() > 30 {
        return None;
    }
    for c in name.chars() {
        let ok = c.is_ascii_alphanumeric()
            || c == '_'
            // Wykop tags use Polish diacritics; subreddit names do not.
            || (!subreddit && (c as u32) > 127 && c.is_alphabetic());
        if !ok {
            return None;
        }
    }
    Some(if subreddit {
        name.to_string()
    } else {
        name.to_lowercase()
    })
}

/// Percent-encode one URL path segment (UTF-8).
pub fn encode_path_segment(segment: &str) -> String {
    let mut out = String::new();
    for b in segment.bytes() {
        let unreserved = b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Merge per-source items: dedupe by normalized link (falling
/// back to id, then title+source), newest first, capped.
pub fn merge(items: Vec<FeedItem>) -> Vec<FeedItem> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut out: Vec<FeedItem> = Vec::new();
    for item in items {
        if item.title.is_empty() || item.link.is_empty() {
            continue;
        }
        let mut key = normalize_link(&item.link);
        if key.is_empty() {
            key = item.id.clone();
        }
        if key.is_empty() {
            key = format!("{}\n{}", item.source, item.title);
        }
        if seen.insert(key) {
            out.push(item);
        }
    }
    out.sort_by(|a, b| {
        b.published_millis
            .cmp(&a.published_millis)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    out.truncate(MAX_ITEMS);
    out
}

/// Link normalization for dedupe: drop tracking params/fragment.
pub fn normalize_link(link: &str) -> String {
    let mut s = link.trim().to_string();
    if let Some(hash) = s.find('#') {
        s.truncate(hash);
    }
    if let Some(q) = s.find('?') {
        let base = s[..q].to_string();
        let mut kept: Vec<&str> = Vec::new();
        for param in s[q + 1..].split('&') {
            let name = param.split('=').next().unwrap_or("");
            let lower = name.to_lowercase();
            if lower.starts_with("utm_") || lower == "fbclid" || lower == "gclid" {
                continue;
            }
            kept.push(param);
        }
        s = if kept.is_empty() {
            base
        } else {
            format!("{base}?{}", kept.join("&"))
        };
    }
    if s.ends_with('/') && s.len() > 1 {
        s.pop();
    }
    s.to_lowercase()
}
