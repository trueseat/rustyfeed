//! User settings + local read/saved state. Port of
//! FeedSettings.java, including the exact SharedPreferences file
//! and key names: the Java bridge dumps `feed_settings` /
//! `feed_state` into the line format below and applies the same
//! format back, so an in-place update from the Java 0.2.x build
//! keeps every setting, the Wykop credentials, and read/saved
//! state.
//!
//! Dump format, one entry per line:
//! `file \t key \t type \t value` with type b/i/s/set; values are
//! backslash-escaped (\\, \t, \n); set members join with \x1f.

use crate::ranker::{Options as RankOptions, SourceFilter, DEFAULT_WINDOW_HOURS};
use crate::source::{parse_list, parse_urls, FeedSource};
use std::collections::HashSet;

pub const DEFAULT_SUBREDDITS: &str = "android, polska";
pub const DEFAULT_INTERVAL_MINUTES: i32 = 30;
pub const INTERVAL_CHOICES: [i32; 6] = [0, 15, 30, 60, 180, 360];

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub reddit_enabled: bool,
    pub subreddits_raw: String,
    pub wykop_enabled: bool,
    pub wykop_tags_raw: String,
    pub interval_minutes: i32,
    /// User's own Wykop developer-panel app credentials.
    pub wykop_app_key: String,
    pub wykop_app_secret: String,
    pub generic_urls_raw: String,
    pub mute_words_raw: String,
    pub images_enabled: bool,
    pub window_hours: i32,
    pub source_filter: SourceFilter,
    /// 0 low, 1 normal, 2 high per category.
    pub weight_mikroblog: i32,
    pub weight_news: i32,
    pub weight_reddit: i32,
    pub weight_custom: i32,
    pub onboarded: bool,
    /// Last overlay bind outcome, written by the Java overlay
    /// service into feed_state (logging-free diagnostic shown in
    /// Settings; e.g. "ok: bound by dev.rustyhome"). Read from
    /// the dump but deliberately not serialized back in to_dump:
    /// Java owns this key, and a stale engine snapshot must not
    /// overwrite a newer bind result.
    pub overlay_bind_status: String,
    pub read_keys: HashSet<String>,
    pub saved_keys: HashSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            reddit_enabled: true,
            subreddits_raw: DEFAULT_SUBREDDITS.into(),
            wykop_enabled: true,
            wykop_tags_raw: String::new(),
            interval_minutes: DEFAULT_INTERVAL_MINUTES,
            wykop_app_key: String::new(),
            wykop_app_secret: String::new(),
            generic_urls_raw: String::new(),
            mute_words_raw: String::new(),
            images_enabled: false,
            window_hours: DEFAULT_WINDOW_HOURS,
            source_filter: SourceFilter::All,
            weight_mikroblog: 2,
            weight_news: 1,
            weight_reddit: 1,
            weight_custom: 1,
            onboarded: false,
            overlay_bind_status: String::new(),
            read_keys: HashSet::new(),
            saved_keys: HashSet::new(),
        }
    }
}

impl Settings {
    pub fn subreddits(&self) -> Vec<String> {
        parse_list(&self.subreddits_raw, true)
    }
    pub fn wykop_tags(&self) -> Vec<String> {
        parse_list(&self.wykop_tags_raw, false)
    }
    pub fn generic_urls(&self) -> Vec<String> {
        parse_urls(&self.generic_urls_raw)
    }
    pub fn wykop_api_configured(&self) -> bool {
        !self.wykop_app_key.trim().is_empty() && !self.wykop_app_secret.trim().is_empty()
    }
    pub fn sources(&self) -> Vec<FeedSource> {
        FeedSource::build(
            self.reddit_enabled,
            &self.subreddits(),
            self.wykop_enabled,
            &self.wykop_tags(),
            self.wykop_api_configured(),
            &self.generic_urls(),
        )
    }
    pub fn has_any_source(&self) -> bool {
        !self.sources().is_empty()
    }
    pub fn ttl_millis(&self) -> i64 {
        if self.interval_minutes <= 0 {
            0
        } else {
            self.interval_minutes as i64 * 60_000
        }
    }

    pub fn ranker_options(&self, now_millis: i64) -> RankOptions {
        fn weight(level: i32, base: f64) -> f64 {
            if level <= 0 {
                base * 0.6
            } else if level >= 2 {
                base * 1.35
            } else {
                base
            }
        }
        let mut mute_words = parse_list(&self.mute_words_raw.replace(',', " "), false);
        // parse_list drops multi-word mutes; also keep raw lines.
        for line in self.mute_words_raw.split([',', '\n']) {
            let w = line.trim().to_lowercase();
            if !w.is_empty() && !mute_words.contains(&w) {
                mute_words.push(w);
            }
        }
        RankOptions {
            window_hours: self.window_hours,
            filter: self.source_filter,
            followed_tags: self.wykop_tags().into_iter().collect(),
            mute_words,
            muted_sources: HashSet::new(),
            read_keys: self.read_keys.clone(),
            saved_keys: self.saved_keys.clone(),
            w_mikroblog: weight(self.weight_mikroblog, 1.35),
            w_news: weight(self.weight_news, 1.0),
            w_reddit: weight(self.weight_reddit, 1.05),
            w_custom: weight(self.weight_custom, 1.0),
            now_millis,
        }
    }

