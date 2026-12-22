//! Feed engine: sequential fetch + on-disk cache. Port of
//! FeedEngine.java + FeedFetcher.java, including cache file
//! names/format (`feed-cache/<sha256(url)[..24]>.xml|.meta`), so
//! the offline cache survives the in-place update from 0.2.x.
//! HTTP itself goes through the Java bridge (HttpURLConnection:
//! system TLS, no bundled TLS stack); everything else — TTL,
//! rate floor, conditional GET handling, parsing, merging — is
//! Rust.

use rustyfeed_core::model::Category;
use rustyfeed_core::parser;
use rustyfeed_core::settings::Settings;
use rustyfeed_core::source::{merge, FeedSource, Kind};
use rustyfeed_core::wykop;
use rustyfeed_core::FeedItem;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const USER_AGENT: &str = "rustyhome-feed/0.5.1 (Android companion; public RSS reader)";
pub const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct HttpResponse {
    pub code: i32,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub content_type: Option<String>,
    pub cache_control: Option<String>,
    pub retry_after: Option<String>,
    /// Final URL after redirects (manual redirect handling in
    /// the Java bridge; empty when unknown).
    pub final_url: String,
    pub body: Vec<u8>,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        match name.to_lowercase().as_str() {
            "etag" => self.etag.as_deref(),
            "last-modified" => self.last_modified.as_deref(),
            "content-type" => self.content_type.as_deref(),
            "cache-control" => self.cache_control.as_deref(),
            "retry-after" => self.retry_after.as_deref(),
            _ => None,
        }
    }
}

/// Synchronous HTTP, implemented by the Java bridge on Android.
pub trait HttpClient: Send + Sync {
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: Option<&[u8]>,
    ) -> Result<HttpResponse, String>;
}

#[derive(Clone, Debug, Default)]
pub struct FeedResult {
    pub items: Vec<FeedItem>,
    pub errors: Vec<String>,
    pub any_from_cache: bool,
    pub any_stale: bool,
    pub no_sources: bool,
    pub last_fetched_at_millis: i64,
    /// Extension-endpoint status lines (§24): stale/expired/
    /// error states and gate counts, shown in the panel status.
    pub endpoint_status: Vec<String>,
}

struct SourceResult {
    items: Vec<FeedItem>,
    error: Option<String>,
    from_cache: bool,
    stale: bool,
    fetched_at_millis: i64,
    did_network: bool,
}

struct CacheEntry {
    body: Option<Vec<u8>>,
    fetched_at: i64,
    last_attempt: i64,
    etag: Option<String>,
    last_modified: Option<String>,
}

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

struct State {
    settings: Settings,
    result: Option<FeedResult>,
    refreshing: bool,
    /// Bumped on every result/refreshing change; UI polls this.
    version: u64,
    pending_force: Option<bool>,
    worker_running: bool,
    wykop_token: String,
    wykop_creds: (String, String),
}

pub struct Engine {
    cache_dir: PathBuf,
    http: Arc<dyn HttpClient>,
    local_offset_minutes: i32,
    state: Mutex<State>,
    /// Called (from worker thread) after settings change in Rust
    /// so the bridge can persist them; set by the shell.
    pub on_settings_changed: Mutex<Option<Box<dyn Fn(&Settings) + Send + Sync>>>,
}

impl Engine {
    pub fn new(
        files_dir: PathBuf,
        http: Arc<dyn HttpClient>,
        local_offset_minutes: i32,
        settings: Settings,
    ) -> Arc<Engine> {
        Arc::new(Engine {
            cache_dir: files_dir.join("feed-cache"),
            http,
            local_offset_minutes,
            state: Mutex::new(State {
                settings,
                result: None,
                refreshing: false,
                version: 0,
                pending_force: None,
                worker_running: false,
                wykop_token: String::new(),
                wykop_creds: (String::new(), String::new()),
            }),
            on_settings_changed: Mutex::new(None),
        })
    }

    pub fn settings(&self) -> Settings {
        self.state.lock().unwrap().settings.clone()
    }

    pub fn update_settings(&self, settings: Settings, persist: bool) {
        {
            let mut st = self.state.lock().unwrap();
            st.settings = settings;
            st.version += 1;
        }
        if persist {
            if let Some(cb) = self.on_settings_changed.lock().unwrap().as_ref() {
                cb(&self.settings());
            }
        }
    }

