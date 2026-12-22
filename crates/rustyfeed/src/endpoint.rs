//! Extension endpoint client (FEED-SPEC §24, static profile):
//! subscription persistence (`filesDir/endpoints.json`, document
//! cache in `filesDir/endpoint-cache/`), conditional-GET fetch
//! through the Java HTTP bridge, gate import via agent.rs, and
//! per-endpoint pause/unsubscribe/audit. Fetch triggers are
//! panel open and manual refresh only — no background polling.

use crate::agent;
use crate::engine::{now_millis, Engine, HttpClient, USER_AGENT};
use rustyfeed_core::endpoint::{
    authorization_header, backoff_ms, content_type_ok, effective_ttl_seconds, host_of_url,
    http_error_state, parse_document, parse_endpoint_url, privacy_disclosure, retry_after_seconds,
    ParsedUrl, Subscription, MAX_ENDPOINTS,
};
use rustyfeed_core::json::{self, Json};
use rustyfeed_core::settings::Settings;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

struct EndpointState {
    subs: Vec<Subscription>,
    path: PathBuf,
    cache_dir: PathBuf,
    /// Endpoint id the user asked to refresh individually.
    pending_refresh: Option<String>,
}

static ENDPOINTS: OnceLock<Mutex<EndpointState>> = OnceLock::new();

