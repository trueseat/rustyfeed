//! Agent-built feed (ontology spec v1): owns the AgentStore,
//! persists it to filesDir/agent-feed.json, runs the publish
//! gate for IPC/file-bundle items and exposes published /
//! quarantined rows to the GPUI shell. Approval default is
//! auto+quarantine (guideline.approval_mode = "auto").

use crate::engine::{now_millis, Engine};
use rustyfeed_core::json::{self, Json};
use rustyfeed_core::ontology::{AgentStore, Guideline};
use rustyfeed_core::source::parse_list;
use rustyfeed_core::FeedItem;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub struct AgentState {
    store: AgentStore,
    path: PathBuf,
    tz_offset_minutes: i32,
}

static AGENT: OnceLock<Mutex<AgentState>> = OnceLock::new();

fn guideline_hash(guideline: &Guideline) -> String {
    let digest = Sha256::digest(guideline.canonical_string().as_bytes());
    format!("sha256:{}", hex(&digest))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Load (or create) the store. Called from nativeInit with the
/// same filesDir the engine uses; idempotent.
pub fn init(files_dir: &std::path::Path, tz_offset_minutes: i32, followed_tags: Vec<String>) {
    if AGENT.get().is_some() {
        return;
    }
    let path = files_dir.join("agent-feed.json");
    let store = std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| AgentStore::from_json(&json::parse(&text), tz_offset_minutes))
        .unwrap_or_else(|| {
            let mut guideline = Guideline::default_guideline(followed_tags);
            guideline.hash = guideline_hash(&guideline);
            AgentStore::new(guideline)
        });
    let _ = AGENT.set(Mutex::new(AgentState {
        store,
        path,
        tz_offset_minutes,
    }));
}

fn with_state<R>(f: impl FnOnce(&mut AgentState) -> R) -> Option<R> {
    AGENT.get().map(|m| f(&mut m.lock().unwrap()))
}

fn save(state: &AgentState) {
    let text = json::stringify(&state.store.to_json());
    let tmp = state.path.with_extension("json.tmp");
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &state.path);
    }
}

fn gate_inputs(engine: &Engine) -> (Vec<String>, Vec<String>, Vec<(String, String, String)>) {
    let settings = engine.settings();
    let mutes = parse_list(&settings.mute_words_raw.replace(',', " "), false);
    let (_v, result, _r) = engine.snapshot();
    let mut urls = Vec::new();
    let mut existing = Vec::new();
    if let Some(result) = result {
        for item in &result.items {
            urls.push(item.link.clone());
            existing.push((item.id.clone(), item.link.clone(), item.title.clone()));
        }
    }
    (mutes, urls, existing)
}

/// MCP-shaped JSON-RPC dispatch (AgentService IPC). Caller is
/// Binder-verified in Java, never taken from the body.
pub fn dispatch(engine: &Engine, request_json: &str, caller: &str) -> String {
    let (mutes, urls, existing) = gate_inputs(engine);
    let request = json::parse(request_json);
    let response = with_state(|state| {
        let response = state.store.dispatch(
            &request,
            now_millis(),
            state.tz_offset_minutes,
            caller,
            &mutes,
            &urls,
            &existing,
        );
        save(state);
        response
    });
    match response {
        Some(r) => json::stringify(&r),
        None => "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32000,\"message\":\"agent store not initialised\"}}".into(),
    }
}

/// Import a .rf.json bundle (file picker or share intent).
/// Returns a human summary for the status line / settings.
pub fn import_bundle(engine: &Engine, text: &str, caller: &str) -> String {
    let (mutes, urls, _existing) = gate_inputs(engine);
    let bundle = json::parse(text);
    if matches!(bundle, Json::Null) {
        return "Bundle import failed: not JSON.".into();
    }
    let summary = with_state(|state| {
        let summary = state.store.import_bundle(
            &bundle,
            now_millis(),
            state.tz_offset_minutes,
            caller,
            &mutes,
            &urls,
        );
        save(state);
        summary
    });
    match summary {
        Some(s) => {
            let get = |k: &str| s.get(k).map(|v| v.as_int()).unwrap_or(0);
            format!(
                "Agent bundle: {} published, {} quarantined for review, {} rejected.",
                get("published"),
                get("quarantined"),
                get("rejected")
            )
        }
        None => "Bundle import failed: agent store not initialised.".into(),
    }
}