    pub fn snapshot(&self) -> (u64, Option<FeedResult>, bool) {
        let st = self.state.lock().unwrap();
        (st.version, st.result.clone(), st.refreshing)
    }

    /// Show cached immediately, then fetch honoring TTL (or
    /// forced). Safe on every panel open; repeated calls coalesce
    /// into at most one extra pass (the Java build queued each).
    pub fn refresh(self: &Arc<Self>, force: bool) {
        let spawn = {
            let mut st = self.state.lock().unwrap();
            if st.worker_running {
                st.pending_force = Some(st.pending_force.unwrap_or(false) || force);
                false
            } else {
                st.worker_running = true;
                st.pending_force = Some(force);
                true
            }
        };
        if spawn {
            let engine = Arc::clone(self);
            std::thread::Builder::new()
                .name("rustyfeed-fetch".into())
                .spawn(move || engine.worker())
                .ok();
        }
    }

    fn worker(self: Arc<Self>) {
        loop {
            let force = {
                let mut st = self.state.lock().unwrap();
                match st.pending_force.take() {
                    Some(f) => f,
                    None => {
                        st.worker_running = false;
                        return;
                    }
                }
            };
            self.refresh_once(force);
        }
    }

    fn deliver(&self, result: FeedResult) {
        let mut st = self.state.lock().unwrap();
        st.result = Some(result);
        st.version += 1;
    }

    fn set_refreshing(&self, value: bool) {
        let mut st = self.state.lock().unwrap();
        st.refreshing = value;
        st.version += 1;
    }

    fn refresh_once(&self, force: bool) {
        let settings = self.settings();
        {
            let mut st = self.state.lock().unwrap();
            let creds = (
                settings.wykop_app_key.trim().to_string(),
                settings.wykop_app_secret.trim().to_string(),
            );
            if creds != st.wykop_creds {
                st.wykop_token.clear();
                st.wykop_creds = creds;
            }
        }
        let sources = settings.sources();
        let has_endpoints = crate::endpoint::has_subscriptions();
        if sources.is_empty() && !has_endpoints {
            self.deliver(FeedResult {
                no_sources: true,
                ..Default::default()
            });
            return;
        }
        // Instant cached snapshot first (offline-first UI).
        if !sources.is_empty() {
            if let Some(snapshot) = self.collect(&sources, true, &settings, false) {
                if !snapshot.items.is_empty() {
                    self.deliver(snapshot);
                }
            }
        }
        self.set_refreshing(true);
        let mut result = if sources.is_empty() {
            FeedResult::default()
        } else {
            self.collect(&sources, false, &settings, force)
                .unwrap_or_default()
        };
        self.deliver(result.clone());
        // Extension endpoints (§24 static profile): conditional
        // GET, gate import; status lines join the panel status.
        result.endpoint_status = crate::endpoint::refresh_all(
            self,
            &self.http,
            &settings,
            force,
            self.local_offset_minutes,
        );
        result.no_sources = sources.is_empty() && !has_endpoints;
        self.deliver(result);
        self.set_refreshing(false);
    }

    fn collect(
        &self,
        sources: &[FeedSource],
        cache_only: bool,
        settings: &Settings,
        force: bool,
    ) -> Option<FeedResult> {
        let mut all = Vec::new();
        let mut errors = Vec::new();
        let mut any_from_cache = false;
        let mut any_stale = false;
        let mut last_fetched = 0i64;
        let mut previous_did_network = false;
        for source in sources {
            let r = if cache_only {
                match self.cached_only(source) {
                    Some(r) => r,
                    None => continue,
                }
            } else {
                if previous_did_network {
                    std::thread::sleep(Duration::from_millis(1500));
                }
                let r = self.fetch(source, settings.ttl_millis(), force);
                previous_did_network = r.did_network;
                r
            };
            all.extend(r.items);
            if let Some(e) = r.error {
                errors.push(e);
            }
            any_from_cache |= r.from_cache;
            any_stale |= r.stale;
            last_fetched = last_fetched.max(r.fetched_at_millis);
        }
        if cache_only && all.is_empty() {
            return None;
        }
        Some(FeedResult {
            items: merge(all),
            errors,
            any_from_cache,
            any_stale,
            no_sources: false,
            last_fetched_at_millis: last_fetched,
            endpoint_status: Vec::new(),
        })
    }

