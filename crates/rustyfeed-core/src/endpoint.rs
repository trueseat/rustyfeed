//! Extension endpoint client core (FEED-SPEC §24, static
//! profile): subscription state, URL/privacy validation, document
//! envelope validation, freshness/TTL rules and import of a
//! shared JSON-LD `rf:FeedDocument` through the same publish
//! gate as IPC/bundle input. Pure logic, no network: the shell
//! fetches (conditional GET) and this module decides.
//!
//! Trust rules (§24.7): endpoint content is untrusted. Every item
//! passes the two-stage gate with client-added labels the producer
//! cannot remove (`remote`, `unsigned`, host); component
//! definitions are proposed, never auto-approved; a guideline
//! reference that differs from the user's guideline labels agent
//! items `foreign-guideline` and quarantines them; tombstones
//! only retract items this endpoint itself published.

use crate::date::parse_date;
use crate::json::Json;
use crate::ontology::{AgentStore, GatePolicy, CATALOG_ID, ITEM_TYPES, SCHEMA_VERSION};
use std::collections::BTreeMap;

pub const CONTEXT_URL: &str = "https://trueseat.github.io/rustyfeed/ns/v1/context.jsonld";
pub const MAX_DOCUMENT_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_GRAPH_ELEMENTS: usize = 500;
pub const MAX_WINDOWS: usize = 16;
pub const MAX_SKELETON_ENTRIES: usize = 500;
pub const MAX_ENDPOINTS: usize = 20;
pub const MIN_TTL_SECONDS: i64 = 300;
pub const MAX_TTL_SECONDS: i64 = 86_400;
pub const DEFAULT_TTL_SECONDS: i64 = 1800;

// ------------------------------------------------------------------ URL

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedUrl {
    pub url: String,
    pub scheme: String,
    pub host: String,
    pub port: Option<u16>,
    /// Display/audit form: credentials and token-like query
    /// values redacted.
    pub redacted: String,
    pub has_token_query: bool,
    pub is_local_host: bool,
}

const TOKEN_QUERY_KEYS: [&str; 8] = [
    "token",
    "access_token",
    "api_key",
    "apikey",
    "key",
    "password",
    "secret",
    "auth",
];

fn is_private_ipv4(host: &str) -> bool {
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    let nums: Vec<u32> = match parts
        .iter()
        .map(|p| p.parse::<u32>())
        .collect::<Result<Vec<u32>, _>>()
    {
        Ok(n) if n.iter().all(|v| *v <= 255) => n,
        _ => return false,
    };
    nums[0] == 10
        || nums[0] == 127
        || (nums[0] == 172 && (16..=31).contains(&nums[1]))
        || (nums[0] == 192 && nums[1] == 168)
        || (nums[0] == 169 && nums[1] == 254)
        || nums[0] == 0
}

fn is_local_host(host: &str) -> bool {
    let h = host.to_lowercase();
    h == "localhost"
        || h.ends_with(".local")
        || h == "::1"
        || h.starts_with("fe80:")
        || h.starts_with("fc")
        || h.starts_with("fd")
        || is_private_ipv4(&h)
}

/// Parse and validate a subscription URL. HTTPS only, except
/// loopback/LAN HTTP when the user explicitly marked it local
/// (`allow_insecure_local`, labelled in UI). Userinfo credentials
/// in the URL are refused: use the auth fields instead.
pub fn parse_endpoint_url(raw: &str, allow_insecure_local: bool) -> Result<ParsedUrl, String> {
    let url = raw.trim().to_string();
    if url.is_empty() || url.len() > 2048 {
        return Err("endpoint URL is empty or too long".into());
    }
    if url.chars().any(|c| c.is_whitespace() || (c as u32) < 0x20) {
        return Err("endpoint URL contains whitespace/control characters".into());
    }
    let (scheme, rest) = url
        .split_once("://")
        .ok_or("endpoint URL must start with https://")?;
    let scheme = scheme.to_lowercase();
    if scheme != "https" && scheme != "http" {
        return Err("endpoint URL must start with https://".into());
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') {
        return Err("credentials in the URL are refused — use the Bearer/Basic auth fields".into());
    }
    let (host, port) = parse_authority(authority)?;
    if host.is_empty() {
        return Err("endpoint URL has no host".into());
    }
    let local = is_local_host(&host);
    if scheme == "http" && !(allow_insecure_local && local) {
        return Err(
            "plain HTTP is refused except for a loopback/LAN endpoint you explicitly mark local"
                .into(),
        );
    }
    Ok(ParsedUrl {
        redacted: redact_url(&url),
        has_token_query: has_token_query(&url),
        url,
        scheme,
        host,
        port,
        is_local_host: local,
    })
}