    pub fn mark_read(&mut self, key: &str) {
        self.read_keys.insert(key.to_string());
        if self.read_keys.len() > 500 {
            // HashSet has no order; the Java build trimmed the
            // oldest ~100. Dropping arbitrary keys only loses the
            // read dimming for them, never user data.
            let excess = self.read_keys.len() - 400;
            let drop: Vec<String> = self.read_keys.iter().take(excess).cloned().collect();
            for k in drop {
                self.read_keys.remove(&k);
            }
        }
    }

    /// Returns true if now saved.
    pub fn toggle_saved(&mut self, key: &str) -> bool {
        if self.saved_keys.remove(key) {
            false
        } else {
            self.saved_keys.insert(key.to_string());
            true
        }
    }

    /// Parse the bridge dump (see module docs).
    pub fn from_dump(dump: &str) -> Settings {
        let mut s = Settings::default();
        for line in dump.lines() {
            let mut parts = line.splitn(4, '\t');
            let (Some(file), Some(key), Some(ty), Some(raw)) =
                (parts.next(), parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let value = unescape(raw);
            match (file, key) {
                ("feed_settings", "reddit_enabled") => s.reddit_enabled = value == "true",
                ("feed_settings", "subreddits") => s.subreddits_raw = value,
                ("feed_settings", "wykop_enabled") => s.wykop_enabled = value == "true",
                ("feed_settings", "wykop_tags") => s.wykop_tags_raw = value,
                ("feed_settings", "refresh_interval_minutes") => {
                    s.interval_minutes = value.parse().unwrap_or(DEFAULT_INTERVAL_MINUTES)
                }
                ("feed_settings", "wykop_app_key") => s.wykop_app_key = value,
                ("feed_settings", "wykop_app_secret") => s.wykop_app_secret = value,
                ("feed_settings", "generic_urls") => s.generic_urls_raw = value,
                ("feed_settings", "mute_words") => s.mute_words_raw = value,
                ("feed_settings", "images_enabled") => s.images_enabled = value == "true",
                ("feed_settings", "window_hours") => {
                    s.window_hours = value.parse().unwrap_or(DEFAULT_WINDOW_HOURS)
                }
                ("feed_settings", "source_filter") => {
                    s.source_filter = SourceFilter::from_name(&value)
                }
                ("feed_settings", "w_mikroblog") => s.weight_mikroblog = value.parse().unwrap_or(2),
                ("feed_settings", "w_news") => s.weight_news = value.parse().unwrap_or(1),
                ("feed_settings", "w_reddit") => s.weight_reddit = value.parse().unwrap_or(1),
                ("feed_settings", "w_custom") => s.weight_custom = value.parse().unwrap_or(1),
                ("feed_settings", "onboarded") => s.onboarded = value == "true",
                ("feed_state", "overlay_bind_status") => {
                    s.overlay_bind_status = value;
                }
                ("feed_state", "read") if ty == "set" => {
                    s.read_keys = split_set(&value);
                }
                ("feed_state", "saved") if ty == "set" => {
                    s.saved_keys = split_set(&value);
                }
                _ => {}
            }
        }
        s
    }

    /// Serialize to the bridge dump format.
    pub fn to_dump(&self) -> String {
        let mut out = String::new();
        let mut push = |file: &str, key: &str, ty: &str, value: &str| {
            out.push_str(file);
            out.push('\t');
            out.push_str(key);
            out.push('\t');
            out.push_str(ty);
            out.push('\t');
            out.push_str(&escape(value));
            out.push('\n');
        };
        let b = |v: bool| if v { "true" } else { "false" };
        push(
            "feed_settings",
            "reddit_enabled",
            "b",
            b(self.reddit_enabled),
        );
        push("feed_settings", "subreddits", "s", &self.subreddits_raw);
        push("feed_settings", "wykop_enabled", "b", b(self.wykop_enabled));
        push("feed_settings", "wykop_tags", "s", &self.wykop_tags_raw);
        push(
            "feed_settings",
            "refresh_interval_minutes",
            "i",
            &self.interval_minutes.to_string(),
        );
        push("feed_settings", "wykop_app_key", "s", &self.wykop_app_key);
        push(
            "feed_settings",
            "wykop_app_secret",
            "s",
            &self.wykop_app_secret,
        );
        push("feed_settings", "generic_urls", "s", &self.generic_urls_raw);
        push("feed_settings", "mute_words", "s", &self.mute_words_raw);
        push(
            "feed_settings",
            "images_enabled",
            "b",
            b(self.images_enabled),
        );
        push(
            "feed_settings",
            "window_hours",
            "i",
            &self.window_hours.to_string(),
        );
        push(
            "feed_settings",
            "source_filter",
            "s",
            self.source_filter.name(),
        );
        push(
            "feed_settings",
            "w_mikroblog",
            "i",
            &self.weight_mikroblog.to_string(),
        );
        push(
            "feed_settings",
            "w_news",
            "i",
            &self.weight_news.to_string(),
        );
        push(
            "feed_settings",
            "w_reddit",
            "i",
            &self.weight_reddit.to_string(),
        );
        push(
            "feed_settings",
            "w_custom",
            "i",
            &self.weight_custom.to_string(),
        );
        push("feed_settings", "onboarded", "b", b(self.onboarded));
        push("feed_state", "read", "set", &join_set(&self.read_keys));
        push("feed_state", "saved", "set", &join_set(&self.saved_keys));
        out
    }
}

fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn join_set(set: &HashSet<String>) -> String {
    let mut items: Vec<&String> = set.iter().collect();
    items.sort();
    items
        .iter()
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

fn split_set(value: &str) -> HashSet<String> {
    if value.is_empty() {
        return HashSet::new();
    }
    value.split('\u{1f}').map(|s| s.to_string()).collect()
}