    fn parse_source(&self, source: &FeedSource, body: &[u8]) -> Result<Vec<FeedItem>, String> {
        let raw = if source.is_wykop_api() {
            wykop::parse_entries(
                &String::from_utf8_lossy(body),
                &source.label,
                &source.tag,
                self.local_offset_minutes,
            )?
        } else {
            let label = if source.item_source_label.is_empty() {
                &source.label
            } else {
                &source.item_source_label
            };
            parser::parse(body, label, self.local_offset_minutes)?
        };
        Ok(raw
            .into_iter()
            .map(|item| {
                // Tag-stream news keeps NEWS; everything else
                // takes the source category.
                if source.kind == Kind::WykopTag && item.category == Category::News {
                    item
                } else {
                    item.with_category(source.category)
                }
            })
            .collect())
    }

    fn wykop_auth_token(&self) -> Result<String, String> {
        let (key, secret, token) = {
            let st = self.state.lock().unwrap();
            (
                st.wykop_creds.0.clone(),
                st.wykop_creds.1.clone(),
                st.wykop_token.clone(),
            )
        };
        if !token.is_empty() {
            return Ok(token);
        }
        let body = wykop::auth_body(&key, &secret);
        let resp = self.http.request(
            "POST",
            "https://wykop.pl/api/v3/auth",
            &[
                ("User-Agent".into(), USER_AGENT.into()),
                ("Content-Type".into(), "application/json".into()),
            ],
            Some(body.as_bytes()),
        )?;
        let text = String::from_utf8_lossy(&resp.body).into_owned();
        if !(200..300).contains(&resp.code) {
            let msg = wykop::error_message(&text);
            return Err(format!(
                "Wykop API auth HTTP {}{} — check app key/secret in Settings",
                resp.code,
                if msg.is_empty() {
                    String::new()
                } else {
                    format!(" ({msg})")
                }
            ));
        }
        let token = wykop::token_from_auth(&text);
        if token.is_empty() {
            return Err("Wykop API auth: no token".into());
        }
        self.state.lock().unwrap().wykop_token = token.clone();
        Ok(token)
    }

    fn cached_only(&self, source: &FeedSource) -> Option<SourceResult> {
        let entry = self.read_cache(source)?;
        let body = entry.body.as_ref()?;
        let items = self.parse_source(source, body).ok()?;
        Some(SourceResult {
            items,
            error: None,
            from_cache: true,
            stale: true,
            fetched_at_millis: entry.fetched_at,
            did_network: false,
        })
    }

    fn fetch(&self, source: &FeedSource, ttl_millis: i64, force: bool) -> SourceResult {
        let now = now_millis();
        let entry = self.read_cache(source);
        if let Some(entry) = &entry {
            if entry.body.is_some() && !force {
                let fresh = ttl_millis <= 0 || now - entry.fetched_at < ttl_millis;
                if fresh {
                    if let Some(cached) = self.parse_cached(source, entry, None, false) {
                        return cached;
                    }
                }
            }
            let gap = min_network_gap_millis(source.kind);
            if now - entry.last_attempt < gap {
                let wait_sec = (gap - (now - entry.last_attempt) + 999) / 1000;
                let error = format!(
                    "{}: refresh rate-limited locally, try again in {wait_sec} s",
                    source.label
                );
                if let Some(cached) = self.parse_cached(source, entry, Some(error.clone()), true) {
                    return cached;
                }
                return SourceResult {
                    items: Vec::new(),
                    error: Some(error),
                    from_cache: false,
                    stale: true,
                    fetched_at_millis: 0,
                    did_network: false,
                };
            }
        }
        self.fetch_network(source, entry, now)
    }