pub fn init(files_dir: &std::path::Path) {
    if ENDPOINTS.get().is_some() {
        return;
    }
    let path = files_dir.join("endpoints.json");
    let subs = std::fs::read_to_string(&path)
        .ok()
        .map(|text| {
            let v = json::parse(&text);
            v.get("subscriptions")
                .and_then(|l| l.as_list())
                .map(|list| list.iter().filter_map(Subscription::from_json).collect())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let _ = ENDPOINTS.set(Mutex::new(EndpointState {
        subs,
        path,
        cache_dir: files_dir.join("endpoint-cache"),
        pending_refresh: None,
    }));
}

fn with_state<R>(f: impl FnOnce(&mut EndpointState) -> R) -> Option<R> {
    ENDPOINTS.get().map(|m| f(&mut m.lock().unwrap()))
}

fn save(state: &EndpointState) {
    let doc = Json::Obj(
        [(
            "subscriptions".to_string(),
            Json::Arr(state.subs.iter().map(|s| s.to_json()).collect()),
        )]
        .into_iter()
        .collect(),
    );
    let tmp = state.path.with_extension("json.tmp");
    if std::fs::write(&tmp, json::stringify(&doc)).is_ok() {
        let _ = std::fs::rename(&tmp, &state.path);
    }
}

pub fn subscriptions() -> Vec<Subscription> {
    with_state(|state| state.subs.clone()).unwrap_or_default()
}

pub fn has_subscriptions() -> bool {
    with_state(|state| !state.subs.is_empty()).unwrap_or(false)
}

fn subscription_id(url: &str) -> String {
    let hash = Sha256::digest(url.as_bytes());
    hash[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// Validate a subscribe form without storing anything; returns
/// the privacy disclosure to show for confirmation (§24.8).
pub fn review_subscription(
    url: &str,
    auth: &str,
    credential: &str,
    allow_insecure_local: bool,
) -> Result<(ParsedUrl, String), String> {
    let parsed = parse_endpoint_url(url, allow_insecure_local)?;
    if auth != "none" && credential.trim().is_empty() {
        return Err(format!(
            "{} auth selected but no credential entered",
            if auth == "bearer" { "Bearer" } else { "Basic" }
        ));
    }
    if auth == "basic" && !credential.contains(':') {
        return Err("Basic credential must be user:password".into());
    }
    let disclosure = privacy_disclosure(&parsed, auth);
    Ok((parsed, disclosure))
}

pub fn subscribe(
    url: &str,
    auth: &str,
    credential: &str,
    allow_insecure_local: bool,
) -> Result<String, String> {
    let (parsed, _disclosure) = review_subscription(url, auth, credential, allow_insecure_local)?;
    let id = subscription_id(&parsed.url);
    with_state(|state| {
        if state.subs.iter().any(|s| s.url == parsed.url) {
            return Err("already subscribed to this endpoint".to_string());
        }
        if state.subs.len() >= MAX_ENDPOINTS {
            return Err(format!("at most {MAX_ENDPOINTS} endpoints"));
        }
        let mut sub =
            Subscription::new(id.clone(), &parsed, auth, credential, allow_insecure_local);
        sub.audit(now_millis(), "endpoint.subscribe", "confirmed");
        state.subs.push(sub);
        state.pending_refresh = Some(id.clone());
        save(state);
        Ok(id)
    })
    .unwrap_or_else(|| Err("endpoint store not initialised".into()))
}

pub fn set_paused(id: &str, paused: bool) {
    with_state(|state| {
        if let Some(sub) = state.subs.iter_mut().find(|s| s.id == id) {
            sub.paused = paused;
            sub.audit(
                now_millis(),
                if paused {
                    "endpoint.pause"
                } else {
                    "endpoint.resume"
                },
                "ok",
            );
            if !paused {
                state.pending_refresh = Some(id.to_string());
            }
            save(state);
        }
    });
}

pub fn request_refresh(id: &str) {
    with_state(|state| {
        state.pending_refresh = Some(id.to_string());
    });
}

/// Unsubscribe: delete subscription, cache and credentials, and
/// retract everything the endpoint published. Read/saved state
/// is the user's and survives.
pub fn unsubscribe(id: &str) {
    let removed = with_state(|state| {
        let pos = state.subs.iter().position(|s| s.id == id)?;
        let sub = state.subs.remove(pos);
        let _ = std::fs::remove_file(state.cache_dir.join(format!("{}.jsonld", sub.id)));
        save(state);
        Some(sub)
    })
    .flatten();
    if let Some(sub) = removed {
        agent::retract_endpoint(&sub.caller());
    }
}

/// Skeleton index for rendering: item id -> (order, score,
/// reasons, endpoint title) for the selected timeline window,
/// plus the set of endpoint callers whose items must be hidden
/// (paused/expired) or are skeleton-governed.
pub struct SkeletonIndex {
    pub entries: HashMap<String, (usize, f64, Vec<String>, String)>,
    pub hidden_callers: Vec<String>,
    pub skeleton_callers: Vec<String>,
}

pub fn skeleton_index(window_hours: i32) -> SkeletonIndex {
    let now = now_millis();
    let mut index = SkeletonIndex {
        entries: HashMap::new(),
        hidden_callers: Vec::new(),
        skeleton_callers: Vec::new(),
    };
    for sub in subscriptions() {
        let state = sub.display_state(now);
        if state == "paused" || state == "expired" {
            index.hidden_callers.push(sub.caller());
            continue;
        }
        if let Some(window) = sub.window_for(window_hours) {
            index.skeleton_callers.push(sub.caller());
            for (order, entry) in window.entries.iter().enumerate() {
                index.entries.entry(entry.item.clone()).or_insert((
                    order,
                    entry.score,
                    entry.reasons.clone(),
                    sub.title.clone(),
                ));
            }
        }
    }
    index
}

fn status_line(sub: &Subscription, now: i64) -> Option<String> {
    let state = sub.display_state(now);
    let title = if sub.title.is_empty() {
        sub.host.clone()
    } else {
        sub.title.clone()
    };
    match state.as_str() {
        "fresh" => {
            if sub.quarantined > 0 || sub.rejected > 0 {
                Some(format!(
                    "Endpoint {title}: {} published, {} quarantined for Review, {} rejected.",
                    sub.published, sub.quarantined, sub.rejected
                ))
            } else {
                None
            }
        }
        "stale" => Some(format!(
            "Endpoint {title}: stale (offline copy, updated {}).",
            relative_age(now - sub.last_success_ms)
        )),
        "expired" => Some(format!(
            "Endpoint {title}: expired — its items were withdrawn. Refresh or unsubscribe in Settings."
        )),
        "paused" => None,
        "never-fetched" => Some(format!("Endpoint {title}: not fetched yet.")),
        other => Some(format!(
            "Endpoint {title}: {other}{}. Last good {}.",
            if sub.error.is_empty() {
                String::new()
            } else {
                format!(" — {}", sub.error)
            },
            if sub.last_success_ms > 0 {
                relative_age(now - sub.last_success_ms)
            } else {
                "never".to_string()
            }
        )),
    }
}

fn relative_age(ms: i64) -> String {
    if ms < 60_000 {
        "just now".into()
    } else if ms < 3_600_000 {
        format!("{} min ago", ms / 60_000)
    } else if ms < 86_400_000 {
        format!("{} h ago", ms / 3_600_000)
    } else {
        format!("{} d ago", ms / 86_400_000)
    }
}

/// Fetch every due endpoint (or the individually requested one)
/// and import through the gate. Returns panel status lines.
pub fn refresh_all(
    engine: &Engine,
    http: &Arc<dyn HttpClient>,
    _settings: &Settings,
    force: bool,
    tz_offset_minutes: i32,
) -> Vec<String> {
    let now = now_millis();
    let (subs, pending) =
        match with_state(|state| (state.subs.clone(), state.pending_refresh.take())) {
            Some(v) => v,
            None => return Vec::new(),
        };
    for sub in &subs {
        let requested = pending.as_deref() == Some(sub.id.as_str());
        if sub.paused {
            continue;
        }
        if !requested && !sub.due(now, force) {
            continue;
        }
        // A requested refresh still honours the rate floor unless
        // this endpoint has never been attempted.
        if requested
            && sub.last_attempt_ms > 0
            && now - sub.last_attempt_ms < 300_000
            && sub.last_success_ms > 0
        {
            continue;
        }
        fetch_one(engine, http, sub, tz_offset_minutes);
    }
    subscriptions()
        .iter()
        .filter_map(|sub| status_line(sub, now_millis()))
        .collect()
}

fn update_sub(id: &str, f: impl FnOnce(&mut Subscription)) {
    with_state(|state| {
        if let Some(sub) = state.subs.iter_mut().find(|s| s.id == id) {
            f(sub);
            save(state);
        }
    });
}

fn fail(sub: &Subscription, state: &str, message: String, retry_after: Option<i64>) {
    let now = now_millis();
    update_sub(&sub.id, |s| {
        s.state = state.to_string();
        s.error = message;
        s.failures += 1;
        s.next_retry_ms = now + backoff_ms(s.failures - 1, retry_after);
        s.audit(now, "endpoint.fetch", state);
    });
}

fn fetch_one(
    engine: &Engine,
    http: &Arc<dyn HttpClient>,
    sub: &Subscription,
    tz_offset_minutes: i32,
) {
    let now = now_millis();
    update_sub(&sub.id, |s| {
        s.last_attempt_ms = now;
    });
    let mut headers: Vec<(String, String)> = vec![
        ("User-Agent".into(), USER_AGENT.into()),
        (
            "Accept".into(),
            "application/ld+json; profile=\"https://trueseat.github.io/rustyfeed/ns/v1\", application/json;q=0.9"
                .into(),
        ),
    ];
    if let Some(auth) = authorization_header(&sub.auth, &sub.credential) {
        headers.push(("Authorization".into(), auth));
    }
    if !sub.etag.is_empty() {
        headers.push(("If-None-Match".into(), sub.etag.clone()));
    }
    if !sub.last_modified.is_empty() {
        headers.push(("If-Modified-Since".into(), sub.last_modified.clone()));
    }
    if sub.allow_insecure_local {
        // Internal bridge flag, stripped by Java before sending.
        headers.push(("X-Rustyfeed-Allow-Insecure-Local".into(), "1".into()));
    }
    let resp = match http.request("GET", &sub.url, &headers, None) {
        Ok(resp) => resp,
        Err(message) => {
            let state = if message.starts_with("too-large") {
                "too-large"
            } else {
                "unreachable"
            };
            fail(sub, state, message, None);
            return;
        }
    };
    // Redirect to another host: surface, never silently adopt
    // (§24.4). The subscription URL is unchanged.
    if !resp.final_url.is_empty() {
        let final_host = host_of_url(&resp.final_url);
        if !final_host.is_empty() && final_host != sub.host {
            fail(
                sub,
                "redirect-host-change",
                format!(
                    "redirected to {final_host}; confirm by subscribing to the new URL in Settings"
                ),
                None,
            );
            return;
        }
    }
    if resp.code == 304 {
        // Freshness refreshed without re-parsing (§24.4).
        let expired = sub.expires_ms > 0 && now >= sub.expires_ms;
        update_sub(&sub.id, |s| {
            s.last_success_ms = now;
            s.failures = 0;
            s.next_retry_ms = 0;
            s.error.clear();
            s.state = if expired { "expired" } else { "fresh" }.into();
            s.ttl_seconds =
                effective_ttl_seconds(resp.cache_control.as_deref(), Some(s.ttl_seconds));
            s.audit(now, "endpoint.fetch", "304-not-modified");
        });
        if expired {
            agent::retract_endpoint(&sub.caller());
        }
        return;
    }
    if !(200..300).contains(&resp.code) {
        fail(
            sub,
            http_error_state(resp.code),
            format!("HTTP {}", resp.code),
            retry_after_seconds(resp.retry_after.as_deref()),
        );
        return;
    }
    if !content_type_ok(resp.content_type.as_deref()) {
        fail(
            sub,
            "invalid-document",
            format!(
                "unexpected Content-Type {}",
                resp.content_type.as_deref().unwrap_or("")
            ),
            None,
        );
        return;
    }
    let fetched_url = if resp.final_url.is_empty() {
        sub.url.clone()
    } else {
        resp.final_url.clone()
    };
    let doc = match parse_document(&resp.body, &fetched_url, tz_offset_minutes) {
        Ok(doc) => doc,
        Err(e) => {
            fail(sub, e.state, e.message, None);
            return;
        }
    };
    // Origin: canonical id on another host is rejected (§24.1).
    let doc_host = host_of_url(&doc.id);
    if !doc_host.is_empty() && doc_host != sub.host {
        fail(
            sub,
            "origin-mismatch",
            format!(
                "document id host {doc_host} differs from endpoint host {}",
                sub.host
            ),
            None,
        );
        return;
    }
    if doc.expires_ms <= now {
        update_sub(&sub.id, |s| {
            s.state = "expired".into();
            s.error = "document already expired".into();
            s.generated_ms = doc.generated_ms;
            s.expires_ms = doc.expires_ms;
            s.document_id = doc.id.clone();
            s.windows = Vec::new();
            s.published = 0;
            s.quarantined = 0;
            s.audit(now, "endpoint.fetch", "expired");
        });
        agent::retract_endpoint(&sub.caller());
        return;
    }
    let summary = agent::import_endpoint_document(engine, &doc, &sub.caller(), &sub.host);
    // Cache the document body for offline inspection/recovery.
    with_state(|state| {
        let _ = std::fs::create_dir_all(&state.cache_dir);
        let _ = std::fs::write(
            state.cache_dir.join(format!("{}.jsonld", sub.id)),
            &resp.body,
        );
    });
    update_sub(&sub.id, |s| {
        s.state = "fresh".into();
        s.error = if summary.foreign_guideline {
            "foreign guideline — agent items quarantined for Review".into()
        } else {
            String::new()
        };
        s.failures = 0;
        s.next_retry_ms = 0;
        s.last_success_ms = now;
        s.etag = resp.etag.clone().unwrap_or_default();
        s.last_modified = resp.last_modified.clone().unwrap_or_default();
        s.ttl_seconds = effective_ttl_seconds(resp.cache_control.as_deref(), doc.ttl_seconds);
        s.generated_ms = doc.generated_ms;
        s.expires_ms = doc.expires_ms;
        s.document_id = doc.id.clone();
        if !doc.title.is_empty() {
            s.title = doc.title.clone();
        }
        s.windows = doc.windows.clone();
        s.published = summary.published;
        s.quarantined = summary.quarantined;
        s.rejected = summary.rejected;
        s.components_proposed = summary.components_proposed;
        s.dangling = summary.dangling;
        s.audit(
            now,
            "endpoint.fetch",
            &format!(
                "ok published={} quarantined={} rejected={} proposed={}",
                summary.published,
                summary.quarantined,
                summary.rejected,
                summary.components_proposed
            ),
        );
    });
}