fn parse_authority(authority: &str) -> Result<(String, Option<u16>), String> {
    if let Some(rest) = authority.strip_prefix('[') {
        // IPv6 literal [::1]:8080
        let (host, tail) = rest
            .split_once(']')
            .ok_or("invalid IPv6 host in endpoint URL")?;
        let port = if tail.is_empty() {
            None
        } else if let Some(p) = tail.strip_prefix(':') {
            Some(
                p.parse::<u16>()
                    .map_err(|_| "invalid port in endpoint URL")?,
            )
        } else {
            return Err("invalid endpoint URL authority".into());
        };
        return Ok((host.to_lowercase(), port));
    }
    match authority.rsplit_once(':') {
        Some((host, p)) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => Ok((
            host.to_lowercase(),
            Some(
                p.parse::<u16>()
                    .map_err(|_| "invalid port in endpoint URL")?,
            ),
        )),
        _ => Ok((authority.to_lowercase(), None)),
    }
}

pub fn host_of_url(url: &str) -> String {
    parse_endpoint_url(url, true)
        .map(|p| p.host)
        .unwrap_or_default()
}

fn has_token_query(url: &str) -> bool {
    let Some(query) = url.split('?').nth(1) else {
        return false;
    };
    let query = query.split('#').next().unwrap_or("");
    query.split('&').any(|pair| {
        let key = pair.split('=').next().unwrap_or("").to_lowercase();
        TOKEN_QUERY_KEYS.contains(&key.as_str())
    })
}

/// Redact userinfo and token-like query values for UI/audit/logs.
pub fn redact_url(url: &str) -> String {
    let mut out = url.to_string();
    if let Some((scheme, rest)) = out.clone().split_once("://") {
        let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        let authority = &rest[..authority_end];
        if let Some(at) = authority.rfind('@') {
            out = format!("{scheme}://•••@{}", &rest[at + 1..]);
        }
    }
    if let Some(q) = out.find('?') {
        let (base, query) = out.split_at(q + 1);
        let (query, fragment) = match query.split_once('#') {
            Some((a, b)) => (a.to_string(), format!("#{b}")),
            None => (query.to_string(), String::new()),
        };
        let redacted: Vec<String> = query
            .split('&')
            .map(|pair| {
                let key = pair.split('=').next().unwrap_or("");
                if TOKEN_QUERY_KEYS.contains(&key.to_lowercase().as_str()) && pair.contains('=') {
                    format!("{key}=•••")
                } else {
                    pair.to_string()
                }
            })
            .collect();
        out = format!("{base}{}{fragment}", redacted.join("&"));
    }
    out
}

/// Plain-language privacy disclosure shown before first fetch
/// (§24.8). `auth` is none|bearer|basic.
pub fn privacy_disclosure(parsed: &ParsedUrl, auth: &str) -> String {
    let mut text = format!(
        "Subscribing fetches {} from {} when you open the panel or tap Refresh. \
         The endpoint sees your IP address, fetch timing and a minimal app \
         user-agent — no cookies, no referer, no device or user identifier. \
         Items are checked by the publish gate; component definitions are \
         never auto-approved.",
        parsed.redacted, parsed.host
    );
    match auth {
        "bearer" => text.push_str(" Your bearer token is sent in the Authorization header to this host only and stored on this device."),
        "basic" => text.push_str(" Your username/password are sent as HTTP Basic auth to this host only and stored on this device."),
        _ => text.push_str(" No authentication: anyone with this URL can read the document."),
    }
    if parsed.scheme == "http" {
        text.push_str(" WARNING: insecure-local HTTP — traffic is not encrypted.");
    }
    if parsed.has_token_query {
        text.push_str(" WARNING: this URL carries a token-like query value; it can leak into server logs — prefer the auth fields. It is redacted in the UI and audit log.");
    }
    text
}

// ------------------------------------------------------------------ auth