    fn fetch_network(
        &self,
        source: &FeedSource,
        entry: Option<CacheEntry>,
        now: i64,
    ) -> SourceResult {
        match self.fetch_network_inner(source, &entry, now) {
            Ok(result) => result,
            Err(message) => {
                // Record the attempt so the rate floor covers failures.
                if let Some(entry) = &entry {
                    self.write_meta(
                        source,
                        entry.fetched_at,
                        now,
                        entry.etag.as_deref(),
                        entry.last_modified.as_deref(),
                    );
                    if let Some(cached) =
                        self.parse_cached(source, entry, Some(message.clone()), true)
                    {
                        return SourceResult {
                            did_network: true,
                            ..cached
                        };
                    }
                } else {
                    self.write_meta(source, 0, now, None, None);
                }
                SourceResult {
                    items: Vec::new(),
                    error: Some(message),
                    from_cache: false,
                    stale: true,
                    fetched_at_millis: 0,
                    did_network: true,
                }
            }
        }
    }

    fn fetch_network_inner(
        &self,
        source: &FeedSource,
        entry: &Option<CacheEntry>,
        now: i64,
    ) -> Result<SourceResult, String> {
        if !source.url.starts_with("https://") {
            return Err(format!("{}: refusing non-HTTPS feed URL", source.label));
        }
        let mut headers = vec![
            ("User-Agent".to_string(), USER_AGENT.to_string()),
            (
                "Accept".to_string(),
                "application/atom+xml, application/rss+xml, application/feed+json, application/json, application/xml;q=0.9, */*;q=0.5".to_string(),
            ),
        ];
        if source.is_wykop_api() {
            let token = self
                .wykop_auth_token()
                .map_err(|e| format!("{}: {e}", source.label))?;
            headers.push(("Authorization".into(), format!("Bearer {token}")));
        }
        if let Some(entry) = entry {
            if entry.body.is_some() {
                if let Some(etag) = &entry.etag {
                    headers.push(("If-None-Match".into(), etag.clone()));
                }
                if let Some(lm) = &entry.last_modified {
                    headers.push(("If-Modified-Since".into(), lm.clone()));
                }
            }
        }
        let resp = self
            .http
            .request("GET", &source.url, &headers, None)
            .map_err(|e| format!("{}: {e}", source.label))?;
        if resp.code == 304 {
            if let Some(entry) = entry {
                if entry.body.is_some() {
                    self.write_meta(
                        source,
                        now,
                        now,
                        entry.etag.as_deref(),
                        entry.last_modified.as_deref(),
                    );
                    let refreshed = CacheEntry {
                        body: entry.body.clone(),
                        fetched_at: now,
                        last_attempt: now,
                        etag: entry.etag.clone(),
                        last_modified: entry.last_modified.clone(),
                    };
                    if let Some(cached) = self.parse_cached(source, &refreshed, None, false) {
                        return Ok(SourceResult {
                            items: cached.items,
                            error: None,
                            from_cache: true,
                            stale: false,
                            fetched_at_millis: now,
                            did_network: true,
                        });
                    }
                }
            }
        }
        if resp.code == 401 && source.is_wykop_api() {
            self.state.lock().unwrap().wykop_token.clear();
        }
        if resp.code == 429 {
            return Err(format!(
                "{}: HTTP 429 (rate limited by {})",
                source.label, source.label
            ));
        }
        if !(200..300).contains(&resp.code) {
            // Wykop API error bodies carry a message worth showing.
            let detail = if source.is_wykop_api() {
                wykop::error_message(&String::from_utf8_lossy(&resp.body))
            } else {
                String::new()
            };
            return Err(format!(
                "{}: HTTP {} from {}{}",
                source.label,
                resp.code,
                source.label,
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(" ({detail})")
                }
            ));
        }
        if resp.body.len() > MAX_BODY_BYTES {
            return Err(format!("{}: feed larger than 2 MB, refusing", source.label));
        }
        let items = self
            .parse_source(source, &resp.body)
            .map_err(|e| format!("{}: unreadable feed ({e})", source.label))?;
        self.write_cache(
            source,
            &resp.body,
            now,
            resp.etag.as_deref(),
            resp.last_modified.as_deref(),
        );
        Ok(SourceResult {
            items,
            error: None,
            from_cache: false,
            stale: false,
            fetched_at_millis: now,
            did_network: true,
        })
    }

    fn parse_cached(
        &self,
        source: &FeedSource,
        entry: &CacheEntry,
        error: Option<String>,
        stale: bool,
    ) -> Option<SourceResult> {
        let body = entry.body.as_ref()?;
        let items = self.parse_source(source, body).ok()?;
        Some(SourceResult {
            items,
            error,
            from_cache: true,
            stale,
            fetched_at_millis: entry.fetched_at,
            did_network: false,
        })
    }

    // ---- cache files (same names/format as the Java build) ----

    fn cache_key(source: &FeedSource) -> String {
        let hash = Sha256::digest(source.url.as_bytes());
        hash[..12].iter().map(|b| format!("{b:02x}")).collect()
    }

    fn body_file(&self, source: &FeedSource) -> PathBuf {
        self.cache_dir
            .join(format!("{}.xml", Self::cache_key(source)))
    }
    fn meta_file(&self, source: &FeedSource) -> PathBuf {
        self.cache_dir
            .join(format!("{}.meta", Self::cache_key(source)))
    }

    fn read_cache(&self, source: &FeedSource) -> Option<CacheEntry> {
        let meta = read_properties(&self.meta_file(source));
        let fetched_at = meta
            .get("fetchedAt")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        let last_attempt = meta
            .get("lastAttemptAt")
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        let body_path = self.body_file(source);
        if !body_path.is_file() {
            if last_attempt <= 0 {
                return None;
            }
            return Some(CacheEntry {
                body: None,
                fetched_at,
                last_attempt,
                etag: meta.get("etag").cloned(),
                last_modified: meta.get("lastModified").cloned(),
            });
        }
        let bytes = std::fs::read(&body_path).ok()?;
        if bytes.len() > MAX_BODY_BYTES {
            return None;
        }
        Some(CacheEntry {
            body: Some(bytes),
            fetched_at,
            last_attempt,
            etag: meta.get("etag").cloned(),
            last_modified: meta.get("lastModified").cloned(),
        })
    }

    fn write_cache(
        &self,
        source: &FeedSource,
        body: &[u8],
        now: i64,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) {
        let _ = std::fs::create_dir_all(&self.cache_dir);
        let tmp = self
            .cache_dir
            .join(format!("{}.tmp", Self::cache_key(source)));
        if std::fs::write(&tmp, body).is_ok()
            && std::fs::rename(&tmp, self.body_file(source)).is_err()
        {
            let _ = std::fs::write(self.body_file(source), body);
            let _ = std::fs::remove_file(&tmp);
        }
        self.write_meta(source, now, now, etag, last_modified);
    }

    fn write_meta(
        &self,
        source: &FeedSource,
        fetched_at: i64,
        last_attempt: i64,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) {
        let _ = std::fs::create_dir_all(&self.cache_dir);
        let mut text = String::from("#rustyhome feed cache\n");
        text.push_str(&format!("url={}\n", escape_property(&source.url)));
        text.push_str(&format!("fetchedAt={fetched_at}\n"));
        text.push_str(&format!("lastAttemptAt={last_attempt}\n"));
        if let Some(etag) = etag {
            text.push_str(&format!("etag={}\n", escape_property(etag)));
        }
        if let Some(lm) = last_modified {
            text.push_str(&format!("lastModified={}\n", escape_property(lm)));
        }
        let _ = std::fs::write(self.meta_file(source), text);
    }
}

fn min_network_gap_millis(kind: Kind) -> i64 {
    // Reddit unauthenticated RSS: roughly one request/minute.
    if kind == Kind::Reddit {
        60_000
    } else {
        30_000
    }
}

/// Java `Properties` file subset: key=value lines, \-escapes.
fn read_properties(path: &PathBuf) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Ok(text) = std::fs::read_to_string(path) else {
        return out;
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }
        if let Some(eq) = find_unescaped(line, '=') {
            out.insert(
                unescape_property(line[..eq].trim()),
                unescape_property(line[eq + 1..].trim()),
            );
        }
    }
    out
}

fn find_unescaped(s: &str, target: char) -> Option<usize> {
    let mut escaped = false;
    for (i, c) in s.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == target {
            return Some(i);
        }
    }
    None
}

fn escape_property(value: &str) -> String {
    let mut out = String::new();
    for c in value.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ':' => out.push_str("\\:"),
            '=' => out.push_str("\\="),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

fn unescape_property(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('f') => out.push('\u{c}'),
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}