/// One published/quarantined agent item as a feed row plus the
/// labels/reasons the shell renders (why-shown, review).
#[derive(Clone)]
pub struct AgentRow {
    pub item: FeedItem,
    pub id: String,
    pub labels: Vec<String>,
    pub reasons: Vec<String>,
    pub caller: String,
}

fn to_row(store_item: &rustyfeed_core::ontology::StoreItem) -> AgentRow {
    let t = &store_item.item;
    let summary = if !t.abstract_text.is_empty() {
        t.abstract_text.clone()
    } else {
        t.text.chars().take(500).collect()
    };
    AgentRow {
        item: FeedItem {
            id: t.id.clone(),
            title: t.headline.clone(),
            link: t.url.clone(),
            source: format!("Agent · {}", t.item_type.trim_start_matches("rf:")),
            summary,
            published_millis: t.published_ms,
            category: rustyfeed_core::Category::Custom,
            author: if t.author.is_empty() {
                t.agent_id.clone()
            } else {
                t.author.clone()
            },
            tags: t.concepts.iter().map(|(label, _)| label.clone()).collect(),
            score: 0,
            image_url: String::new(),
        },
        id: t.id.clone(),
        labels: store_item.labels.clone(),
        reasons: store_item.reasons.clone(),
        caller: store_item.caller.clone(),
    }
}

pub fn published_rows() -> Vec<AgentRow> {
    with_state(|state| {
        state
            .store
            .published_items(now_millis())
            .iter()
            .map(|i| to_row(i))
            .collect()
    })
    .unwrap_or_default()
}

pub fn quarantined_rows() -> Vec<AgentRow> {
    with_state(|state| {
        state
            .store
            .quarantined_items()
            .iter()
            .map(|i| to_row(i))
            .collect()
    })
    .unwrap_or_default()
}

pub fn approve(id: &str) -> bool {
    with_state(|state| {
        let ok = state.store.approve(id, now_millis());
        if ok {
            save(state);
        }
        ok
    })
    .unwrap_or(false)
}

pub fn reject_quarantined(id: &str) -> bool {
    with_state(|state| {
        let ok = state.store.reject_quarantined(id, now_millis());
        if ok {
            save(state);
        }
        ok
    })
    .unwrap_or(false)
}

pub fn why_shown(id: &str) -> Vec<String> {
    with_state(|state| state.store.why_shown(id)).unwrap_or_default()
}

pub struct GuidelineInfo {
    pub version: i32,
    pub approval_mode: String,
    pub paused: bool,
    pub published: usize,
    pub quarantined: usize,
    pub audit_tail: Vec<String>,
}

pub fn guideline_info() -> Option<GuidelineInfo> {
    with_state(|state| GuidelineInfo {
        version: state.store.guideline.version,
        approval_mode: state.store.guideline.approval_mode.clone(),
        paused: state.store.paused,
        published: state.store.published_items(now_millis()).len(),
        quarantined: state.store.quarantined_items().len(),
        audit_tail: state.store.audit.iter().rev().take(8).cloned().collect(),
    })
}

/// User edits create a new guideline version with a fresh hash;
/// items keep the version they were published under.
pub fn set_approval_mode(mode: &str) {
    with_state(|state| {
        if state.store.guideline.approval_mode != mode {
            state.store.guideline.approval_mode = mode.to_string();
            state.store.guideline.version += 1;
            state.store.guideline.hash = guideline_hash(&state.store.guideline);
            save(state);
        }
    });
}

pub fn set_paused(paused: bool) {
    with_state(|state| {
        state.store.paused = paused;
        save(state);
    });
}