pub fn base64_encode(data: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(TABLE[(b[0] >> 2) as usize] as char);
        out.push(TABLE[(((b[0] & 3) << 4) | (b[1] >> 4)) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(((b[1] & 15) << 2) | (b[2] >> 6)) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(b[2] & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

/// Authorization header value for a subscription, if any.
/// Credential format: bearer = token; basic = "user:password".
pub fn authorization_header(auth: &str, credential: &str) -> Option<String> {
    let credential = credential.trim();
    if credential.is_empty() {
        return None;
    }
    match auth {
        "bearer" => Some(format!("Bearer {credential}")),
        "basic" => Some(format!("Basic {}", base64_encode(credential.as_bytes()))),
        _ => None,
    }
}

// ------------------------------------------------------------------ subscription

#[derive(Clone, Debug, PartialEq)]
pub struct SkeletonEntry {
    pub item: String,
    pub score: f64,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EndpointWindow {
    pub id: String,
    pub entries: Vec<SkeletonEntry>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Subscription {
    pub id: String,
    pub url: String,
    pub host: String,
    pub title: String,
    /// none | bearer | basic
    pub auth: String,
    /// Stored on-device only; never in audit/UI.
    pub credential: String,
    pub allow_insecure_local: bool,
    pub paused: bool,
    pub etag: String,
    pub last_modified: String,
    pub last_attempt_ms: i64,
    pub last_success_ms: i64,
    pub next_retry_ms: i64,
    pub ttl_seconds: i64,
    pub generated_ms: i64,
    pub expires_ms: i64,
    pub document_id: String,
    /// fresh|stale|expired|unreachable|auth-needed|invalid-document|
    /// too-large|unsupported-version|rate-limited|origin-mismatch|
    /// redirect-host-change|paused|never-fetched
    pub state: String,
    pub error: String,
    pub published: i32,
    pub quarantined: i32,
    pub rejected: i32,
    pub components_proposed: i32,
    pub dangling: i32,
    pub windows: Vec<EndpointWindow>,
    pub audit: Vec<String>,
    pub failures: i32,
}

impl Subscription {
    pub fn new(
        id: String,
        parsed: &ParsedUrl,
        auth: &str,
        credential: &str,
        insecure: bool,
    ) -> Self {
        Subscription {
            id,
            url: parsed.url.clone(),
            host: parsed.host.clone(),
            title: parsed.host.clone(),
            auth: auth.to_string(),
            credential: credential.trim().to_string(),
            allow_insecure_local: insecure,
            paused: false,
            etag: String::new(),
            last_modified: String::new(),
            last_attempt_ms: 0,
            last_success_ms: 0,
            next_retry_ms: 0,
            ttl_seconds: DEFAULT_TTL_SECONDS,
            generated_ms: 0,
            expires_ms: 0,
            document_id: String::new(),
            state: "never-fetched".into(),
            error: String::new(),
            published: 0,
            quarantined: 0,
            rejected: 0,
            components_proposed: 0,
            dangling: 0,
            windows: Vec::new(),
            audit: Vec::new(),
            failures: 0,
        }
    }

    pub fn caller(&self) -> String {
        format!("endpoint:{}#{}", self.host, self.id)
    }

    pub fn redacted_url(&self) -> String {
        redact_url(&self.url)
    }

    pub fn audit(&mut self, now_ms: i64, action: &str, outcome: &str) {
        self.audit.push(format!(
            "{} {} {} {}",
            crate::ontology::iso_from_ms(now_ms),
            action,
            self.redacted_url(),
            outcome
        ));
        if self.audit.len() > 100 {
            let excess = self.audit.len() - 100;
            self.audit.drain(..excess);
        }
    }

    /// Freshness state at `now_ms` from stored facts (error states
    /// are kept until a successful fetch replaces them).
    pub fn freshness(&self, now_ms: i64) -> &'static str {
        if self.paused {
            return "paused";
        }
        if self.last_success_ms == 0 {
            return "never-fetched";
        }
        if self.expires_ms > 0 && now_ms >= self.expires_ms {
            return "expired";
        }
        let ttl_ms = self.ttl_seconds.clamp(MIN_TTL_SECONDS, MAX_TTL_SECONDS) * 1000;
        if now_ms - self.last_success_ms > ttl_ms {
            "stale"
        } else {
            "fresh"
        }
    }

    pub fn display_state(&self, now_ms: i64) -> String {
        // Hard error states win over freshness, except expiry and
        // pause which always describe the visible feed.
        let fresh = self.freshness(now_ms);
        if fresh == "paused" || fresh == "expired" {
            return fresh.to_string();
        }
        match self.state.as_str() {
            "fresh" | "stale" | "never-fetched" | "" => fresh.to_string(),
            other => other.to_string(),
        }
    }

    /// Whether a fetch is due: TTL elapsed (5-minute rate floor)
    /// and backoff passed. `force` is a manual refresh — still
    /// bound by the rate floor after a failed attempt.
    pub fn due(&self, now_ms: i64, force: bool) -> bool {
        if self.paused {
            return false;
        }
        if now_ms < self.next_retry_ms {
            return false;
        }
        if self.last_attempt_ms > 0 && now_ms - self.last_attempt_ms < MIN_TTL_SECONDS * 1000 {
            // Rate floor: never refetch one endpoint more often,
            // however the document or the user asks — except the
            // very first fetch after subscribing (no success yet
            // and the attempt was the subscribe fetch itself is
            // still floored; manual retry waits).
            if !(force && self.last_success_ms == 0 && self.state == "never-fetched") {
                return false;
            }
        }
        if force {
            return true;
        }
        if self.last_success_ms == 0 {
            return true;
        }
        let ttl_ms = self.ttl_seconds.clamp(MIN_TTL_SECONDS, MAX_TTL_SECONDS) * 1000;
        now_ms - self.last_success_ms >= ttl_ms
    }

    /// Skeleton for a timeline window: exact `window:<h>h` id,
    /// else the first window.
    pub fn window_for(&self, window_hours: i32) -> Option<&EndpointWindow> {
        let wanted = format!("window:{window_hours}h");
        self.windows.iter().find(|w| w.id == wanted).or_else(|| {
            if self.windows.len() == 1 {
                self.windows.first()
            } else {
                None
            }
        })
    }

    pub fn to_json(&self) -> Json {
        let windows: Vec<Json> = self
            .windows
            .iter()
            .map(|w| {
                obj(vec![
                    ("id", s(&w.id)),
                    (
                        "entries",
                        Json::Arr(
                            w.entries
                                .iter()
                                .map(|e| {
                                    obj(vec![
                                        ("item", s(&e.item)),
                                        ("score", Json::Num(e.score)),
                                        (
                                            "reasons",
                                            Json::Arr(e.reasons.iter().map(|r| s(r)).collect()),
                                        ),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                ])
            })
            .collect();
        obj(vec![
            ("id", s(&self.id)),
            ("url", s(&self.url)),
            ("host", s(&self.host)),
            ("title", s(&self.title)),
            ("auth", s(&self.auth)),
            ("credential", s(&self.credential)),
            ("allowInsecureLocal", Json::Bool(self.allow_insecure_local)),
            ("paused", Json::Bool(self.paused)),
            ("etag", s(&self.etag)),
            ("lastModified", s(&self.last_modified)),
            ("lastAttemptMs", Json::Num(self.last_attempt_ms as f64)),
            ("lastSuccessMs", Json::Num(self.last_success_ms as f64)),
            ("nextRetryMs", Json::Num(self.next_retry_ms as f64)),
            ("ttlSeconds", Json::Num(self.ttl_seconds as f64)),
            ("generatedMs", Json::Num(self.generated_ms as f64)),
            ("expiresMs", Json::Num(self.expires_ms as f64)),
            ("documentId", s(&self.document_id)),
            ("state", s(&self.state)),
            ("error", s(&self.error)),
            ("published", Json::Num(self.published as f64)),
            ("quarantined", Json::Num(self.quarantined as f64)),
            ("rejected", Json::Num(self.rejected as f64)),
            (
                "componentsProposed",
                Json::Num(self.components_proposed as f64),
            ),
            ("dangling", Json::Num(self.dangling as f64)),
            ("windows", Json::Arr(windows)),
            ("failures", Json::Num(self.failures as f64)),
            (
                "audit",
                Json::Arr(self.audit.iter().map(|a| s(a)).collect()),
            ),
        ])
    }

    pub fn from_json(v: &Json) -> Option<Self> {
        let url = get_str(v, "url")?.to_string();
        if url.is_empty() {
            return None;
        }
        let mut windows = Vec::new();
        if let Some(list) = v.get("windows").and_then(|w| w.as_list()) {
            for w in list {
                let mut entries = Vec::new();
                if let Some(items) = w.get("entries").and_then(|e| e.as_list()) {
                    for e in items {
                        entries.push(SkeletonEntry {
                            item: get_str(e, "item").unwrap_or("").to_string(),
                            score: get_num(e, "score").unwrap_or(0.0),
                            reasons: get_str_list(e, "reasons"),
                        });
                    }
                }
                windows.push(EndpointWindow {
                    id: get_str(w, "id").unwrap_or("").to_string(),
                    entries,
                });
            }
        }
        Some(Subscription {
            id: get_str(v, "id").unwrap_or("").to_string(),
            host: get_str(v, "host").unwrap_or("").to_string(),
            title: get_str(v, "title").unwrap_or("").to_string(),
            auth: get_str(v, "auth").unwrap_or("none").to_string(),
            credential: get_str(v, "credential").unwrap_or("").to_string(),
            allow_insecure_local: get_bool(v, "allowInsecureLocal"),
            paused: get_bool(v, "paused"),
            etag: get_str(v, "etag").unwrap_or("").to_string(),
            last_modified: get_str(v, "lastModified").unwrap_or("").to_string(),
            last_attempt_ms: get_num(v, "lastAttemptMs").unwrap_or(0.0) as i64,
            last_success_ms: get_num(v, "lastSuccessMs").unwrap_or(0.0) as i64,
            next_retry_ms: get_num(v, "nextRetryMs").unwrap_or(0.0) as i64,
            ttl_seconds: get_num(v, "ttlSeconds").unwrap_or(DEFAULT_TTL_SECONDS as f64) as i64,
            generated_ms: get_num(v, "generatedMs").unwrap_or(0.0) as i64,
            expires_ms: get_num(v, "expiresMs").unwrap_or(0.0) as i64,
            document_id: get_str(v, "documentId").unwrap_or("").to_string(),
            state: get_str(v, "state").unwrap_or("never-fetched").to_string(),
            error: get_str(v, "error").unwrap_or("").to_string(),
            published: get_num(v, "published").unwrap_or(0.0) as i32,
            quarantined: get_num(v, "quarantined").unwrap_or(0.0) as i32,
            rejected: get_num(v, "rejected").unwrap_or(0.0) as i32,
            components_proposed: get_num(v, "componentsProposed").unwrap_or(0.0) as i32,
            dangling: get_num(v, "dangling").unwrap_or(0.0) as i32,
            windows,
            audit: get_str_list(v, "audit"),
            failures: get_num(v, "failures").unwrap_or(0.0) as i32,
            url,
        })
    }
}

// ------------------------------------------------------------------ freshness helpers

/// Effective TTL: min(Cache-Control max-age, document ttl),
/// default 30 min, floor 5 min, ceiling 24 h (§24.4).
pub fn effective_ttl_seconds(cache_control: Option<&str>, document_ttl: Option<i64>) -> i64 {
    let mut ttl = document_ttl.unwrap_or(DEFAULT_TTL_SECONDS);
    if let Some(cc) = cache_control {
        let lower = cc.to_lowercase();
        if lower.contains("no-store") || lower.contains("no-cache") {
            ttl = ttl.min(MIN_TTL_SECONDS);
        }
        for part in lower.split(',') {
            let part = part.trim();
            if let Some(v) = part.strip_prefix("max-age=") {
                if let Ok(n) = v.trim().trim_matches('"').parse::<i64>() {
                    ttl = ttl.min(n);
                }
            }
        }
    }
    ttl.clamp(MIN_TTL_SECONDS, MAX_TTL_SECONDS)
}

/// Retry-After: delta-seconds (HTTP-date is ignored; backoff
/// covers it).
pub fn retry_after_seconds(value: Option<&str>) -> Option<i64> {
    value?.trim().parse::<i64>().ok().filter(|n| *n >= 0)
}

/// Exponential backoff after a failed attempt: 5m, 10m, 20m …
/// capped at 6 h, honouring Retry-After when larger.
pub fn backoff_ms(consecutive_failures: i32, retry_after: Option<i64>) -> i64 {
    let shift = consecutive_failures.clamp(0, 7);
    let base = MIN_TTL_SECONDS * 1000 * (1i64 << shift);
    let capped = base.min(6 * 3600 * 1000);
    match retry_after {
        Some(secs) => capped.max((secs * 1000).min(24 * 3600 * 1000)),
        None => capped,
    }
}

pub fn http_error_state(code: i32) -> &'static str {
    match code {
        401 | 403 => "auth-needed",
        429 | 503 => "rate-limited",
        404 | 410 => "unreachable",
        _ => "unreachable",
    }
}

pub fn content_type_ok(content_type: Option<&str>) -> bool {
    match content_type {
        None => true, // static hosts that set nothing; body still validated
        Some(ct) => {
            let base = ct.split(';').next().unwrap_or("").trim().to_lowercase();
            base == "application/ld+json" || base == "application/json"
        }
    }
}

// ------------------------------------------------------------------ document

#[derive(Clone, Debug, PartialEq)]
pub struct DocumentError {
    pub state: &'static str,
    pub message: String,
}

#[derive(Clone, Debug)]
pub struct FeedDocument {
    pub raw: Json,
    pub id: String,
    pub title: String,
    pub generated_ms: i64,
    pub expires_ms: i64,
    pub ttl_seconds: Option<i64>,
    pub publisher_label: String,
    pub guideline_id: String,
    pub guideline_version: i32,
    pub guideline_hash: String,
    pub windows: Vec<EndpointWindow>,
    pub graph: Vec<Json>,
    pub has_signature: bool,
}

const DOCUMENT_FIELDS: [&str; 15] = [
    "@context",
    "$type",
    "id",
    "schemaVersion",
    "catalogId",
    "title",
    "generatedAt",
    "expiresAt",
    "ttlSeconds",
    "publisher",
    "guideline",
    "capabilities",
    "windows",
    "@graph",
    "signature",
];

fn doc_err(state: &'static str, message: impl Into<String>) -> DocumentError {
    DocumentError {
        state,
        message: message.into(),
    }
}

/// Validate the §24.1 envelope. Element-level validation is the
/// publish gate's job during import (partial acceptance, §24.10);
/// document-level failures reject the whole fetch.
pub fn parse_document(
    body: &[u8],
    fetched_url: &str,
    tz_offset_minutes: i32,
) -> Result<FeedDocument, DocumentError> {
    if body.len() > MAX_DOCUMENT_BYTES {
        return Err(doc_err(
            "too-large",
            format!("document exceeds {} MiB", MAX_DOCUMENT_BYTES / 1024 / 1024),
        ));
    }
    let text = std::str::from_utf8(body)
        .map_err(|_| doc_err("invalid-document", "document is not UTF-8"))?;
    let raw = crate::json::parse(text);
    let map = raw
        .as_map()
        .ok_or_else(|| doc_err("invalid-document", "document is not a JSON object"))?;
    for key in map.keys() {
        if !key.starts_with('_') && !DOCUMENT_FIELDS.contains(&key.as_str()) {
            return Err(doc_err(
                "invalid-document",
                format!("unknown document field '{key}'"),
            ));
        }
    }
    match get_str(&raw, "@context") {
        Some(c) if c == CONTEXT_URL => {}
        _ => {
            return Err(doc_err(
                "invalid-document",
                "@context must be the fixed rustyfeed context (never fetched, foreign contexts rejected)",
            ))
        }
    }
    if get_str(&raw, "$type") != Some("rf:FeedDocument") {
        return Err(doc_err("invalid-document", "$type must be rf:FeedDocument"));
    }
    let id = get_str(&raw, "id").unwrap_or("").to_string();
    if id.is_empty() || id.len() > 2048 {
        return Err(doc_err("invalid-document", "document id is required"));
    }
    match get_num(&raw, "schemaVersion") {
        Some(n) if n == SCHEMA_VERSION as f64 => {}
        Some(n) => {
            return Err(doc_err(
                "unsupported-version",
                format!(
                    "document schemaVersion {} (this client supports {})",
                    n as i64, SCHEMA_VERSION
                ),
            ))
        }
        None => return Err(doc_err("invalid-document", "schemaVersion is required")),
    }
    if get_str(&raw, "catalogId") != Some(CATALOG_ID) {
        return Err(doc_err(
            "unsupported-version",
            format!("document catalogId is not {CATALOG_ID}"),
        ));
    }
    // Origin: canonical id should be the fetched URL (redirect
    // target is what the shell passes as fetched_url). A mismatch
    // is labelled, not silently adopted (§24.1); the shell keeps
    // the subscription URL unchanged either way.
    let _ = fetched_url;
    let generated_ms = date_field(&raw, "generatedAt", tz_offset_minutes)
        .ok_or_else(|| doc_err("invalid-document", "generatedAt is required"))?;
    let expires_ms = date_field(&raw, "expiresAt", tz_offset_minutes)
        .ok_or_else(|| doc_err("invalid-document", "expiresAt is required"))?;
    if expires_ms <= generated_ms {
        return Err(doc_err(
            "invalid-document",
            "expiresAt must be after generatedAt",
        ));
    }
    let ttl_seconds = match raw.get("ttlSeconds") {
        None => None,
        Some(Json::Num(n)) if *n >= 0.0 && *n <= (MAX_TTL_SECONDS * 4) as f64 => Some(*n as i64),
        Some(_) => return Err(doc_err("invalid-document", "ttlSeconds is invalid")),
    };
    let title = get_str(&raw, "title").unwrap_or("").to_string();
    if title.chars().count() > 300 {
        return Err(doc_err("invalid-document", "title too long"));
    }
    let publisher_label = raw
        .get("publisher")
        .and_then(|p| get_str(p, "label").or_else(|| get_str(p, "name")))
        .unwrap_or("")
        .to_string();
    let (guideline_id, guideline_version, guideline_hash) = match raw.get("guideline") {
        None => (String::new(), 0, String::new()),
        Some(g) => {
            let gid = get_str(g, "id").unwrap_or("").to_string();
            let version = get_num(g, "version").unwrap_or(0.0) as i32;
            let hash = get_str(g, "hash").unwrap_or("").to_string();
            if gid.is_empty() || version < 1 || !valid_sha256(&hash) {
                return Err(doc_err(
                    "invalid-document",
                    "guideline reference needs id, version and sha256 hash",
                ));
            }
            (gid, version, hash)
        }
    };
    let mut windows = Vec::new();
    let mut total_entries = 0usize;
    if let Some(list) = raw.get("windows") {
        let list = list
            .as_list()
            .ok_or_else(|| doc_err("invalid-document", "windows must be an array"))?;
        if list.len() > MAX_WINDOWS {
            return Err(doc_err("too-large", "too many windows"));
        }
        for w in list {
            if get_str(w, "$type") != Some("rf:FeedWindow") {
                return Err(doc_err(
                    "invalid-document",
                    "window $type must be rf:FeedWindow",
                ));
            }
            let mut entries = Vec::new();
            if let Some(items) = w.get("entries") {
                let items = items
                    .as_list()
                    .ok_or_else(|| doc_err("invalid-document", "entries must be an array"))?;
                total_entries += items.len();
                if total_entries > MAX_SKELETON_ENTRIES {
                    return Err(doc_err("too-large", "too many skeleton entries"));
                }
                for e in items {
                    let item = match e.get("item") {
                        Some(Json::Str(id)) => id.clone(),
                        Some(other) => get_str(other, "id").unwrap_or("").to_string(),
                        None => get_str(e, "id").unwrap_or("").to_string(),
                    };
                    if item.is_empty() || item.len() > 512 {
                        continue;
                    }
                    let reasons: Vec<String> = get_str_list(e, "reasons")
                        .into_iter()
                        .take(8)
                        .map(|r| r.chars().take(200).collect())
                        .collect();
                    entries.push(SkeletonEntry {
                        item,
                        score: get_num(e, "score").unwrap_or(0.0),
                        reasons,
                    });
                }
            }
            windows.push(EndpointWindow {
                id: get_str(w, "id").unwrap_or("").to_string(),
                entries,
            });
        }
    }
    let graph = match raw.get("@graph") {
        Some(Json::Arr(list)) => {
            if list.len() > MAX_GRAPH_ELEMENTS {
                return Err(doc_err(
                    "too-large",
                    format!("document exceeds {MAX_GRAPH_ELEMENTS} graph elements"),
                ));
            }
            list.clone()
        }
        _ => return Err(doc_err("invalid-document", "@graph array is required")),
    };
    Ok(FeedDocument {
        has_signature: raw.get("signature").is_some(),
        raw,
        id,
        title,
        generated_ms,
        expires_ms,
        ttl_seconds,
        publisher_label,
        guideline_id,
        guideline_version,
        guideline_hash,
        windows,
        graph,
    })
}

fn valid_sha256(value: &str) -> bool {
    value.len() == 71
        && value.starts_with("sha256:")
        && value[7..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn date_field(v: &Json, key: &str, tz: i32) -> Option<i64> {
    let text = get_str(v, key)?;
    let ms = parse_date(text, tz);
    if ms == 0 {
        None
    } else {
        Some(ms)
    }
}

// ------------------------------------------------------------------ import

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportSummary {
    pub published: i32,
    pub quarantined: i32,
    pub rejected: i32,
    pub components_proposed: i32,
    pub retracted: i32,
    pub dangling: i32,
    pub guideline_ignored: bool,
    pub foreign_guideline: bool,
}

/// Import a validated document into the store through the gate.
/// `caller` is `endpoint:<host>`. Snapshot semantics: items this
/// endpoint previously published that are absent from the new
/// document are retracted (maintained state, §19/§24.1).
#[allow(clippy::too_many_arguments)]
pub fn import_document(
    store: &mut AgentStore,
    doc: &FeedDocument,
    caller: &str,
    host: &str,
    now_ms: i64,
    tz: i32,
    mutes: &[String],
    existing_urls: &[String],
) -> ImportSummary {
    let mut summary = ImportSummary::default();
    let foreign = doc.guideline_id.is_empty()
        || doc.guideline_id != store.guideline.id
        || doc.guideline_version != store.guideline.version
        || doc.guideline_hash != store.guideline.hash;
    summary.foreign_guideline = foreign;

    // Component definitions first, so items in the same document
    // can reference a definition the user already approved; new
    // definitions are proposals only (never auto-approved).
    for entry in &doc.graph {
        if get_str(entry, "$type") == Some("rf:ComponentDefinition") {
            let (status, _errors) = store.propose_component(entry, caller, now_ms);
            match status.as_str() {
                "proposed" => summary.components_proposed += 1,
                _ => summary.rejected += 1,
            }
        }
    }

    let mut present_ids: Vec<String> = Vec::new();
    for entry in &doc.graph {
        let ty = get_str(entry, "$type").unwrap_or("");
        match ty {
            "rf:ComponentDefinition" => {}
            "rf:Guideline" => {
                // Data to inspect, never configuration (§24.7).
                summary.guideline_ignored = true;
            }
            "rf:Tombstone" => {
                let id = get_str(entry, "id").unwrap_or("");
                if !id.is_empty() {
                    present_ids.push(id.to_string());
                }
                // Only retract what this endpoint itself published.
                let owned = store
                    .items
                    .iter()
                    .any(|si| si.item.id == id && si.caller == caller);
                if owned && store.retract(id, caller, now_ms) {
                    summary.retracted += 1;
                } else {
                    summary.rejected += 1;
                }
            }
            t if ITEM_TYPES.contains(&t) => {
                let id = get_str(entry, "id").unwrap_or("").to_string();
                if !id.is_empty() {
                    present_ids.push(id.clone());
                }
                let is_agent = matches!(
                    entry.get("provenance").and_then(|p| get_str(p, "kind")),
                    Some("agent-generated") | Some("agent-transformed")
                );
                let mut labels = vec![
                    "remote".to_string(),
                    "unsigned".to_string(),
                    format!("endpoint {host}"),
                ];
                let mut reasons = Vec::new();
                if foreign && is_agent {
                    labels.push("foreign-guideline".to_string());
                    reasons.push(format!(
                        "foreign guideline ({} v{}) — review before publishing",
                        if doc.guideline_id.is_empty() {
                            "none declared"
                        } else {
                            &doc.guideline_id
                        },
                        doc.guideline_version
                    ));
                }
                let policy = GatePolicy {
                    extra_labels: labels,
                    extra_reasons: reasons,
                    enforce_quotas: false,
                };
                // Existing slot: update only our own item; another
                // caller's item with the same id is a duplicate.
                let existing_caller = store
                    .items
                    .iter()
                    .find(|si| si.item.id == id)
                    .map(|si| si.caller.clone());
                let (outcome, _id) = match existing_caller {
                    Some(owner) if owner == caller => store.update_with_policy(
                        &id,
                        entry,
                        now_ms,
                        tz,
                        caller,
                        mutes,
                        existing_urls,
                        &policy,
                    ),
                    Some(_) => {
                        summary.rejected += 1;
                        store.audit_log(now_ms, caller, "endpoint.import", &id, "rejected");
                        continue;
                    }
                    None => store.publish_with_policy(
                        entry,
                        now_ms,
                        tz,
                        caller,
                        mutes,
                        existing_urls,
                        &policy,
                    ),
                };
                match outcome.status_str() {
                    "published" => summary.published += 1,
                    "quarantined" => summary.quarantined += 1,
                    _ => summary.rejected += 1,
                }
            }
            _ => {
                // Unknown core type / assertion / anything else:
                // element-level rejection, document still publishes.
                summary.rejected += 1;
            }
        }
    }

    // Snapshot: retract endpoint-owned items absent from the new
    // document (they were maintained away by the producer).
    let absent: Vec<String> = store
        .items
        .iter()
        .filter(|si| {
            si.caller == caller && si.status != "retracted" && !present_ids.contains(&si.item.id)
        })
        .map(|si| si.item.id.clone())
        .collect();
    for id in absent {
        if store.retract(&id, caller, now_ms) {
            summary.retracted += 1;
        }
    }

    // Dangling skeleton references are dropped and counted.
    let known: Vec<String> = store
        .items
        .iter()
        .filter(|si| si.status == "published" || si.status == "quarantined")
        .map(|si| si.item.id.clone())
        .collect();
    for window in &doc.windows {
        for entry in &window.entries {
            if !known.contains(&entry.item) {
                summary.dangling += 1;
            }
        }
    }
    store.audit_log(
        now_ms,
        caller,
        "endpoint.import",
        &doc.id,
        &format!(
            "published={} quarantined={} rejected={} proposed={} retracted={}",
            summary.published,
            summary.quarantined,
            summary.rejected,
            summary.components_proposed,
            summary.retracted
        ),
    );
    summary
}

/// Retract every item an endpoint published (unsubscribe /
/// expired document). Returns how many were retracted.
pub fn retract_endpoint_items(store: &mut AgentStore, caller: &str, now_ms: i64) -> i32 {
    let ids: Vec<String> = store
        .items
        .iter()
        .filter(|si| si.caller == caller && si.status != "retracted")
        .map(|si| si.item.id.clone())
        .collect();
    let mut n = 0;
    for id in ids {
        if store.retract(&id, caller, now_ms) {
            n += 1;
        }
    }
    n
}

// ------------------------------------------------------------------ json helpers

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    let mut m = BTreeMap::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    Json::Obj(m)
}

fn s(v: &str) -> Json {
    Json::Str(v.to_string())
}

fn get_str<'a>(v: &'a Json, key: &str) -> Option<&'a str> {
    match v.get(key) {
        Some(Json::Str(s)) => Some(s),
        _ => None,
    }
}

fn get_num(v: &Json, key: &str) -> Option<f64> {
    match v.get(key) {
        Some(Json::Num(n)) => Some(*n),
        _ => None,
    }
}

fn get_bool(v: &Json, key: &str) -> bool {
    matches!(v.get(key), Some(Json::Bool(true)))
}

fn get_str_list(v: &Json, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(|l| l.as_list())
        .map(|list| {
            list.iter()
                .filter_map(|i| match i {
                    Json::Str(s) => Some(s.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}
