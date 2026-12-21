//! Timeline window + source filter + ranking. Port of
//! FeedRanker.java: mikroblog preferred over news, followed tags
//! prioritized over merely popular topics, everything inside the
//! chosen 1/2/6/12/24 h window.

use crate::model::{Category, FeedItem};
use crate::source::MAX_ITEMS;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceFilter {
    All,
    Mikroblog,
    News,
    Reddit,
    Custom,
    Saved,
}

impl SourceFilter {
    pub fn name(self) -> &'static str {
        match self {
            SourceFilter::All => "ALL",
            SourceFilter::Mikroblog => "MIKROBLOG",
            SourceFilter::News => "NEWS",
            SourceFilter::Reddit => "REDDIT",
            SourceFilter::Custom => "CUSTOM",
            SourceFilter::Saved => "SAVED",
        }
    }
    pub fn from_name(name: &str) -> SourceFilter {
        match name {
            "MIKROBLOG" => SourceFilter::Mikroblog,
            "NEWS" => SourceFilter::News,
            "REDDIT" => SourceFilter::Reddit,
            "CUSTOM" => SourceFilter::Custom,
            "SAVED" => SourceFilter::Saved,
            _ => SourceFilter::All,
        }
    }
    pub const ALL_FILTERS: [SourceFilter; 6] = [
        SourceFilter::All,
        SourceFilter::Mikroblog,
        SourceFilter::News,
        SourceFilter::Reddit,
        SourceFilter::Custom,
        SourceFilter::Saved,
    ];
    pub fn label(self) -> &'static str {
        match self {
            SourceFilter::All => "All",
            SourceFilter::Mikroblog => "Mikroblog",
            SourceFilter::News => "News",
            SourceFilter::Reddit => "Reddit",
            SourceFilter::Custom => "Custom",
            SourceFilter::Saved => "Saved",
        }
    }
}

pub const WINDOW_HOURS: [i32; 5] = [1, 2, 6, 12, 24];
pub const DEFAULT_WINDOW_HOURS: i32 = 6;

#[derive(Clone, Debug)]
pub struct Options {
    pub window_hours: i32,
    pub filter: SourceFilter,
    pub followed_tags: HashSet<String>,
    pub mute_words: Vec<String>,
    pub muted_sources: HashSet<String>,
    pub read_keys: HashSet<String>,
    pub saved_keys: HashSet<String>,
    pub w_mikroblog: f64,
    pub w_news: f64,
    pub w_reddit: f64,
    pub w_custom: f64,
    pub now_millis: i64,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            window_hours: DEFAULT_WINDOW_HOURS,
            filter: SourceFilter::All,
            followed_tags: HashSet::new(),
            mute_words: Vec::new(),
            muted_sources: HashSet::new(),
            read_keys: HashSet::new(),
            saved_keys: HashSet::new(),
            w_mikroblog: 1.35,
            w_news: 1.0,
            w_reddit: 1.05,
            w_custom: 1.0,
            now_millis: 0,
        }
    }
}

pub fn in_window(item: &FeedItem, window_hours: i32, now: i64) -> bool {
    if item.published_millis <= 0 {
        return false;
    }
    let age = now - item.published_millis;
    // Small future tolerance for clock skew / feed rounding.
    age >= -15 * 60_000 && age <= window_hours as i64 * 3_600_000
}

pub fn matches_filter(item: &FeedItem, o: &Options) -> bool {
    match o.filter {
        SourceFilter::Mikroblog => item.category == Category::Mikroblog,
        SourceFilter::News => item.category == Category::News,
        SourceFilter::Reddit => item.category == Category::Reddit,
        SourceFilter::Custom => item.category == Category::Custom,
        SourceFilter::Saved => o.saved_keys.contains(&item.key()),
        SourceFilter::All => true,
    }
}

pub fn score(item: &FeedItem, o: &Options) -> f64 {
    let window_ms = (o.window_hours.max(1) as f64) * 3_600_000.0;
    let age = (o.now_millis - item.published_millis).max(0) as f64;
    let recency = (1.0 - age / window_ms).max(0.0);
    let mut s = 0.25 + 0.75 * recency * recency;
    s *= match item.category {
        Category::Mikroblog => o.w_mikroblog,
        Category::News => o.w_news,
        Category::Reddit => o.w_reddit,
        Category::Custom => o.w_custom,
    };
    // Followed tags beat popular-but-unfollowed topics.
    let followed = item
        .tags
        .iter()
        .filter(|t| o.followed_tags.contains(&t.to_lowercase()))
        .count();
    if followed > 0 {
        s *= 1.6 + 0.25 * (followed.min(4) - 1) as f64;
    }
    // Source label "#tag" also counts (RSS tag sources).
    let src = item.source.to_lowercase();
    if o.followed_tags
        .iter()
        .any(|tag| src.contains(&format!("#{tag}")))
    {
        s *= 1.6;
    }
    if item.score > 0 {
        s *= 1.0 + ((1.0 + item.score as f64).log10() * 0.18).min(0.6);
    }
    if o.saved_keys.contains(&item.key()) {
        s *= 1.4;
    }
    if o.read_keys.contains(&item.key()) {
        s *= 0.55;
    }
    s
}

fn muted(item: &FeedItem, o: &Options) -> bool {
    if o.muted_sources.contains(&item.source.to_lowercase()) {
        return true;
    }
    if o.mute_words.is_empty() {
        return false;
    }
    let hay = format!("{} {} {}", item.title, item.summary, item.source).to_lowercase();
    o.mute_words.iter().any(|w| {
        let needle = w.trim().to_lowercase();
        !needle.is_empty() && hay.contains(&needle)
    })
}

/// Filter + rank. Saved view ignores the time window.
pub fn rank(items: &[FeedItem], o: &Options) -> Vec<FeedItem> {
    let mut out: Vec<FeedItem> = items
        .iter()
        .filter(|item| {
            matches_filter(item, o)
                && !muted(item, o)
                && (o.filter == SourceFilter::Saved
                    || in_window(item, o.window_hours, o.now_millis))
        })
        .cloned()
        .collect();
    out.sort_by(|a, b| {
        let (sa, sb) = (score(a, o), score(b, o));
        if (sa - sb).abs() > 1e-9 {
            return sb.partial_cmp(&sa).unwrap_or(std::cmp::Ordering::Equal);
        }
        b.published_millis
            .cmp(&a.published_millis)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });
    out.truncate(MAX_ITEMS);
    out
}
