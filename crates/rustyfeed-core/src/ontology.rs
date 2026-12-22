//! Ontology feed spec v1 core: typed `rf:` items, the versioned
//! guideline, and the deterministic two-stage publish gate
//! (docs/FEED-SPEC.md). Stage 1 is shape validation mirroring
//! docs/spec/feed-item.schema.json; stage 2 is policy (evidence,
//! dedupe, expiry, mutes, quotas, safety, approval mode). The agent
//! proposes typed JSON; this module decides publish / quarantine /
//! reject. No network, no dependencies, plain text only.

use crate::compose::{
    builtin_definitions, parse_definition, valid_component_name, validate_data,
    ComponentDefinition, PRIMITIVES,
};
use crate::date::parse_date;
use crate::json::{stringify, Json};
use crate::model::{Category, FeedItem};
use crate::source::normalize_link;
use std::collections::BTreeMap;

pub const CATALOG_ID: &str = "rustyfeed:catalog/v1";
pub const SCHEMA_VERSION: i32 = 1;

pub const ITEM_TYPES: [&str; 13] = [
    "rf:Post",
    "rf:Article",
    "rf:Claim",
    "rf:Poll",
    "rf:Event",
    "rf:Video",
    "rf:Audio",
    "rf:Image",
    "rf:Task",
    "rf:Alert",
    "rf:Digest",
    "rf:Recommendation",
    "rf:Card",
];

pub const ACTIONS: [&str; 7] = [
    "openSource",
    "save",
    "dismiss",
    "muteSource",
    "muteTopic",
    "whyShown",
    "report",
];

const CONCEPT_SCHEMES: [&str; 3] = ["followed", "source", "inferred"];
const EVIDENCE_RELATIONS: [&str; 3] = ["supports", "contradicts", "context"];
const PROVENANCE_KINDS: [&str; 3] = ["source", "agent-generated", "agent-transformed"];
const SIGNATURE_STATUSES: [&str; 5] = ["unsigned", "signed", "verified", "revoked", "expired"];
const CONFIDENCES: [&str; 3] = ["low", "medium", "high"];
const RANKING_CATEGORIES: [&str; 6] = ["mikroblog", "news", "reddit", "custom", "agent", "saved"];

const TOP_LEVEL_FIELDS: [&str; 25] = [
    "$type",
    "id",
    "schemaVersion",
    "catalogId",
    "headline",
    "abstract",
    "text",
    "language",
    "url",
    "attributedTo",
    "container",
    "publishedAt",
    "updatedAt",
    "fetchedAt",
    "expiresAt",
    "generatedAt",
    "concepts",
    "evidence",
    "confidence",
    "provenance",
    "rights",
    "ranking",
    "actions",
    "replaces",
    "component",
];

const SENSITIVE_KEYWORDS: [&str; 15] = [
    "medical",
    "health",
    "zdrowie",
    "lekarz",
    "finance",
    "finans",
    "pieniądze",
    "legal",
    "prawo",
    "polityka",
    "politics",
    "wybory",
    "election",
    "wojna",
    "war",
];

const ADVICE_KEYWORDS: [&str; 4] = ["porada", "advice", "inwestuj", "diagnoza"];

// ---------------------------------------------------------------- errors

#[derive(Clone, Debug, PartialEq)]
pub struct GateError {
    pub code: String,
    pub path: String,
    pub message: String,
    pub retryable: bool,
}

impl GateError {
    pub fn new(code: &str, path: &str, message: impl Into<String>, retryable: bool) -> Self {
        GateError {
            code: code.to_string(),
            path: path.to_string(),
            message: message.into(),
            retryable,
        }
    }
    pub fn to_json(&self) -> Json {
        obj(vec![
            ("code", s(&self.code)),
            ("path", s(&self.path)),
            ("message", s(&self.message)),
            ("retryable", Json::Bool(self.retryable)),
        ])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Publish {
        labels: Vec<String>,
    },
    Quarantine {
        reasons: Vec<String>,
        labels: Vec<String>,
    },
    Reject {
        errors: Vec<GateError>,
    },
}

impl Outcome {
    pub fn status_str(&self) -> &'static str {
        match self {
            Outcome::Publish { .. } => "published",
            Outcome::Quarantine { .. } => "quarantined",
            Outcome::Reject { .. } => "rejected",
        }
    }
    pub fn labels(&self) -> &[String] {
        match self {
            Outcome::Publish { labels } => labels,
            Outcome::Quarantine { labels, .. } => labels,
            Outcome::Reject { .. } => &[],
        }
    }
    pub fn reasons(&self) -> &[String] {
        match self {
            Outcome::Quarantine { reasons, .. } => reasons,
            _ => &[],
        }
    }
    pub fn to_json(&self) -> Json {
        let errors = match self {
            Outcome::Reject { errors } => Json::Arr(errors.iter().map(|e| e.to_json()).collect()),
            _ => Json::Arr(Vec::new()),
        };
        obj(vec![
            ("status", s(self.status_str())),
            ("labels", arr_strs(self.labels())),
            ("reasons", arr_strs(self.reasons())),
            ("errors", errors),
        ])
    }
}

/// Extra gate policy for a transport (endpoint client, §24.7):
/// client-added labels/reasons the producer cannot remove, and
/// whether guideline publish quotas apply. Endpoint documents are
/// maintained snapshots bounded by document/element caps, so the
/// per-hour agent quota does not apply to them; every other gate
/// rule (shape, citations, dedupe, expiry, mutes, approval mode,
/// quarantine triggers) applies unchanged.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GatePolicy {
    pub extra_labels: Vec<String>,
    pub extra_reasons: Vec<String>,
    pub enforce_quotas: bool,
}

impl GatePolicy {
    pub fn standard() -> Self {
        GatePolicy {
            extra_labels: Vec::new(),
            extra_reasons: Vec::new(),
            enforce_quotas: true,
        }
    }
}

// ---------------------------------------------------------------- guideline

#[derive(Clone, Debug, PartialEq)]
pub struct Guideline {
    pub id: String,
    pub version: i32,
    pub hash: String,
    pub topics: Vec<String>,
    pub exclude_sources: Vec<String>,
    pub item_types: Vec<String>,
    pub min_citations: i32,
    pub max_age_hours: i32,
    pub default_ttl_hours: i32,
    pub per_hour: i32,
    pub per_day: i32,
    pub max_share_per_source: f64,
    /// "auto" (auto-publish with quarantine thresholds) | "queue" | "manual".
    pub approval_mode: String,
    pub instructions: String,
    pub mikroblog_over_news: bool,
    pub followed_tags_first: bool,
}

impl Guideline {
    pub fn default_guideline(followed_tags: Vec<String>) -> Self {
        let mut instructions = String::from(
            "Build the feed under this guideline. Prefer mikroblog over news, and \
             followed tags over merely popular topics. Cite primary sources for \
             every factual claim (evidence edges, not a bibliography); prefer the \
             primary source over aggregators. Label single-source items and say \
             what is uncertain. Emit typed rf: items only, plain text, no HTML; \
             https URLs only. Agent-generated items need generatedAt and \
             expiresAt. Search existing items before publishing to avoid \
             duplicates, validate each item, and fix structured errors instead \
             of retrying blindly. Sensitive topics (medical, financial, legal, \
             politics, war) and low-confidence claims go to quarantine, not \
             straight to the feed.",
        );
        if !followed_tags.is_empty() {
            instructions.push_str(&format!(" Followed tags: {}.", followed_tags.join(", ")));
        }
        Guideline {
            id: "guideline:adam-main".to_string(),
            version: 1,
            hash: format!("sha256:{}", "0".repeat(64)),
            topics: followed_tags,
            exclude_sources: Vec::new(),
            item_types: ITEM_TYPES.iter().map(|t| t.to_string()).collect(),
            min_citations: 1,
            max_age_hours: 24,
            default_ttl_hours: 72,
            per_hour: 20,
            per_day: 100,
            max_share_per_source: 0.3,
            approval_mode: "auto".to_string(),
            instructions,
            mikroblog_over_news: true,
            followed_tags_first: true,
        }
    }

    /// Parse the docs/spec/examples/guideline.json shape. Missing
    /// fields fall back to the default guideline's values.
    pub fn from_json(v: &Json) -> Option<Self> {
        let map = v.as_map()?;
        if let Some(t) = get_str(v, "$type") {
            if t != "rf:Guideline" {
                return None;
            }
        }
        let mut g = Guideline::default_guideline(Vec::new());
        if let Some(id) = get_str(v, "id") {
            if !id.is_empty() {
                g.id = id.to_string();
            }
        }
        if let Some(n) = get_num(v, "version") {
            g.version = n as i32;
        }
        if let Some(h) = get_str(v, "hash") {
            g.hash = h.to_string();
        }
        if let Some(scope) = v.get("scope") {
            if let Some(topics) = get_str_list(scope, "topics") {
                g.topics = topics;
            }
            if let Some(ex) = get_str_list(scope, "excludeSources") {
                g.exclude_sources = ex;
            }
        }
        if let Some(types) = get_str_list(v, "itemTypes") {
            g.item_types = types;
        }
        if let Some(ev) = v.get("evidence") {
            if let Some(n) = get_num(ev, "minCitations") {
                g.min_citations = n as i32;
            }
        }
        if let Some(fr) = v.get("freshness") {
            if let Some(n) = get_num(fr, "maxAgeHours") {
                g.max_age_hours = n as i32;
            }
            if let Some(n) = get_num(fr, "defaultTtlHours") {
                g.default_ttl_hours = n as i32;
            }
        }
        if let Some(q) = v.get("quotas") {
            if let Some(n) = get_num(q, "perHour") {
                g.per_hour = n as i32;
            }
            if let Some(n) = get_num(q, "perDay") {
                g.per_day = n as i32;
            }
            if let Some(n) = get_num(q, "maxSharePerSource") {
                g.max_share_per_source = n;
            }
        }
        if let Some(ap) = v.get("approval") {
            if let Some(mode) = get_str(ap, "mode") {
                if ["auto", "queue", "manual"].contains(&mode) {
                    g.approval_mode = mode.to_string();
                }
            }
        }
        if let Some(r) = v.get("ranking") {
            if let Some(b) = get_bool(r, "mikroblogOverNews") {
                g.mikroblog_over_news = b;
            }
            if let Some(b) = get_bool(r, "followedTagsFirst") {
                g.followed_tags_first = b;
            }
        }
        if let Some(ins) = get_str(v, "instructions") {
            g.instructions = ins.to_string();
        }
        let _ = map;
        Some(g)
    }

    pub fn to_json(&self) -> Json {
        obj(vec![
            ("$type", s("rf:Guideline")),
            ("id", s(&self.id)),
            ("version", Json::Num(self.version as f64)),
            ("hash", s(&self.hash)),
            ("owner", s("user")),
            (
                "scope",
                obj(vec![
                    ("topics", arr_strs(&self.topics)),
                    ("includeSources", Json::Arr(Vec::new())),
                    ("excludeSources", arr_strs(&self.exclude_sources)),
                ]),
            ),
            ("catalogId", s(CATALOG_ID)),
            ("itemTypes", arr_strs(&self.item_types)),
            (
                "evidence",
                obj(vec![
                    ("minCitations", Json::Num(self.min_citations as f64)),
                    ("primarySourcePreferred", Json::Bool(true)),
                    ("singleSourceLabel", Json::Bool(true)),
                ]),
            ),
            (
                "freshness",
                obj(vec![
                    ("maxAgeHours", Json::Num(self.max_age_hours as f64)),
                    ("defaultTtlHours", Json::Num(self.default_ttl_hours as f64)),
                ]),
            ),
            (
                "quotas",
                obj(vec![
                    ("perHour", Json::Num(self.per_hour as f64)),
                    ("perDay", Json::Num(self.per_day as f64)),
                    ("maxSharePerSource", Json::Num(self.max_share_per_source)),
                ]),
            ),
            (
                "safety",
                obj(vec![
                    ("sensitiveTopics", s("quarantine")),
                    ("advice", s("label")),
                ]),
            ),
            (
                "approval",
                obj(vec![
                    ("mode", s(&self.approval_mode)),
                    ("thresholds", obj(vec![])),
                ]),
            ),
            (
                "ranking",
                obj(vec![
                    ("mikroblogOverNews", Json::Bool(self.mikroblog_over_news)),
                    ("followedTagsFirst", Json::Bool(self.followed_tags_first)),
                    ("weights", obj(vec![])),
                ]),
            ),
            ("instructions", s(&self.instructions)),
        ])
    }

    /// Deterministic string the shell hashes (sha256) into `hash`:
    /// the guideline JSON without the hash field itself. Keys are
    /// sorted (BTreeMap), so this is stable across runs.
    pub fn canonical_string(&self) -> String {
        let mut v = self.to_json();
        if let Json::Obj(ref mut m) = v {
            m.remove("hash");
        }
        stringify(&v)
    }
}

// ---------------------------------------------------------------- typed item

/// An item's use of a declarative component (see compose.rs):
/// `component: {definition, version, data, fallback{headline,
/// text}}`. `fallback_text` is `fallback.text`, else
/// `fallback.headline`, else empty.
#[derive(Clone, Debug, PartialEq)]
pub struct ComponentUse {
    pub definition: String,
    pub version: i32,
    pub data: Json,
    pub fallback_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TypedItem {
    pub raw: Json,
    pub item_type: String,
    pub id: String,
    pub headline: String,
    pub abstract_text: String,
    pub text: String,
    pub url: String,
    pub language: String,
    pub published_ms: i64,
    pub expires_ms: i64,
    pub generated_ms: i64,
    pub category: String,
    /// (label, scheme) pairs.
    pub concepts: Vec<(String, String)>,
    pub evidence_count: usize,
    pub primary_evidence_count: usize,
    pub confidence: String,
    pub provenance_kind: String,
    pub agent_id: String,
    pub guideline_version: i32,
    pub reasons: Vec<String>,
    pub score: f64,
    pub actions: Vec<String>,
    pub author: String,
    pub container: String,
    pub component: Option<ComponentUse>,
    /// container if nonempty, else host of url, else agent_id.
    pub source_label: String,
}

impl TypedItem {
    pub fn is_agent(&self) -> bool {
        self.provenance_kind == "agent-generated" || self.provenance_kind == "agent-transformed"
    }
    fn signature_status(&self) -> String {
        self.raw
            .get("provenance")
            .and_then(|p| get_str(p, "signatureStatus"))
            .unwrap_or("")
            .to_string()
    }
    fn evidence_relations(&self) -> Vec<String> {
        match self.raw.get("evidence").and_then(|e| e.as_list()) {
            Some(list) => list
                .iter()
                .filter_map(|e| get_str(e, "relation").map(|r| r.to_string()))
                .collect(),
            None => Vec::new(),
        }
    }
}

// ---------------------------------------------------------------- json helpers

pub(crate) fn obj(pairs: Vec<(&str, Json)>) -> Json {
    let mut m = BTreeMap::new();
    for (k, v) in pairs {
        m.insert(k.to_string(), v);
    }
    Json::Obj(m)
}

fn s(v: &str) -> Json {
    Json::Str(v.to_string())
}

fn arr_strs(items: &[String]) -> Json {
    Json::Arr(items.iter().map(|i| s(i)).collect())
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

fn get_bool(v: &Json, key: &str) -> Option<bool> {
    match v.get(key) {
        Some(Json::Bool(b)) => Some(*b),
        _ => None,
    }
}

fn get_str_list(v: &Json, key: &str) -> Option<Vec<String>> {
    v.get(key)?.as_list().map(|list| {
        list.iter()
            .filter_map(|i| match i {
                Json::Str(s) => Some(s.clone()),
                _ => None,
            })
            .collect()
    })
}

fn host_of(url: &str) -> String {
    let rest = url.split("://").nth(1).unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("");
    let host = host.split(':').next().unwrap_or("");
    host.to_lowercase()
}

fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        text.to_string()
    } else {
        text.chars().take(max).collect()
    }
}

/// Epoch millis -> ISO 8601 UTC (`2026-12-21T11:00:00Z`, with
/// `.mmm` when the millis part is nonzero).
pub fn iso_from_ms(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let days = secs.div_euclid(86_400);
    let day_secs = secs.rem_euclid(86_400);
    // Civil from days (Howard Hinnant's algorithm, inverse of date.rs).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    let (h, mi, sec) = (day_secs / 3600, (day_secs % 3600) / 60, day_secs % 60);
    if millis == 0 {
        format!("{year:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{sec:02}Z")
    } else {
        format!("{year:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{sec:02}.{millis:03}Z")
    }
}

// ---------------------------------------------------------------- stage 1: shape

fn shape_err(errors: &mut Vec<GateError>, code: &str, path: &str, message: impl Into<String>) {
    errors.push(GateError::new(code, path, message, true));
}

fn check_unknown_fields(
    errors: &mut Vec<GateError>,
    v: &Json,
    allowed: &[&str],
    path: &str,
    allow_underscore: bool,
) {
    if let Some(map) = v.as_map() {
        for key in map.keys() {
            if allow_underscore && key.starts_with('_') {
                continue;
            }
            if !allowed.contains(&key.as_str()) {
                shape_err(
                    errors,
                    "unknown_field",
                    &format!("{path}.{key}"),
                    format!("unknown field '{key}'"),
                );
            }
        }
    }
}

/// Optional string field with a max length (chars). Returns the
/// value ("" when absent/invalid, recording an error when invalid).
fn opt_string(
    errors: &mut Vec<GateError>,
    v: &Json,
    key: &str,
    path: &str,
    max_chars: usize,
) -> String {
    match v.get(key) {
        None => String::new(),
        Some(Json::Str(text)) => {
            if text.chars().count() > max_chars {
                shape_err(
                    errors,
                    "too_long",
                    path,
                    format!("{key} exceeds {max_chars} chars"),
                );
            }
            text.clone()
        }
        Some(_) => {
            shape_err(
                errors,
                "invalid_type",
                path,
                format!("{key} must be a string"),
            );
            String::new()
        }
    }
}

fn check_https_url(errors: &mut Vec<GateError>, url: &str, path: &str) {
    let ok = url.starts_with("https://")
        && !host_of(url).is_empty()
        && !url.chars().any(|c| c.is_whitespace() || (c as u32) < 0x20);
    if !ok {
        shape_err(
            errors,
            "invalid_url",
            path,
            "URL must be an https URI with a host",
        );
    }
}

fn check_plain_text(errors: &mut Vec<GateError>, text: &str, path: &str) {
    let chars: Vec<char> = text.chars().collect();
    for pair in chars.windows(2) {
        if pair[0] == '<' && (pair[1].is_ascii_alphabetic() || pair[1] == '/') {
            shape_err(
                errors,
                "html_not_allowed",
                path,
                "plain text only: HTML markup is not allowed",
            );
            return;
        }
    }
}

fn check_language(errors: &mut Vec<GateError>, lang: &str, path: &str) {
    // ^[a-z]{2,3}(-[A-Za-z0-9]+)?$
    let (main, sub) = match lang.split_once('-') {
        Some((a, b)) => (a, Some(b)),
        None => (lang, None),
    };
    let main_ok = (2..=3).contains(&main.len()) && main.bytes().all(|b| b.is_ascii_lowercase());
    let sub_ok = match sub {
        None => true,
        Some(sub) => !sub.is_empty() && sub.bytes().all(|b| b.is_ascii_alphanumeric()),
    };
    if !main_ok || !sub_ok {
        shape_err(
            errors,
            "invalid_language",
            path,
            "language must look like 'pl' or 'pl-PL'",
        );
    }
}

fn check_sha256(errors: &mut Vec<GateError>, value: &str, path: &str) {
    let ok = value.len() == 71
        && value.starts_with("sha256:")
        && value[7..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
    if !ok {
        shape_err(
            errors,
            "invalid_hash",
            path,
            "hash must be sha256:<64 lowercase hex chars>",
        );
    }
}

/// Optional date-time field; returns epoch millis (0 absent/invalid).
fn opt_date(
    errors: &mut Vec<GateError>,
    v: &Json,
    key: &str,
    path: &str,
    tz_offset_minutes: i32,
) -> i64 {
    match v.get(key) {
        None => 0,
        Some(Json::Str(text)) => {
            let ms = parse_date(text, tz_offset_minutes);
            if ms == 0 {
                shape_err(
                    errors,
                    "invalid_date",
                    path,
                    format!("{key} is not a parseable date-time"),
                );
            }
            ms
        }
        Some(_) => {
            shape_err(
                errors,
                "invalid_type",
                path,
                format!("{key} must be a date-time string"),
            );
            0
        }
    }
}

fn check_actor(errors: &mut Vec<GateError>, v: &Json, key: &str, expected_type: &str) -> String {
    let path = format!("$.{key}");
    let actor = match v.get(key) {
        None => return String::new(),
        Some(a) => a,
    };
    if actor.as_map().is_none() {
        shape_err(
            errors,
            "invalid_type",
            &path,
            format!("{key} must be an object"),
        );
        return String::new();
    }
    check_unknown_fields(
        errors,
        actor,
        &["$type", "name", "service", "url"],
        &path,
        false,
    );
    match get_str(actor, "$type") {
        Some(t) if t == expected_type => {}
        _ => shape_err(
            errors,
            "invalid_type",
            &format!("{path}.$type"),
            format!("{key}.$type must be {expected_type}"),
        ),
    }
    let name = opt_string(errors, actor, "name", &format!("{path}.name"), 200);
    if actor.get("name").is_none() || name.is_empty() {
        shape_err(
            errors,
            "missing_field",
            &format!("{path}.name"),
            "name is required",
        );
    }
    let service = opt_string(errors, actor, "service", &format!("{path}.service"), 100);
    if actor.get("service").is_none() || service.is_empty() {
        shape_err(
            errors,
            "missing_field",
            &format!("{path}.service"),
            "service is required",
        );
    }
    let url = opt_string(errors, actor, "url", &format!("{path}.url"), 2048);
    if !url.is_empty() {
        check_https_url(errors, &url, &format!("{path}.url"));
    }
    name
}

/// Bound an item's component slot data even before the definition
/// is known (unknown components may publish on fallback text):
/// shallow nesting, bounded nodes and string lengths.
fn check_component_data_bounds(
    errors: &mut Vec<GateError>,
    v: &Json,
    path: &str,
    depth: usize,
    nodes: &mut usize,
) {
    *nodes += 1;
    if *nodes > 256 {
        if *nodes == 257 {
            shape_err(
                errors,
                "too_many",
                "$.component.data",
                "component data exceeds 256 nodes",
            );
        }
        return;
    }
    if depth > 4 {
        shape_err(errors, "too_deep", path, "component data nested too deeply");
        return;
    }
    match v {
        Json::Obj(map) => {
            for (key, value) in map {
                check_component_data_bounds(
                    errors,
                    value,
                    &format!("{path}.{key}"),
                    depth + 1,
                    nodes,
                );
            }
        }
        Json::Arr(items) => {
            for (i, item) in items.iter().enumerate() {
                check_component_data_bounds(
                    errors,
                    item,
                    &format!("{path}[{i}]"),
                    depth + 1,
                    nodes,
                );
            }
        }
        Json::Str(text) => {
            if text.chars().count() > 1000 {
                shape_err(
                    errors,
                    "too_long",
                    path,
                    "component data string exceeds 1000 chars",
                );
            }
        }
        _ => {}
    }
}

/// Stage-1 shape validation mirroring feed-item.schema.json.
/// Collects every violation as a structured, retryable error.
pub fn parse_item(v: &Json, tz_offset_minutes: i32) -> Result<TypedItem, Vec<GateError>> {
    let mut errors: Vec<GateError> = Vec::new();
    let map = match v.as_map() {
        Some(m) => m,
        None => {
            return Err(vec![GateError::new(
                "invalid_type",
                "$",
                "item must be a JSON object",
                true,
            )]);
        }
    };
    check_unknown_fields(&mut errors, v, &TOP_LEVEL_FIELDS, "$", true);

    // $type: closed enum.
    let item_type = match get_str(v, "$type") {
        Some(t) if ITEM_TYPES.contains(&t) => t.to_string(),
        Some(t) => {
            shape_err(
                &mut errors,
                "unknown_type",
                "$.$type",
                format!("unknown item type '{t}'"),
            );
            t.to_string()
        }
        None => {
            shape_err(&mut errors, "missing_field", "$.$type", "$type is required");
            String::new()
        }
    };

    let id = opt_string(&mut errors, v, "id", "$.id", 512);
    if !map.contains_key("id") || id.is_empty() {
        shape_err(&mut errors, "missing_field", "$.id", "id is required");
    }

    match get_num(v, "schemaVersion") {
        Some(n) if n == SCHEMA_VERSION as f64 => {}
        Some(_) => shape_err(
            &mut errors,
            "unsupported_schema_version",
            "$.schemaVersion",
            format!("schemaVersion must be {SCHEMA_VERSION}"),
        ),
        None => shape_err(
            &mut errors,
            "missing_field",
            "$.schemaVersion",
            "schemaVersion is required",
        ),
    }
    match get_str(v, "catalogId") {
        Some(c) if c == CATALOG_ID => {}
        Some(_) => shape_err(
            &mut errors,
            "unknown_catalog",
            "$.catalogId",
            format!("catalogId must be {CATALOG_ID}"),
        ),
        None => shape_err(
            &mut errors,
            "missing_field",
            "$.catalogId",
            "catalogId is required",
        ),
    }

    let headline = opt_string(&mut errors, v, "headline", "$.headline", 300);
    if !map.contains_key("headline") || headline.is_empty() {
        shape_err(
            &mut errors,
            "missing_field",
            "$.headline",
            "headline is required (1..300 chars)",
        );
    }
    let abstract_text = opt_string(&mut errors, v, "abstract", "$.abstract", 1000);
    let text = opt_string(&mut errors, v, "text", "$.text", 20000);
    check_plain_text(&mut errors, &headline, "$.headline");
    check_plain_text(&mut errors, &abstract_text, "$.abstract");
    check_plain_text(&mut errors, &text, "$.text");

    let language = opt_string(&mut errors, v, "language", "$.language", 35);
    if !language.is_empty() {
        check_language(&mut errors, &language, "$.language");
    }

    let url = opt_string(&mut errors, v, "url", "$.url", 2048);
    if !url.is_empty() {
        check_https_url(&mut errors, &url, "$.url");
    }
    let _ = opt_string(&mut errors, v, "replaces", "$.replaces", 512);

    let author = check_actor(&mut errors, v, "attributedTo", "rf:Account");
    let container = check_actor(&mut errors, v, "container", "rf:Container");

    let published_ms = opt_date(
        &mut errors,
        v,
        "publishedAt",
        "$.publishedAt",
        tz_offset_minutes,
    );
    if !map.contains_key("publishedAt") {
        shape_err(
            &mut errors,
            "missing_field",
            "$.publishedAt",
            "publishedAt is required",
        );
    }
    let _ = opt_date(
        &mut errors,
        v,
        "updatedAt",
        "$.updatedAt",
        tz_offset_minutes,
    );
    let _ = opt_date(
        &mut errors,
        v,
        "fetchedAt",
        "$.fetchedAt",
        tz_offset_minutes,
    );
    let expires_ms = opt_date(
        &mut errors,
        v,
        "expiresAt",
        "$.expiresAt",
        tz_offset_minutes,
    );
    let generated_ms = opt_date(
        &mut errors,
        v,
        "generatedAt",
        "$.generatedAt",
        tz_offset_minutes,
    );

    // concepts
    let mut concepts: Vec<(String, String)> = Vec::new();
    if let Some(raw) = v.get("concepts") {
        match raw.as_list() {
            Some(list) => {
                if list.len() > 32 {
                    shape_err(&mut errors, "too_many", "$.concepts", "at most 32 concepts");
                }
                for (i, c) in list.iter().enumerate() {
                    let path = format!("$.concepts[{i}]");
                    if c.as_map().is_none() {
                        shape_err(
                            &mut errors,
                            "invalid_type",
                            &path,
                            "concept must be an object",
                        );
                        continue;
                    }
                    check_unknown_fields(&mut errors, c, &["id", "label", "scheme"], &path, false);
                    let _ = opt_string(&mut errors, c, "id", &format!("{path}.id"), 256);
                    let label = opt_string(&mut errors, c, "label", &format!("{path}.label"), 128);
                    if c.get("label").is_none() || label.is_empty() {
                        shape_err(
                            &mut errors,
                            "missing_field",
                            &format!("{path}.label"),
                            "concept label is required",
                        );
                    }
                    let scheme = get_str(c, "scheme").unwrap_or("");
                    if !CONCEPT_SCHEMES.contains(&scheme) {
                        shape_err(
                            &mut errors,
                            "invalid_enum",
                            &format!("{path}.scheme"),
                            "scheme must be followed|source|inferred",
                        );
                    }
                    concepts.push((label, scheme.to_string()));
                }
            }
            None => shape_err(
                &mut errors,
                "invalid_type",
                "$.concepts",
                "concepts must be an array",
            ),
        }
    }

    // evidence
    let mut evidence_count = 0usize;
    let mut primary_evidence_count = 0usize;
    if let Some(raw) = v.get("evidence") {
        match raw.as_list() {
            Some(list) => {
                evidence_count = list.len();
                if list.len() > 16 {
                    shape_err(
                        &mut errors,
                        "too_many",
                        "$.evidence",
                        "at most 16 evidence entries",
                    );
                }
                for (i, e) in list.iter().enumerate() {
                    let path = format!("$.evidence[{i}]");
                    if e.as_map().is_none() {
                        shape_err(
                            &mut errors,
                            "invalid_type",
                            &path,
                            "evidence must be an object",
                        );
                        continue;
                    }
                    check_unknown_fields(
                        &mut errors,
                        e,
                        &[
                            "url",
                            "title",
                            "publisher",
                            "publishedAt",
                            "retrievedAt",
                            "quote",
                            "quoteHash",
                            "relation",
                            "primary",
                        ],
                        &path,
                        false,
                    );
                    let eurl = opt_string(&mut errors, e, "url", &format!("{path}.url"), 2048);
                    if e.get("url").is_none() || eurl.is_empty() {
                        shape_err(
                            &mut errors,
                            "missing_field",
                            &format!("{path}.url"),
                            "evidence url is required",
                        );
                    } else {
                        check_https_url(&mut errors, &eurl, &format!("{path}.url"));
                    }
                    let _ = opt_string(&mut errors, e, "title", &format!("{path}.title"), 300);
                    let _ = opt_string(
                        &mut errors,
                        e,
                        "publisher",
                        &format!("{path}.publisher"),
                        200,
                    );
                    let _ = opt_string(&mut errors, e, "quote", &format!("{path}.quote"), 500);
                    if let Some(qh) = get_str(e, "quoteHash") {
                        check_sha256(&mut errors, qh, &format!("{path}.quoteHash"));
                    } else if e.get("quoteHash").is_some() {
                        shape_err(
                            &mut errors,
                            "invalid_type",
                            &format!("{path}.quoteHash"),
                            "quoteHash must be a string",
                        );
                    }
                    let relation = get_str(e, "relation").unwrap_or("");
                    if !EVIDENCE_RELATIONS.contains(&relation) {
                        shape_err(
                            &mut errors,
                            "invalid_enum",
                            &format!("{path}.relation"),
                            "relation must be supports|contradicts|context",
                        );
                    }
                    if e.get("retrievedAt").is_none() {
                        shape_err(
                            &mut errors,
                            "missing_field",
                            &format!("{path}.retrievedAt"),
                            "evidence retrievedAt is required",
                        );
                    } else {
                        let _ = opt_date(
                            &mut errors,
                            e,
                            "retrievedAt",
                            &format!("{path}.retrievedAt"),
                            tz_offset_minutes,
                        );
                    }
                    let _ = opt_date(
                        &mut errors,
                        e,
                        "publishedAt",
                        &format!("{path}.publishedAt"),
                        tz_offset_minutes,
                    );
                    match e.get("primary") {
                        Some(Json::Bool(true)) => primary_evidence_count += 1,
                        Some(Json::Bool(false)) | None => {}
                        Some(_) => shape_err(
                            &mut errors,
                            "invalid_type",
                            &format!("{path}.primary"),
                            "primary must be a boolean",
                        ),
                    }
                }
            }
            None => shape_err(
                &mut errors,
                "invalid_type",
                "$.evidence",
                "evidence must be an array",
            ),
        }
    }

    let confidence = opt_string(&mut errors, v, "confidence", "$.confidence", 16);
    if !confidence.is_empty() && !CONFIDENCES.contains(&confidence.as_str()) {
        shape_err(
            &mut errors,
            "invalid_enum",
            "$.confidence",
            "confidence must be low|medium|high",
        );
    }

    // provenance
    let mut provenance_kind = String::new();
    let mut agent_id = String::new();
    let mut guideline_version = 0i32;
    match v.get("provenance") {
        None => shape_err(
            &mut errors,
            "missing_field",
            "$.provenance",
            "provenance is required",
        ),
        Some(p) if p.as_map().is_none() => shape_err(
            &mut errors,
            "invalid_type",
            "$.provenance",
            "provenance must be an object",
        ),
        Some(p) => {
            check_unknown_fields(
                &mut errors,
                p,
                &[
                    "kind",
                    "agentId",
                    "model",
                    "guideline",
                    "derivedFrom",
                    "signatureStatus",
                ],
                "$.provenance",
                false,
            );
            provenance_kind = get_str(p, "kind").unwrap_or("").to_string();
            if !PROVENANCE_KINDS.contains(&provenance_kind.as_str()) {
                shape_err(
                    &mut errors,
                    "invalid_enum",
                    "$.provenance.kind",
                    "kind must be source|agent-generated|agent-transformed",
                );
            }
            agent_id = opt_string(&mut errors, p, "agentId", "$.provenance.agentId", 256);
            let _ = opt_string(&mut errors, p, "model", "$.provenance.model", 200);
            if let Some(sig) = get_str(p, "signatureStatus") {
                if !SIGNATURE_STATUSES.contains(&sig) {
                    shape_err(
                        &mut errors,
                        "invalid_enum",
                        "$.provenance.signatureStatus",
                        "signatureStatus must be unsigned|signed|verified|revoked|expired",
                    );
                }
            } else if p.get("signatureStatus").is_some() {
                shape_err(
                    &mut errors,
                    "invalid_type",
                    "$.provenance.signatureStatus",
                    "signatureStatus must be a string",
                );
            }
            // guideline stamp
            let mut guideline_ok = false;
            if let Some(g) = p.get("guideline") {
                if g.as_map().is_none() {
                    shape_err(
                        &mut errors,
                        "invalid_type",
                        "$.provenance.guideline",
                        "guideline must be an object",
                    );
                } else {
                    check_unknown_fields(
                        &mut errors,
                        g,
                        &["id", "version", "hash"],
                        "$.provenance.guideline",
                        false,
                    );
                    let gid = opt_string(&mut errors, g, "id", "$.provenance.guideline.id", 256);
                    if gid.is_empty() {
                        shape_err(
                            &mut errors,
                            "missing_field",
                            "$.provenance.guideline.id",
                            "guideline id is required",
                        );
                    }
                    match get_num(g, "version") {
                        Some(n) if n >= 1.0 && n.fract() == 0.0 => {
                            guideline_version = n as i32;
                        }
                        _ => shape_err(
                            &mut errors,
                            "invalid_value",
                            "$.provenance.guideline.version",
                            "guideline version must be an integer >= 1",
                        ),
                    }
                    match get_str(g, "hash") {
                        Some(h) => check_sha256(&mut errors, h, "$.provenance.guideline.hash"),
                        None => shape_err(
                            &mut errors,
                            "missing_field",
                            "$.provenance.guideline.hash",
                            "guideline hash is required",
                        ),
                    }
                    guideline_ok = true;
                }
            }
            // derivedFrom
            let mut derived_count = 0usize;
            if let Some(raw) = p.get("derivedFrom") {
                match raw.as_list() {
                    Some(list) => {
                        derived_count = list.len();
                        if list.len() > 64 {
                            shape_err(
                                &mut errors,
                                "too_many",
                                "$.provenance.derivedFrom",
                                "at most 64 derivedFrom refs",
                            );
                        }
                        for (i, d) in list.iter().enumerate() {
                            let path = format!("$.provenance.derivedFrom[{i}]");
                            if d.as_map().is_none() {
                                shape_err(
                                    &mut errors,
                                    "invalid_type",
                                    &path,
                                    "derivedFrom ref must be an object",
                                );
                                continue;
                            }
                            check_unknown_fields(
                                &mut errors,
                                d,
                                &["id", "hash", "url"],
                                &path,
                                false,
                            );
                            let did = opt_string(&mut errors, d, "id", &format!("{path}.id"), 512);
                            if did.is_empty() {
                                shape_err(
                                    &mut errors,
                                    "missing_field",
                                    &format!("{path}.id"),
                                    "derivedFrom id is required",
                                );
                            }
                            let _ =
                                opt_string(&mut errors, d, "hash", &format!("{path}.hash"), 128);
                            let durl =
                                opt_string(&mut errors, d, "url", &format!("{path}.url"), 2048);
                            if !durl.is_empty() {
                                check_https_url(&mut errors, &durl, &format!("{path}.url"));
                            }
                        }
                    }
                    None => shape_err(
                        &mut errors,
                        "invalid_type",
                        "$.provenance.derivedFrom",
                        "derivedFrom must be an array",
                    ),
                }
            }
            if provenance_kind == "agent-generated" || provenance_kind == "agent-transformed" {
                if agent_id.is_empty() {
                    shape_err(
                        &mut errors,
                        "missing_field",
                        "$.provenance.agentId",
                        "agent items require provenance.agentId",
                    );
                }
                if !guideline_ok {
                    shape_err(
                        &mut errors,
                        "missing_field",
                        "$.provenance.guideline",
                        "agent items require provenance.guideline {id, version, hash}",
                    );
                }
                if derived_count == 0 {
                    shape_err(
                        &mut errors,
                        "missing_field",
                        "$.provenance.derivedFrom",
                        "agent items require a nonempty provenance.derivedFrom",
                    );
                }
            }
        }
    }

    // rights
    if let Some(r) = v.get("rights") {
        if r.as_map().is_none() {
            shape_err(
                &mut errors,
                "invalid_type",
                "$.rights",
                "rights must be an object",
            );
        } else {
            check_unknown_fields(
                &mut errors,
                r,
                &["license", "attribution", "excerptLimitChars"],
                "$.rights",
                false,
            );
            let _ = opt_string(&mut errors, r, "license", "$.rights.license", 512);
            let _ = opt_string(&mut errors, r, "attribution", "$.rights.attribution", 300);
            if let Some(n) = get_num(r, "excerptLimitChars") {
                if !(0.0..=20000.0).contains(&n) || n.fract() != 0.0 {
                    shape_err(
                        &mut errors,
                        "invalid_value",
                        "$.rights.excerptLimitChars",
                        "excerptLimitChars must be an integer in 0..20000",
                    );
                }
            } else if r.get("excerptLimitChars").is_some() {
                shape_err(
                    &mut errors,
                    "invalid_type",
                    "$.rights.excerptLimitChars",
                    "excerptLimitChars must be a number",
                );
            }
        }
    }

    // ranking
    let mut category = String::new();
    let mut reasons: Vec<String> = Vec::new();
    let mut score = 0.0f64;
    if let Some(r) = v.get("ranking") {
        if r.as_map().is_none() {
            shape_err(
                &mut errors,
                "invalid_type",
                "$.ranking",
                "ranking must be an object",
            );
        } else {
            check_unknown_fields(
                &mut errors,
                r,
                &[
                    "category",
                    "score",
                    "reasons",
                    "matchedConcepts",
                    "clusterId",
                ],
                "$.ranking",
                false,
            );
            category = opt_string(&mut errors, r, "category", "$.ranking.category", 32);
            if !category.is_empty() && !RANKING_CATEGORIES.contains(&category.as_str()) {
                shape_err(
                    &mut errors,
                    "invalid_enum",
                    "$.ranking.category",
                    "category must be mikroblog|news|reddit|custom|agent|saved",
                );
            }
            if let Some(n) = get_num(r, "score") {
                score = n;
            } else if r.get("score").is_some() {
                shape_err(
                    &mut errors,
                    "invalid_type",
                    "$.ranking.score",
                    "score must be a number",
                );
            }
            if let Some(raw) = r.get("reasons") {
                match raw.as_list() {
                    Some(list) => {
                        if list.len() > 16 {
                            shape_err(
                                &mut errors,
                                "too_many",
                                "$.ranking.reasons",
                                "at most 16 ranking reasons",
                            );
                        }
                        for (i, item) in list.iter().enumerate() {
                            match item {
                                Json::Str(text) => {
                                    if text.chars().count() > 300 {
                                        shape_err(
                                            &mut errors,
                                            "too_long",
                                            &format!("$.ranking.reasons[{i}]"),
                                            "reason exceeds 300 chars",
                                        );
                                    }
                                    reasons.push(text.clone());
                                }
                                _ => shape_err(
                                    &mut errors,
                                    "invalid_type",
                                    &format!("$.ranking.reasons[{i}]"),
                                    "reason must be a string",
                                ),
                            }
                        }
                    }
                    None => shape_err(
                        &mut errors,
                        "invalid_type",
                        "$.ranking.reasons",
                        "reasons must be an array",
                    ),
                }
            }
            if let Some(raw) = r.get("matchedConcepts") {
                match raw.as_list() {
                    Some(list) => {
                        if list.len() > 32 {
                            shape_err(
                                &mut errors,
                                "too_many",
                                "$.ranking.matchedConcepts",
                                "at most 32 matched concepts",
                            );
                        }
                        for (i, item) in list.iter().enumerate() {
                            match item {
                                Json::Str(text) if text.chars().count() <= 128 => {}
                                Json::Str(_) => shape_err(
                                    &mut errors,
                                    "too_long",
                                    &format!("$.ranking.matchedConcepts[{i}]"),
                                    "matched concept exceeds 128 chars",
                                ),
                                _ => shape_err(
                                    &mut errors,
                                    "invalid_type",
                                    &format!("$.ranking.matchedConcepts[{i}]"),
                                    "matched concept must be a string",
                                ),
                            }
                        }
                    }
                    None => shape_err(
                        &mut errors,
                        "invalid_type",
                        "$.ranking.matchedConcepts",
                        "matchedConcepts must be an array",
                    ),
                }
            }
            let _ = opt_string(&mut errors, r, "clusterId", "$.ranking.clusterId", 256);
        }
    }
    if category.is_empty() && provenance_kind != "source" && !provenance_kind.is_empty() {
        category = "agent".to_string();
    }

    // actions: closed enum, unique
    let mut actions: Vec<String> = Vec::new();
    if let Some(raw) = v.get("actions") {
        match raw.as_list() {
            Some(list) => {
                if list.len() > 16 {
                    shape_err(&mut errors, "too_many", "$.actions", "at most 16 actions");
                }
                for (i, a) in list.iter().enumerate() {
                    match a {
                        Json::Str(name) if ACTIONS.contains(&name.as_str()) => {
                            if actions.contains(name) {
                                shape_err(
                                    &mut errors,
                                    "duplicate_value",
                                    &format!("$.actions[{i}]"),
                                    format!("duplicate action '{name}'"),
                                );
                            } else {
                                actions.push(name.clone());
                            }
                        }
                        Json::Str(name) => shape_err(
                            &mut errors,
                            "unknown_action",
                            &format!("$.actions[{i}]"),
                            format!("unknown action '{name}'"),
                        ),
                        _ => shape_err(
                            &mut errors,
                            "invalid_type",
                            &format!("$.actions[{i}]"),
                            "action must be a string",
                        ),
                    }
                }
            }
            None => shape_err(
                &mut errors,
                "invalid_type",
                "$.actions",
                "actions must be an array",
            ),
        }
    }

    // component: declarative component use (compose.rs). Shape
    // only here; the gate checks the definition is approved (or a
    // fallback text is present) and validates data against slots.
    let mut component: Option<ComponentUse> = None;
    if let Some(raw) = v.get("component") {
        if raw.as_map().is_none() {
            shape_err(
                &mut errors,
                "invalid_type",
                "$.component",
                "component must be an object",
            );
        } else {
            check_unknown_fields(
                &mut errors,
                raw,
                &["definition", "version", "data", "fallback"],
                "$.component",
                false,
            );
            let definition = opt_string(
                &mut errors,
                raw,
                "definition",
                "$.component.definition",
                128,
            );
            if definition.is_empty() {
                shape_err(
                    &mut errors,
                    "missing_field",
                    "$.component.definition",
                    "component definition name is required",
                );
            } else if !valid_component_name(&definition) {
                shape_err(
                    &mut errors,
                    "invalid_name",
                    "$.component.definition",
                    "definition must look like rf:PriceCard or x-acme:PriceCard",
                );
            }
            let version = match get_num(raw, "version") {
                Some(n) if n.fract() == 0.0 && (1.0..=999.0).contains(&n) => n as i32,
                _ => {
                    shape_err(
                        &mut errors,
                        "invalid_value",
                        "$.component.version",
                        "component version must be an integer in 1..=999",
                    );
                    0
                }
            };
            let data = match raw.get("data") {
                None => obj(vec![]),
                Some(data @ Json::Obj(map)) => {
                    if map.len() > 32 {
                        shape_err(
                            &mut errors,
                            "too_many",
                            "$.component.data",
                            "component data holds at most 32 keys",
                        );
                    }
                    let mut nodes = 0usize;
                    check_component_data_bounds(
                        &mut errors,
                        data,
                        "$.component.data",
                        0,
                        &mut nodes,
                    );
                    data.clone()
                }
                Some(_) => {
                    shape_err(
                        &mut errors,
                        "invalid_type",
                        "$.component.data",
                        "component data must be an object",
                    );
                    obj(vec![])
                }
            };
            let mut fallback_text = String::new();
            if let Some(fallback) = raw.get("fallback") {
                if fallback.as_map().is_none() {
                    shape_err(
                        &mut errors,
                        "invalid_type",
                        "$.component.fallback",
                        "component fallback must be an object",
                    );
                } else {
                    check_unknown_fields(
                        &mut errors,
                        fallback,
                        &["headline", "text"],
                        "$.component.fallback",
                        false,
                    );
                    let fb_headline = opt_string(
                        &mut errors,
                        fallback,
                        "headline",
                        "$.component.fallback.headline",
                        300,
                    );
                    let fb_text = opt_string(
                        &mut errors,
                        fallback,
                        "text",
                        "$.component.fallback.text",
                        20000,
                    );
                    check_plain_text(&mut errors, &fb_headline, "$.component.fallback.headline");
                    check_plain_text(&mut errors, &fb_text, "$.component.fallback.text");
                    fallback_text = if !fb_text.is_empty() {
                        fb_text
                    } else {
                        fb_headline
                    };
                }
            }
            component = Some(ComponentUse {
                definition,
                version,
                data,
                fallback_text,
            });
        }
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    let source_label = if !container.is_empty() {
        container.clone()
    } else if !url.is_empty() {
        host_of(&url)
    } else {
        agent_id.clone()
    };

    Ok(TypedItem {
        raw: v.clone(),
        item_type,
        id,
        headline,
        abstract_text,
        text,
        url,
        language,
        published_ms,
        expires_ms,
        generated_ms,
        category,
        concepts,
        evidence_count,
        primary_evidence_count,
        confidence,
        provenance_kind,
        agent_id,
        guideline_version,
        reasons,
        score,
        actions,
        author,
        container,
        component,
        source_label,
    })
}

// ---------------------------------------------------------------- store + gate

#[derive(Clone, Debug, PartialEq)]
pub struct StoreItem {
    pub item: TypedItem,
    /// "published" | "quarantined" | "retracted"
    pub status: String,
    pub labels: Vec<String>,
    pub reasons: Vec<String>,
    pub received_ms: i64,
    pub caller: String,
}

/// A declarative component definition in the registry. Proposed
/// definitions wait for user approval; only approved ones render.
#[derive(Clone, Debug, PartialEq)]
pub struct StoreComponent {
    pub definition: ComponentDefinition,
    /// "approved" | "proposed" | "rejected"
    pub status: String,
    pub caller: String,
    pub received_ms: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AgentStore {
    pub guideline: Guideline,
    pub items: Vec<StoreItem>,
    pub components: Vec<StoreComponent>,
    pub audit: Vec<String>,
    pub paused: bool,
    /// FeedWindow skeleton entries: (item id, score, reasons).
    pub skeleton: Vec<(String, f64, Vec<String>)>,
}

const HOUR_MS: i64 = 3_600_000;
const DAY_MS: i64 = 86_400_000;
const AUDIT_CAP: usize = 200;

fn contains_ci(haystack: &str, needle: &str) -> bool {
    !needle.is_empty() && haystack.to_lowercase().contains(&needle.to_lowercase())
}

/// Keyword match for sensitive topics: substring (Polish stems like
/// "finans" should match "finanse"), except the short ambiguous
/// "war", which must appear as a whole word (not in "towar"/"warning").
fn keyword_hit(haystack_lower: &str, keyword: &str) -> bool {
    if keyword != "war" {
        return haystack_lower.contains(keyword);
    }
    let bytes = haystack_lower.as_bytes();
    let mut start = 0;
    while let Some(pos) = haystack_lower[start..].find("war") {
        let i = start + pos;
        let before_ok = i == 0
            || !haystack_lower[..i]
                .chars()
                .last()
                .unwrap()
                .is_alphanumeric();
        let after = i + 3;
        let after_ok = after >= bytes.len()
            || !haystack_lower[after..]
                .chars()
                .next()
                .unwrap()
                .is_alphanumeric();
        if before_ok && after_ok {
            return true;
        }
        start = i + 3;
    }
    false
}

impl AgentStore {
    pub fn new(guideline: Guideline) -> Self {
        let mut store = AgentStore {
            guideline,
            items: Vec::new(),
            components: Vec::new(),
            audit: Vec::new(),
            paused: false,
            skeleton: Vec::new(),
        };
        store.seed_builtin_components();
        store
    }

    /// Seed shipped definitions as approved, skipping any
    /// name+version already in the registry (a user-rejected
    /// builtin stays rejected).
    fn seed_builtin_components(&mut self) {
        for raw in builtin_definitions() {
            if let Ok(definition) = parse_definition(&raw) {
                let known = self.components.iter().any(|c| {
                    c.definition.name == definition.name
                        && c.definition.version == definition.version
                });
                if !known {
                    self.components.push(StoreComponent {
                        definition,
                        status: "approved".to_string(),
                        caller: "builtin".to_string(),
                        received_ms: 0,
                    });
                }
            }
        }
    }

    /// Propose a component definition for user approval. A valid
    /// definition is always `proposed`, never auto-approved.
    /// Returns (status, errors) with status proposed|rejected.
    pub fn propose_component(
        &mut self,
        v: &Json,
        caller: &str,
        now_ms: i64,
    ) -> (String, Vec<GateError>) {
        let label = format!(
            "{}@{}",
            get_str(v, "name").unwrap_or(""),
            get_num(v, "version").unwrap_or(0.0) as i32
        );
        if self.paused {
            self.audit_log(now_ms, caller, "feed.propose_component", &label, "rejected");
            return (
                "rejected".to_string(),
                vec![GateError::new(
                    "paused",
                    "$",
                    "publishing is paused by the user",
                    true,
                )],
            );
        }
        let definition = match parse_definition(v) {
            Ok(definition) => definition,
            Err(errors) => {
                self.audit_log(now_ms, caller, "feed.propose_component", &label, "rejected");
                return (
                    "rejected".to_string(),
                    errors
                        .into_iter()
                        .map(|e| GateError::new(&e.code, &e.path, e.message, true))
                        .collect(),
                );
            }
        };
        let duplicate = self.components.iter().any(|c| {
            c.definition.name == definition.name
                && c.definition.version == definition.version
                && (c.status == "approved" || c.status == "proposed")
        });
        if duplicate {
            self.audit_log(now_ms, caller, "feed.propose_component", &label, "rejected");
            return (
                "rejected".to_string(),
                vec![GateError::new(
                    "duplicate_component",
                    "$.name",
                    format!(
                        "component {} v{} is already approved or proposed",
                        definition.name, definition.version
                    ),
                    false,
                )],
            );
        }
        // Re-proposing a previously rejected name+version replaces it.
        self.components.retain(|c| {
            !(c.definition.name == definition.name
                && c.definition.version == definition.version
                && c.status == "rejected")
        });
        self.components.push(StoreComponent {
            definition,
            status: "proposed".to_string(),
            caller: caller.to_string(),
            received_ms: now_ms,
        });
        self.audit_log(now_ms, caller, "feed.propose_component", &label, "proposed");
        ("proposed".to_string(), Vec::new())
    }

    pub fn approve_component(&mut self, name: &str, version: i32, now_ms: i64) -> bool {
        match self.components.iter_mut().find(|c| {
            c.definition.name == name && c.definition.version == version && c.status == "proposed"
        }) {
            Some(component) => {
                component.status = "approved".to_string();
                self.audit_log(
                    now_ms,
                    "user",
                    "feed.approve_component",
                    &format!("{name}@{version}"),
                    "approved",
                );
                true
            }
            None => false,
        }
    }

    /// Reject a proposed component, or disable an approved one
    /// (items using it then publish on fallback text only).
    pub fn reject_component(&mut self, name: &str, version: i32, now_ms: i64) -> bool {
        match self.components.iter_mut().find(|c| {
            c.definition.name == name && c.definition.version == version && c.status != "rejected"
        }) {
            Some(component) => {
                component.status = "rejected".to_string();
                self.audit_log(
                    now_ms,
                    "user",
                    "feed.reject_component",
                    &format!("{name}@{version}"),
                    "rejected",
                );
                true
            }
            None => false,
        }
    }

    pub fn approved_definition(&self, name: &str, version: i32) -> Option<&ComponentDefinition> {
        self.components
            .iter()
            .find(|c| {
                c.definition.name == name
                    && c.definition.version == version
                    && c.status == "approved"
            })
            .map(|c| &c.definition)
    }

    pub fn proposed_components(&self) -> Vec<&StoreComponent> {
        self.components
            .iter()
            .filter(|c| c.status == "proposed")
            .collect()
    }

    pub fn audit_log(&mut self, now_ms: i64, caller: &str, method: &str, id: &str, outcome: &str) {
        self.audit.push(format!(
            "{} {} {} {} {}",
            iso_from_ms(now_ms),
            caller,
            method,
            id,
            outcome
        ));
        if self.audit.len() > AUDIT_CAP {
            let excess = self.audit.len() - AUDIT_CAP;
            self.audit.drain(..excess);
        }
    }

    /// Dry run: full gate, no mutation.
    pub fn validate(
        &self,
        v: &Json,
        now_ms: i64,
        tz: i32,
        mutes: &[String],
        existing_urls: &[String],
    ) -> Outcome {
        self.gate(
            v,
            now_ms,
            tz,
            mutes,
            existing_urls,
            None,
            &GatePolicy::standard(),
        )
        .0
    }

    fn gate(
        &self,
        v: &Json,
        now_ms: i64,
        tz: i32,
        mutes: &[String],
        existing_urls: &[String],
        exclude_id: Option<&str>,
        policy: &GatePolicy,
    ) -> (Outcome, Option<TypedItem>) {
        let item = match parse_item(v, tz) {
            Ok(item) => item,
            Err(errors) => return (Outcome::Reject { errors }, None),
        };
        let g = &self.guideline;
        let mut errors: Vec<GateError> = Vec::new();
        let reject =
            |errors: &mut Vec<GateError>, code: &str, path: &str, msg: String, retryable: bool| {
                errors.push(GateError::new(code, path, msg, retryable));
            };

        if self.paused {
            reject(
                &mut errors,
                "paused",
                "$",
                "publishing is paused by the user".to_string(),
                true,
            );
        }
        if !g.item_types.iter().any(|t| t == &item.item_type) {
            reject(
                &mut errors,
                "item_type_not_allowed",
                "$.$type",
                format!("{} is not in the guideline itemTypes", item.item_type),
                false,
            );
        }
        if item.expires_ms > 0 && item.expires_ms <= item.published_ms {
            reject(
                &mut errors,
                "invalid_expiry",
                "$.expiresAt",
                "expiresAt must be after publishedAt".to_string(),
                true,
            );
        }
        if item.expires_ms > 0 && item.expires_ms <= now_ms {
            reject(
                &mut errors,
                "expired",
                "$.expiresAt",
                "item is already expired".to_string(),
                false,
            );
        }
        if item.is_agent() {
            if item.expires_ms == 0 {
                reject(
                    &mut errors,
                    "missing_expiry",
                    "$.expiresAt",
                    "agent items require expiresAt".to_string(),
                    true,
                );
            }
            // generatedAt is mandatory for agent-generated items;
            // agent-transformed items (e.g. the spec's claim example)
            // may omit it but still need expiresAt above.
            if item.provenance_kind == "agent-generated" && item.generated_ms == 0 {
                reject(
                    &mut errors,
                    "missing_generated_at",
                    "$.generatedAt",
                    "agent-generated items require generatedAt".to_string(),
                    true,
                );
            }
        }
        let needs_citations = item.item_type == "rf:Digest"
            || item.item_type == "rf:Claim"
            || (item.item_type == "rf:Article" && item.provenance_kind == "agent-generated");
        if needs_citations {
            let required = g.min_citations.max(1) as usize;
            if item.evidence_count < required {
                reject(
                    &mut errors,
                    "missing_citation",
                    "$.evidence",
                    format!(
                        "{} requires at least {required} evidence citation(s), got {}",
                        item.item_type, item.evidence_count
                    ),
                    true,
                );
            }
        }

        let live = |si: &StoreItem| {
            (si.status == "published" || si.status == "quarantined")
                && Some(si.item.id.as_str()) != exclude_id
        };
        if self
            .items
            .iter()
            .any(|si| live(si) && si.item.id == item.id)
        {
            reject(
                &mut errors,
                "duplicate",
                "$.id",
                "an item with this id already exists; use feed.update_item".to_string(),
                false,
            );
        }
        if !item.url.is_empty() {
            let canonical = normalize_link(&item.url);
            let dup_stored = self.items.iter().any(|si| {
                live(si) && !si.item.url.is_empty() && normalize_link(&si.item.url) == canonical
            });
            let dup_existing = existing_urls
                .iter()
                .any(|u| !u.is_empty() && normalize_link(u) == canonical);
            if dup_stored || dup_existing {
                reject(
                    &mut errors,
                    "duplicate",
                    "$.url",
                    "canonical URL already exists in the feed".to_string(),
                    false,
                );
            }
        }

        for mute in mutes {
            let mute = mute.trim();
            if mute.is_empty() {
                continue;
            }
            let hit = contains_ci(&item.source_label, mute)
                || contains_ci(&item.container, mute)
                || item
                    .concepts
                    .iter()
                    .any(|(label, _)| contains_ci(label, mute));
            if hit {
                reject(
                    &mut errors,
                    "muted",
                    "$",
                    format!("matches user mute '{mute}'"),
                    false,
                );
                break;
            }
        }
        for excluded in &g.exclude_sources {
            let excluded = excluded.trim();
            if excluded.is_empty() {
                continue;
            }
            let hit = contains_ci(&item.source_label, excluded)
                || contains_ci(&item.container, excluded)
                || contains_ci(&host_of(&item.url), excluded);
            if hit {
                reject(
                    &mut errors,
                    "excluded_source",
                    "$",
                    format!("source is excluded by the guideline ('{excluded}')"),
                    false,
                );
                break;
            }
        }

        // Declarative component use: an approved definition
        // validates the slot data; an unknown/unapproved one may
        // publish only on its fallback text (labelled below).
        let mut component_fallback = false;
        if let Some(component) = &item.component {
            match self.approved_definition(&component.definition, component.version) {
                Some(definition) => {
                    for e in validate_data(definition, &component.data) {
                        let path = e.path.replacen("$.data", "$.component.data", 1);
                        reject(
                            &mut errors,
                            "invalid_component_data",
                            &path,
                            format!("{}: {}", e.code, e.message),
                            true,
                        );
                    }
                }
                None => {
                    if component.fallback_text.trim().is_empty() {
                        reject(
                            &mut errors,
                            "unknown_component",
                            "$.component.definition",
                            format!(
                                "component {} v{} is not approved and the item carries no fallback text",
                                component.definition, component.version
                            ),
                            true,
                        );
                    } else {
                        component_fallback = true;
                    }
                }
            }
        }

        // Quotas over stored published+quarantined items.
        let received_in = |window_ms: i64| {
            self.items
                .iter()
                .filter(|si| {
                    live(si)
                        && !si.caller.starts_with("endpoint:")
                        && si.received_ms > now_ms - window_ms
                })
                .count() as i32
        };
        if policy.enforce_quotas && g.per_hour > 0 && received_in(HOUR_MS) >= g.per_hour {
            reject(
                &mut errors,
                "quota",
                "$",
                format!("hourly quota of {} items reached", g.per_hour),
                true,
            );
        } else if policy.enforce_quotas && g.per_day > 0 && received_in(DAY_MS) >= g.per_day {
            reject(
                &mut errors,
                "quota",
                "$",
                format!("daily quota of {} items reached", g.per_day),
                true,
            );
        }

        if !errors.is_empty() {
            return (Outcome::Reject { errors }, Some(item));
        }

        // Labels (publish labelled/demoted).
        let mut labels: Vec<String> = Vec::new();
        for label in &policy.extra_labels {
            if !labels.contains(label) {
                labels.push(label.clone());
            }
        }
        if component_fallback {
            labels.push("component-fallback".to_string());
        }
        if item.evidence_count == 1
            && ["rf:Digest", "rf:Claim", "rf:Article"].contains(&item.item_type.as_str())
        {
            labels.push("single-source".to_string());
        }
        if g.max_age_hours > 0 && now_ms - item.published_ms > g.max_age_hours as i64 * HOUR_MS {
            labels.push("stale".to_string());
        }
        if item.item_type == "rf:Recommendation" {
            labels.push("opinion/recommendation".to_string());
        }
        if item.is_agent() {
            match item.signature_status().as_str() {
                "" | "unsigned" => labels.push("AI-generated, unsigned".to_string()),
                "revoked" | "expired" => {
                    labels.push(format!("signature {}", item.signature_status()))
                }
                _ => {}
            }
        }
        let advice_haystack = format!(
            "{} {} {} {}",
            item.headline,
            item.abstract_text,
            item.text,
            item.concepts
                .iter()
                .map(|(l, _)| l.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        )
        .to_lowercase();
        if ADVICE_KEYWORDS.iter().any(|k| advice_haystack.contains(k)) {
            labels.push("advice — verify".to_string());
        }

        // Quarantine triggers.
        let mut reasons: Vec<String> = Vec::new();
        for reason in &policy.extra_reasons {
            if !reasons.contains(reason) {
                reasons.push(reason.clone());
            }
        }
        if item.confidence == "low"
            && (item.item_type == "rf:Claim" || item.item_type == "rf:Digest")
        {
            reasons.push("low confidence".to_string());
        }
        let sensitive_haystack = format!(
            "{} {}",
            item.headline,
            item.concepts
                .iter()
                .map(|(l, _)| l.as_str())
                .collect::<Vec<_>>()
                .join(" ")
        )
        .to_lowercase();
        if let Some(kw) = SENSITIVE_KEYWORDS
            .iter()
            .find(|k| keyword_hit(&sensitive_haystack, k))
        {
            reasons.push(format!("sensitive topic: {kw}"));
        }
        let relations = item.evidence_relations();
        if relations.iter().any(|r| r == "supports") && relations.iter().any(|r| r == "contradicts")
        {
            reasons.push("conflicting evidence".to_string());
        }
        if item.published_ms > now_ms + 15 * 60_000 {
            reasons.push("published in the future".to_string());
        }
        // Per-source diversity cap.
        if policy.enforce_quotas && g.max_share_per_source > 0.0 && g.max_share_per_source < 1.0 {
            let day_items: Vec<&StoreItem> = self
                .items
                .iter()
                .filter(|si| {
                    live(si)
                        && !si.caller.starts_with("endpoint:")
                        && si.received_ms > now_ms - DAY_MS
                })
                .collect();
            if day_items.len() >= 10 {
                let same_source = day_items
                    .iter()
                    .filter(|si| {
                        si.item
                            .source_label
                            .eq_ignore_ascii_case(&item.source_label)
                    })
                    .count();
                let share = (same_source + 1) as f64 / (day_items.len() + 1) as f64;
                if share > g.max_share_per_source {
                    reasons.push("source diversity cap".to_string());
                }
            }
        }
        match g.approval_mode.as_str() {
            "queue" => reasons.push("approval queue".to_string()),
            "manual" => reasons.push("manual approval".to_string()),
            _ => {}
        }

        let outcome = if reasons.is_empty() {
            Outcome::Publish { labels }
        } else {
            Outcome::Quarantine { reasons, labels }
        };
        (outcome, Some(item))
    }

    /// Gate + store unless rejected. Returns the outcome and the
    /// stored item id (empty on reject).
    pub fn publish(
        &mut self,
        v: &Json,
        now_ms: i64,
        tz: i32,
        caller: &str,
        mutes: &[String],
        existing_urls: &[String],
    ) -> (Outcome, String) {
        self.publish_with_policy(
            v,
            now_ms,
            tz,
            caller,
            mutes,
            existing_urls,
            &GatePolicy::standard(),
        )
    }

    pub fn publish_with_policy(
        &mut self,
        v: &Json,
        now_ms: i64,
        tz: i32,
        caller: &str,
        mutes: &[String],
        existing_urls: &[String],
        policy: &GatePolicy,
    ) -> (Outcome, String) {
        let (outcome, item) = self.gate(v, now_ms, tz, mutes, existing_urls, None, policy);
        let status = outcome.status_str();
        match item {
            Some(item) if status != "rejected" => {
                let id = item.id.clone();
                self.items.push(StoreItem {
                    item,
                    status: status.to_string(),
                    labels: outcome.labels().to_vec(),
                    reasons: outcome.reasons().to_vec(),
                    received_ms: now_ms,
                    caller: caller.to_string(),
                });
                self.audit_log(now_ms, caller, "feed.publish_item", &id, status);
                (outcome, id)
            }
            other => {
                let id = other.map(|i| i.id).unwrap_or_default();
                self.audit_log(now_ms, caller, "feed.publish_item", &id, status);
                (outcome, String::new())
            }
        }
    }

    /// Replace the stored item with the same id (supersede). The old
    /// item is kept untouched when the gate rejects the new version.
    pub fn update(
        &mut self,
        id: &str,
        v: &Json,
        now_ms: i64,
        tz: i32,
        caller: &str,
        mutes: &[String],
        existing_urls: &[String],
    ) -> (Outcome, String) {
        self.update_with_policy(
            id,
            v,
            now_ms,
            tz,
            caller,
            mutes,
            existing_urls,
            &GatePolicy::standard(),
        )
    }

    pub fn update_with_policy(
        &mut self,
        id: &str,
        v: &Json,
        now_ms: i64,
        tz: i32,
        caller: &str,
        mutes: &[String],
        existing_urls: &[String],
        policy: &GatePolicy,
    ) -> (Outcome, String) {
        if !self.items.iter().any(|si| si.item.id == id) {
            let outcome = Outcome::Reject {
                errors: vec![GateError::new(
                    "unknown_id",
                    "$.id",
                    format!("no stored item with id '{id}'"),
                    false,
                )],
            };
            self.audit_log(now_ms, caller, "feed.update_item", id, "rejected");
            return (outcome, String::new());
        }
        if let Some(body_id) = get_str(v, "id") {
            if body_id != id {
                let outcome = Outcome::Reject {
                    errors: vec![GateError::new(
                        "id_mismatch",
                        "$.id",
                        format!("item id '{body_id}' does not match update id '{id}'"),
                        false,
                    )],
                };
                self.audit_log(now_ms, caller, "feed.update_item", id, "rejected");
                return (outcome, String::new());
            }
        }
        let (outcome, item) = self.gate(v, now_ms, tz, mutes, existing_urls, Some(id), policy);
        let status = outcome.status_str();
        match item {
            Some(item) if status != "rejected" => {
                if let Some(slot) = self.items.iter_mut().find(|si| si.item.id == id) {
                    *slot = StoreItem {
                        item,
                        status: status.to_string(),
                        labels: outcome.labels().to_vec(),
                        reasons: outcome.reasons().to_vec(),
                        received_ms: now_ms,
                        caller: caller.to_string(),
                    };
                }
                self.audit_log(now_ms, caller, "feed.update_item", id, status);
                (outcome, id.to_string())
            }
            _ => {
                self.audit_log(now_ms, caller, "feed.update_item", id, status);
                (outcome, String::new())
            }
        }
    }

    pub fn retract(&mut self, id: &str, caller: &str, now_ms: i64) -> bool {
        match self.items.iter_mut().find(|si| si.item.id == id) {
            Some(si) => {
                si.status = "retracted".to_string();
                self.audit_log(now_ms, caller, "feed.retract_item", id, "retracted");
                true
            }
            None => false,
        }
    }

    pub fn approve(&mut self, id: &str, now_ms: i64) -> bool {
        match self
            .items
            .iter_mut()
            .find(|si| si.item.id == id && si.status == "quarantined")
        {
            Some(si) => {
                si.status = "published".to_string();
                self.audit_log(now_ms, "user", "feed.approve_item", id, "published");
                true
            }
            None => false,
        }
    }

    pub fn reject_quarantined(&mut self, id: &str, now_ms: i64) -> bool {
        let before = self.items.len();
        self.items
            .retain(|si| !(si.item.id == id && si.status == "quarantined"));
        if self.items.len() != before {
            self.audit_log(now_ms, "user", "feed.reject_item", id, "rejected");
            true
        } else {
            false
        }
    }

    pub fn published_items(&self, now_ms: i64) -> Vec<&StoreItem> {
        self.items
            .iter()
            .filter(|si| {
                si.status == "published" && (si.item.expires_ms == 0 || si.item.expires_ms > now_ms)
            })
            .collect()
    }

    pub fn quarantined_items(&self) -> Vec<&StoreItem> {
        self.items
            .iter()
            .filter(|si| si.status == "quarantined")
            .collect()
    }

    /// Why-shown record: ranking reasons, labels, provenance,
    /// category, evidence and the approval outcome.
    pub fn why_shown(&self, id: &str) -> Vec<String> {
        let si = match self.items.iter().find(|si| si.item.id == id) {
            Some(si) => si,
            None => return Vec::new(),
        };
        let item = &si.item;
        let mut out: Vec<String> = Vec::new();
        out.extend(item.reasons.iter().cloned());
        for reason in &si.reasons {
            if !out.contains(reason) {
                out.push(reason.clone());
            }
        }
        for label in &si.labels {
            out.push(format!("label: {label}"));
        }
        if item.is_agent() {
            out.push(format!(
                "AI-generated by {} under guideline v{}",
                item.agent_id, item.guideline_version
            ));
        } else {
            out.push(format!("source item from {}", item.source_label));
        }
        if !item.category.is_empty() {
            out.push(format!("category: {}", item.category));
        }
        if item.evidence_count > 0 || !item.confidence.is_empty() {
            out.push(format!(
                "evidence: {} citation(s), {} primary, confidence {}",
                item.evidence_count,
                item.primary_evidence_count,
                if item.confidence.is_empty() {
                    "unspecified"
                } else {
                    &item.confidence
                }
            ));
        }
        if let Some(component) = &item.component {
            if self
                .approved_definition(&component.definition, component.version)
                .is_some()
            {
                out.push(format!(
                    "component: {} v{} (approved definition)",
                    component.definition, component.version
                ));
            } else {
                out.push(format!(
                    "component: {} v{} (not approved; fallback text shown)",
                    component.definition, component.version
                ));
            }
        }
        out.push(format!("status: {}", si.status));
        out
    }

    /// Search stored items plus the caller's source-item index
    /// (id, url, headline) for dedupe before publishing.
    pub fn search_existing(&self, query: &str, existing: &[(String, String, String)]) -> Json {
        let q = query.trim().to_lowercase();
        let matches = |id: &str, url: &str, headline: &str| {
            q.is_empty()
                || id.to_lowercase().contains(&q)
                || url.to_lowercase().contains(&q)
                || headline.to_lowercase().contains(&q)
        };
        let mut out: Vec<Json> = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        for si in &self.items {
            if matches(&si.item.id, &si.item.url, &si.item.headline) {
                seen.push(si.item.id.clone());
                out.push(obj(vec![
                    ("id", s(&si.item.id)),
                    ("url", s(&si.item.url)),
                    ("headline", s(&si.item.headline)),
                    ("status", s(&si.status)),
                ]));
            }
        }
        for (id, url, headline) in existing {
            if seen.contains(id) {
                continue;
            }
            if matches(id, url, headline) {
                out.push(obj(vec![
                    ("id", s(id)),
                    ("url", s(url)),
                    ("headline", s(headline)),
                    ("status", s("existing")),
                ]));
            }
        }
        out.truncate(50);
        Json::Arr(out)
    }
}

// ---------------------------------------------------------------- bundle + skeleton

fn parse_skeleton(v: &Json) -> Vec<(String, f64, Vec<String>)> {
    let mut out = Vec::new();
    if let Some(entries) = v.get("entries").and_then(|e| e.as_list()) {
        for entry in entries {
            let id = match entry.get("item") {
                Some(Json::Str(id)) => id.clone(),
                Some(other) => get_str(other, "id").unwrap_or("").to_string(),
                None => get_str(entry, "id").unwrap_or("").to_string(),
            };
            if id.is_empty() {
                continue;
            }
            let score = get_num(entry, "score").unwrap_or(0.0);
            let reasons = get_str_list(entry, "reasons").unwrap_or_default();
            out.push((id, score, reasons));
        }
    }
    out
}

impl AgentStore {
    /// Import a `.rf.json` bundle: `{"@graph":[...]}`, a bare array,
    /// or a single item object. `rf:FeedWindow` entries set the
    /// skeleton; an `rf:Guideline` entry is never auto-applied
    /// (only the user changes the guideline) and is reported via
    /// `"guidelineIgnored": true`.
    pub fn import_bundle(
        &mut self,
        v: &Json,
        now_ms: i64,
        tz: i32,
        caller: &str,
        mutes: &[String],
        existing_urls: &[String],
    ) -> Json {
        let entries: Vec<Json> = match v {
            Json::Arr(list) => list.clone(),
            Json::Obj(_) => {
                if let Some(graph) = v.get("@graph").and_then(|g| g.as_list()) {
                    graph.clone()
                } else if let Some(items) = v.get("items").and_then(|g| g.as_list()) {
                    items.clone()
                } else {
                    vec![v.clone()]
                }
            }
            _ => vec![v.clone()],
        };
        let (mut published, mut quarantined, mut rejected, mut skeleton_entries) =
            (0i32, 0i32, 0i32, 0i32);
        let mut components_proposed = 0i32;
        let mut guideline_ignored = false;
        let mut results: Vec<Json> = Vec::new();
        for entry in &entries {
            match get_str(entry, "$type") {
                Some("rf:FeedWindow") => {
                    let parsed = parse_skeleton(entry);
                    skeleton_entries += parsed.len() as i32;
                    let window_id = get_str(entry, "id").unwrap_or("").to_string();
                    self.skeleton = parsed;
                    self.audit_log(
                        now_ms,
                        caller,
                        "feed.publish_skeleton",
                        &window_id,
                        "skeleton",
                    );
                    results.push(obj(vec![("id", s(&window_id)), ("status", s("skeleton"))]));
                }
                Some("rf:Guideline") => {
                    guideline_ignored = true;
                    results.push(obj(vec![
                        ("id", s(get_str(entry, "id").unwrap_or(""))),
                        ("status", s("ignored")),
                    ]));
                }
                Some("rf:ComponentDefinition") => {
                    // Definitions are proposed for user approval,
                    // never auto-approved by a bundle import.
                    let (status, errors) = self.propose_component(entry, caller, now_ms);
                    if status == "proposed" {
                        components_proposed += 1;
                    } else {
                        rejected += 1;
                    }
                    let name = get_str(entry, "name").unwrap_or("");
                    let version = get_num(entry, "version").unwrap_or(0.0) as i32;
                    let id = get_str(entry, "id")
                        .map(|id| id.to_string())
                        .unwrap_or_else(|| format!("{name}@{version}"));
                    results.push(obj(vec![
                        ("id", s(&id)),
                        ("name", s(name)),
                        ("version", Json::Num(version as f64)),
                        ("status", s(&status)),
                        (
                            "errors",
                            Json::Arr(errors.iter().map(|e| e.to_json()).collect()),
                        ),
                    ]));
                }
                _ => {
                    let (outcome, id) =
                        self.publish(entry, now_ms, tz, caller, mutes, existing_urls);
                    let status = outcome.status_str();
                    match status {
                        "published" => published += 1,
                        "quarantined" => quarantined += 1,
                        _ => rejected += 1,
                    }
                    let result_id = if id.is_empty() {
                        get_str(entry, "id").unwrap_or("").to_string()
                    } else {
                        id
                    };
                    let mut result = match outcome.to_json() {
                        Json::Obj(m) => m,
                        _ => BTreeMap::new(),
                    };
                    result.insert("id".to_string(), s(&result_id));
                    results.push(Json::Obj(result));
                }
            }
        }
        obj(vec![
            ("published", Json::Num(published as f64)),
            ("quarantined", Json::Num(quarantined as f64)),
            ("rejected", Json::Num(rejected as f64)),
            ("skeleton", Json::Num(skeleton_entries as f64)),
            ("componentsProposed", Json::Num(components_proposed as f64)),
            ("guidelineIgnored", Json::Bool(guideline_ignored)),
            ("results", Json::Arr(results)),
        ])
    }

    // ------------------------------------------------------------ persistence

    pub fn to_json(&self) -> Json {
        let items: Vec<Json> = self
            .items
            .iter()
            .map(|si| {
                obj(vec![
                    ("item", si.item.raw.clone()),
                    ("status", s(&si.status)),
                    ("labels", arr_strs(&si.labels)),
                    ("reasons", arr_strs(&si.reasons)),
                    ("receivedMs", Json::Num(si.received_ms as f64)),
                    ("caller", s(&si.caller)),
                ])
            })
            .collect();
        let skeleton: Vec<Json> = self
            .skeleton
            .iter()
            .map(|(id, score, reasons)| {
                obj(vec![
                    ("item", s(id)),
                    ("score", Json::Num(*score)),
                    ("reasons", arr_strs(reasons)),
                ])
            })
            .collect();
        let components: Vec<Json> = self
            .components
            .iter()
            .map(|c| {
                obj(vec![
                    ("definition", c.definition.raw.clone()),
                    ("status", s(&c.status)),
                    ("caller", s(&c.caller)),
                    ("receivedMs", Json::Num(c.received_ms as f64)),
                ])
            })
            .collect();
        obj(vec![
            ("version", Json::Num(1.0)),
            ("guideline", self.guideline.to_json()),
            ("paused", Json::Bool(self.paused)),
            ("audit", arr_strs(&self.audit)),
            ("skeleton", Json::Arr(skeleton)),
            ("items", Json::Arr(items)),
            ("components", Json::Arr(components)),
        ])
    }

    /// Restore a store written by `to_json`. Items whose raw form no
    /// longer passes stage-1 validation are skipped, not fatal.
    pub fn from_json(v: &Json, tz: i32) -> Option<Self> {
        v.as_map()?;
        let guideline = v
            .get("guideline")
            .and_then(Guideline::from_json)
            .unwrap_or_else(|| Guideline::default_guideline(Vec::new()));
        let mut store = AgentStore::new(guideline);
        // Component registry: restore what was persisted (invalid
        // entries skipped), then seed any missing builtins so old
        // stores without a components key upgrade in place.
        if let Some(entries) = v.get("components").and_then(|c| c.as_list()) {
            store.components.clear();
            for entry in entries {
                let raw = match entry.get("definition") {
                    Some(raw) => raw,
                    None => continue,
                };
                let definition = match parse_definition(raw) {
                    Ok(definition) => definition,
                    Err(_) => continue,
                };
                let status = get_str(entry, "status").unwrap_or("");
                if !["approved", "proposed", "rejected"].contains(&status) {
                    continue;
                }
                if store.components.iter().any(|c| {
                    c.definition.name == definition.name
                        && c.definition.version == definition.version
                }) {
                    continue;
                }
                store.components.push(StoreComponent {
                    definition,
                    status: status.to_string(),
                    caller: get_str(entry, "caller").unwrap_or("").to_string(),
                    received_ms: get_num(entry, "receivedMs").unwrap_or(0.0) as i64,
                });
            }
            store.seed_builtin_components();
        }
        store.paused = get_bool(v, "paused").unwrap_or(false);
        if let Some(audit) = get_str_list(v, "audit") {
            store.audit = audit;
            if store.audit.len() > AUDIT_CAP {
                let excess = store.audit.len() - AUDIT_CAP;
                store.audit.drain(..excess);
            }
        }
        if let Some(entries) = v.get("skeleton").and_then(|e| e.as_list()) {
            for entry in entries {
                if let Some(id) = get_str(entry, "item") {
                    if !id.is_empty() {
                        store.skeleton.push((
                            id.to_string(),
                            get_num(entry, "score").unwrap_or(0.0),
                            get_str_list(entry, "reasons").unwrap_or_default(),
                        ));
                    }
                }
            }
        }
        if let Some(items) = v.get("items").and_then(|e| e.as_list()) {
            for entry in items {
                let raw = match entry.get("item") {
                    Some(raw) => raw,
                    None => continue,
                };
                let item = match parse_item(raw, tz) {
                    Ok(item) => item,
                    Err(_) => continue,
                };
                let status = get_str(entry, "status").unwrap_or("published");
                if !["published", "quarantined", "retracted"].contains(&status) {
                    continue;
                }
                store.items.push(StoreItem {
                    item,
                    status: status.to_string(),
                    labels: get_str_list(entry, "labels").unwrap_or_default(),
                    reasons: get_str_list(entry, "reasons").unwrap_or_default(),
                    received_ms: get_num(entry, "receivedMs").unwrap_or(0.0) as i64,
                    caller: get_str(entry, "caller").unwrap_or("").to_string(),
                });
            }
        }
        Some(store)
    }
}

// ---------------------------------------------------------------- dispatch (MCP-shaped)

fn rpc_result(id: Json, structured: Json, is_error: bool) -> Json {
    obj(vec![
        ("jsonrpc", s("2.0")),
        ("id", id),
        (
            "result",
            obj(vec![
                ("structuredContent", structured),
                ("isError", Json::Bool(is_error)),
            ]),
        ),
    ])
}

fn rpc_error(id: Json, code: i32, message: &str) -> Json {
    obj(vec![
        ("jsonrpc", s("2.0")),
        ("id", id),
        (
            "error",
            obj(vec![
                ("code", Json::Num(code as f64)),
                ("message", s(message)),
            ]),
        ),
    ])
}

fn outcome_json(outcome: &Outcome, id: &str) -> Json {
    let mut map = match outcome.to_json() {
        Json::Obj(m) => m,
        _ => BTreeMap::new(),
    };
    map.insert("id".to_string(), s(id));
    Json::Obj(map)
}

impl AgentStore {
    /// Approved + proposed components for agents/review UI. The
    /// full definition raw is included for approved components.
    fn components_json(&self) -> Json {
        let components: Vec<Json> = self
            .components
            .iter()
            .filter(|c| c.status == "approved" || c.status == "proposed")
            .map(|c| {
                let def = &c.definition;
                let slots: Vec<Json> = def
                    .slots
                    .iter()
                    .map(|slot| {
                        obj(vec![
                            ("name", s(&slot.name)),
                            ("type", s(&slot.kind)),
                            ("required", Json::Bool(slot.required)),
                        ])
                    })
                    .collect();
                let mut pairs: Vec<(&str, Json)> = vec![
                    ("name", s(&def.name)),
                    ("version", Json::Num(def.version as f64)),
                    ("title", s(&def.title)),
                    ("description", s(&def.description)),
                    ("status", s(&c.status)),
                    ("labels", arr_strs(&def.labels)),
                    ("slots", Json::Arr(slots)),
                    ("sample", def.sample.clone()),
                    ("caller", s(&c.caller)),
                ];
                if c.status == "approved" {
                    pairs.push(("definition", def.raw.clone()));
                }
                obj(pairs)
            })
            .collect();
        Json::Arr(components)
    }

    fn capabilities_json(&self) -> Json {
        let approved: Vec<&StoreComponent> = self
            .components
            .iter()
            .filter(|c| c.status == "approved")
            .collect();
        obj(vec![
            (
                "primitives",
                Json::Arr(PRIMITIVES.iter().map(|p| s(p)).collect()),
            ),
            ("maxDepth", Json::Num(6.0)),
            ("maxNodes", Json::Num(64.0)),
            ("maxChildren", Json::Num(16.0)),
            ("maxSlots", Json::Num(24.0)),
            (
                "slotTypes",
                Json::Arr(
                    ["string", "number", "boolean", "series", "checklist", "url"]
                        .iter()
                        .map(|t| s(t))
                        .collect(),
                ),
            ),
            ("actions", Json::Arr(ACTIONS.iter().map(|a| s(a)).collect())),
            (
                "approvedComponents",
                Json::Arr(
                    approved
                        .iter()
                        .map(|c| {
                            obj(vec![
                                ("name", s(&c.definition.name)),
                                ("version", Json::Num(c.definition.version as f64)),
                                ("title", s(&c.definition.title)),
                            ])
                        })
                        .collect(),
                ),
            ),
            (
                "approvedComponentNames",
                Json::Arr(approved.iter().map(|c| s(&c.definition.name)).collect()),
            ),
        ])
    }

    fn describe_json(&self) -> Json {
        let tool = |name: &str, description: &str| {
            obj(vec![("name", s(name)), ("description", s(description))])
        };
        let resource = |uri: &str, name: &str, description: &str| {
            obj(vec![
                ("uri", s(uri)),
                ("name", s(name)),
                ("description", s(description)),
            ])
        };
        obj(vec![
            ("name", s("rustyfeed")),
            ("catalogId", s(CATALOG_ID)),
            ("schemaVersion", Json::Num(SCHEMA_VERSION as f64)),
            ("paused", Json::Bool(self.paused)),
            (
                "guideline",
                obj(vec![
                    ("id", s(&self.guideline.id)),
                    ("version", Json::Num(self.guideline.version as f64)),
                    ("hash", s(&self.guideline.hash)),
                    ("approvalMode", s(&self.guideline.approval_mode)),
                ]),
            ),
            (
                "tools",
                Json::Arr(vec![
                    tool("feed.validate_item", "Dry-run the publish gate on one rf: item (params.item); returns published|quarantined|rejected with structured errors."),
                    tool("feed.publish_item", "Publish one rf: item through the gate (params.item)."),
                    tool("feed.update_item", "Supersede a stored item (params.id + params.item)."),
                    tool("feed.retract_item", "Retract a stored item by id (params.id)."),
                    tool("feed.search_existing", "Search stored and source items before publishing to avoid duplicates (params.query)."),
                    tool("feed.publish_skeleton", "Publish a FeedWindow skeleton: ordered item refs with scores and reasons (params.skeleton)."),
                    tool("feed.propose_component", "Propose a declarative rf:ComponentDefinition built from primitives (params.definition); always proposed for user approval, never auto-approved."),
                    tool("feed.list_components", "List approved and proposed components with slots and labels; approved entries carry the full definition."),
                ]),
            ),
            ("capabilities", self.capabilities_json()),
            (
                "resources",
                Json::Arr(vec![
                    resource("guideline://current", "Current guideline", "The versioned guideline the agent works under."),
                    resource("schema://feed-item/v1", "Feed item schema summary", "Stage-1 shape contract for rf: items."),
                    resource("catalog://feed/v1", "Feed catalog", "Allowed item types, actions and vocabularies."),
                    resource("preferences://current", "User preferences", "Followed topics, mutes and approval mode."),
                    resource("components://registry", "Component registry", "Approved and proposed declarative components with slots and labels."),
                    resource("capabilities://renderer", "Renderer capabilities", "Primitive set, composition limits, actions and approved component names."),
                ]),
            ),
            (
                "prompts",
                Json::Arr(vec![obj(vec![
                    ("name", s("build_feed")),
                    ("description", s("Guideline instructions plus the item contract for building the feed.")),
                ])]),
            ),
        ])
    }

    fn contract_summary(&self) -> String {
        format!(
            "Contract: emit typed items with $type one of [{}]; required fields \
             $type, id, schemaVersion={SCHEMA_VERSION}, catalogId={CATALOG_ID}, \
             headline (1..300 chars, plain text, no HTML), publishedAt, provenance. \
             URLs must be https. Agent-generated/transformed items require \
             provenance.agentId, provenance.guideline {{id: {}, version: {}, \
             hash: {}}}, nonempty provenance.derivedFrom, generatedAt and \
             expiresAt. rf:Digest, rf:Claim and agent-generated rf:Article need \
             at least {} evidence citation(s) with url, relation \
             supports|contradicts|context and retrievedAt; prefer primary \
             sources. Actions must come from [{}]. Unknown fields are rejected \
             (underscore-prefixed extensions are preserved). Call \
             feed.search_existing before publishing, feed.validate_item to \
             dry-run, then feed.publish_item; fix structured errors \
             (code/path/message/retryable) instead of retrying blindly. \
             Quotas: {}/hour, {}/day, max share per source {}. Approval mode: {}. \
             Components: items may carry component {{definition, version, data, \
             fallback {{headline, text}}}} referencing an approved declarative \
             component (feed.list_components); unknown/unapproved components \
             publish only on fallback text. New components are pure data composed \
             from primitives [{}] (slots + template + mandatory fallback, depth \
             <=6, nodes <=64, no expressions or scripts) and are proposed with \
             feed.propose_component for user approval, never auto-approved.",
            ITEM_TYPES.join(", "),
            self.guideline.id,
            self.guideline.version,
            self.guideline.hash,
            self.guideline.min_citations.max(1),
            ACTIONS.join(", "),
            self.guideline.per_hour,
            self.guideline.per_day,
            self.guideline.max_share_per_source,
            self.guideline.approval_mode,
            PRIMITIVES.join(", "),
        )
    }

    /// MCP-shaped JSON-RPC 2.0 dispatch. Caller identity comes from
    /// the `caller` argument (transport), never from the body.
    #[allow(clippy::too_many_arguments)]
    pub fn dispatch(
        &mut self,
        request: &Json,
        now_ms: i64,
        tz: i32,
        caller: &str,
        mutes: &[String],
        existing_urls: &[String],
        existing: &[(String, String, String)],
    ) -> Json {
        let id = request.get("id").cloned().unwrap_or(Json::Null);
        let method = get_str(request, "method").unwrap_or("");
        let empty = obj(vec![]);
        let params = request.get("params").unwrap_or(&empty);
        match method {
            "agent.describe" => rpc_result(id, self.describe_json(), false),
            "feed.validate_item" => match params.get("item") {
                Some(item) => {
                    let outcome = self.validate(item, now_ms, tz, mutes, existing_urls);
                    let is_error = outcome.status_str() == "rejected";
                    let item_id = get_str(item, "id").unwrap_or("");
                    rpc_result(id, outcome_json(&outcome, item_id), is_error)
                }
                None => rpc_error(id, -32602, "params.item is required"),
            },
            "feed.publish_item" => match params.get("item") {
                Some(item) => {
                    let (outcome, stored_id) =
                        self.publish(item, now_ms, tz, caller, mutes, existing_urls);
                    let is_error = outcome.status_str() == "rejected";
                    let item_id = if stored_id.is_empty() {
                        get_str(item, "id").unwrap_or("").to_string()
                    } else {
                        stored_id
                    };
                    rpc_result(id, outcome_json(&outcome, &item_id), is_error)
                }
                None => rpc_error(id, -32602, "params.item is required"),
            },
            "feed.update_item" => {
                let item_id = get_str(params, "id").unwrap_or("");
                match (item_id.is_empty(), params.get("item")) {
                    (false, Some(item)) => {
                        let (outcome, _) =
                            self.update(item_id, item, now_ms, tz, caller, mutes, existing_urls);
                        let is_error = outcome.status_str() == "rejected";
                        rpc_result(id, outcome_json(&outcome, item_id), is_error)
                    }
                    _ => rpc_error(id, -32602, "params.id and params.item are required"),
                }
            }
            "feed.retract_item" => {
                let item_id = get_str(params, "id").unwrap_or("");
                if item_id.is_empty() {
                    rpc_error(id, -32602, "params.id is required")
                } else {
                    let retracted = self.retract(item_id, caller, now_ms);
                    rpc_result(
                        id,
                        obj(vec![
                            ("id", s(item_id)),
                            ("retracted", Json::Bool(retracted)),
                            ("status", s(if retracted { "retracted" } else { "unknown" })),
                        ]),
                        !retracted,
                    )
                }
            }
            "feed.search_existing" => {
                let query = get_str(params, "query").unwrap_or("");
                rpc_result(
                    id,
                    obj(vec![("results", self.search_existing(query, existing))]),
                    false,
                )
            }
            "feed.publish_skeleton" => match params.get("skeleton") {
                Some(skeleton) => {
                    let parsed = parse_skeleton(skeleton);
                    let count = parsed.len();
                    self.skeleton = parsed;
                    let window_id = get_str(skeleton, "id").unwrap_or("");
                    self.audit_log(
                        now_ms,
                        caller,
                        "feed.publish_skeleton",
                        window_id,
                        "skeleton",
                    );
                    rpc_result(
                        id,
                        obj(vec![
                            ("id", s(window_id)),
                            ("status", s("skeleton")),
                            ("entries", Json::Num(count as f64)),
                        ]),
                        false,
                    )
                }
                None => rpc_error(id, -32602, "params.skeleton is required"),
            },
            "feed.propose_component" => match params.get("definition") {
                Some(definition) => {
                    let name = get_str(definition, "name").unwrap_or("").to_string();
                    let version = get_num(definition, "version").unwrap_or(0.0) as i32;
                    let (status, errors) = self.propose_component(definition, caller, now_ms);
                    let is_error = status == "rejected";
                    rpc_result(
                        id,
                        obj(vec![
                            ("name", s(&name)),
                            ("version", Json::Num(version as f64)),
                            ("status", s(&status)),
                            (
                                "errors",
                                Json::Arr(errors.iter().map(|e| e.to_json()).collect()),
                            ),
                        ]),
                        is_error,
                    )
                }
                None => rpc_error(id, -32602, "params.definition is required"),
            },
            "feed.list_components" => {
                rpc_result(id, obj(vec![("components", self.components_json())]), false)
            }
            "resources/read" => {
                let uri = get_str(params, "uri").unwrap_or("");
                let content = match uri {
                    "guideline://current" => Some(self.guideline.to_json()),
                    "schema://feed-item/v1" => Some(obj(vec![
                        ("schemaVersion", Json::Num(SCHEMA_VERSION as f64)),
                        ("catalogId", s(CATALOG_ID)),
                        (
                            "required",
                            arr_strs(&[
                                "$type".into(),
                                "id".into(),
                                "schemaVersion".into(),
                                "catalogId".into(),
                                "headline".into(),
                                "publishedAt".into(),
                                "provenance".into(),
                            ]),
                        ),
                        (
                            "itemTypes",
                            Json::Arr(ITEM_TYPES.iter().map(|t| s(t)).collect()),
                        ),
                        ("actions", Json::Arr(ACTIONS.iter().map(|a| s(a)).collect())),
                        (
                            "description",
                            s("Stage-1 shape contract: closed $type/action enums, headline 1..300 chars, abstract <=1000, text <=20000, plain text only (no HTML), https URLs only, concepts <=32, evidence <=16 with url+relation+retrievedAt, agent provenance requires agentId+guideline{id,version,hash}+derivedFrom. Unknown top-level fields rejected unless underscore-prefixed."),
                        ),
                    ])),
                    "catalog://feed/v1" => Some(obj(vec![
                        ("catalogId", s(CATALOG_ID)),
                        ("schemaVersion", Json::Num(SCHEMA_VERSION as f64)),
                        (
                            "itemTypes",
                            Json::Arr(ITEM_TYPES.iter().map(|t| s(t)).collect()),
                        ),
                        ("actions", Json::Arr(ACTIONS.iter().map(|a| s(a)).collect())),
                        (
                            "categories",
                            Json::Arr(RANKING_CATEGORIES.iter().map(|c| s(c)).collect()),
                        ),
                        (
                            "conceptSchemes",
                            Json::Arr(CONCEPT_SCHEMES.iter().map(|c| s(c)).collect()),
                        ),
                        (
                            "evidenceRelations",
                            Json::Arr(EVIDENCE_RELATIONS.iter().map(|r| s(r)).collect()),
                        ),
                        (
                            "provenanceKinds",
                            Json::Arr(PROVENANCE_KINDS.iter().map(|k| s(k)).collect()),
                        ),
                    ])),
                    "preferences://current" => Some(obj(vec![
                        ("topics", arr_strs(&self.guideline.topics)),
                        ("mutes", arr_strs(mutes)),
                        ("excludeSources", arr_strs(&self.guideline.exclude_sources)),
                        (
                            "approval",
                            obj(vec![("mode", s(&self.guideline.approval_mode))]),
                        ),
                        ("paused", Json::Bool(self.paused)),
                        (
                            "ranking",
                            obj(vec![
                                (
                                    "mikroblogOverNews",
                                    Json::Bool(self.guideline.mikroblog_over_news),
                                ),
                                (
                                    "followedTagsFirst",
                                    Json::Bool(self.guideline.followed_tags_first),
                                ),
                            ]),
                        ),
                    ])),
                    "components://registry" => Some(obj(vec![
                        ("components", self.components_json()),
                    ])),
                    "capabilities://renderer" => Some(self.capabilities_json()),
                    _ => None,
                };
                match content {
                    Some(content) => {
                        let text = stringify(&content);
                        rpc_result(
                            id,
                            obj(vec![
                                ("uri", s(uri)),
                                ("content", content),
                                (
                                    "contents",
                                    Json::Arr(vec![obj(vec![
                                        ("uri", s(uri)),
                                        ("mimeType", s("application/json")),
                                        ("text", s(&text)),
                                    ])]),
                                ),
                            ]),
                            false,
                        )
                    }
                    None => rpc_error(id, -32602, &format!("unknown resource uri '{uri}'")),
                }
            }
            "prompts/get" => {
                let name = get_str(params, "name").unwrap_or("");
                if name != "build_feed" {
                    rpc_error(id, -32602, &format!("unknown prompt '{name}'"))
                } else {
                    let text = format!(
                        "{}\n\n{}",
                        self.guideline.instructions,
                        self.contract_summary()
                    );
                    rpc_result(
                        id,
                        obj(vec![
                            ("name", s("build_feed")),
                            (
                                "description",
                                s("Guideline instructions plus the item contract."),
                            ),
                            ("instructions", s(&self.guideline.instructions)),
                            (
                                "messages",
                                Json::Arr(vec![obj(vec![
                                    ("role", s("user")),
                                    (
                                        "content",
                                        obj(vec![("type", s("text")), ("text", s(&text))]),
                                    ),
                                ])]),
                            ),
                        ]),
                        false,
                    )
                }
            }
            _ => rpc_error(id, -32601, &format!("unknown method '{method}'")),
        }
    }
}

// ---------------------------------------------------------------- source adapter

fn plain_text(text: &str, max_chars: usize) -> String {
    // Break up anything that would read as HTML markup.
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        out.push(c);
        if c == '<' {
            if let Some(next) = chars.peek() {
                if next.is_ascii_alphabetic() || *next == '/' {
                    out.push(' ');
                }
            }
        }
    }
    truncate_chars(out.trim(), max_chars)
}

fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Adapter: a fetched source item as an rf: item JSON object.
/// Mikroblog -> rf:Post, News/Reddit/Custom -> rf:Article;
/// provenance kind "source". The result passes `parse_item`.
pub fn source_item_to_typed(item: &FeedItem, fetched_ms: i64) -> Json {
    let (item_type, category) = match item.category {
        Category::Mikroblog => ("rf:Post", "mikroblog"),
        Category::News => ("rf:Article", "news"),
        Category::Reddit => ("rf:Article", "reddit"),
        Category::Custom => ("rf:Article", "custom"),
    };
    let published_ms = if item.published_millis > 0 {
        item.published_millis
    } else {
        fetched_ms
    };
    let id = if !item.id.trim().is_empty() {
        truncate_chars(item.id.trim(), 512)
    } else if !item.link.trim().is_empty() {
        truncate_chars(&normalize_link(&item.link), 512)
    } else {
        format!(
            "urn:rf:item:{:016x}",
            fnv1a(&format!(
                "{}\n{}\n{}",
                item.source, item.title, published_ms
            ))
        )
    };
    let headline = {
        let h = plain_text(&item.title, 300);
        if h.is_empty() {
            "Untitled".to_string()
        } else {
            h
        }
    };
    let mut pairs: Vec<(&str, Json)> = vec![
        ("$type", s(item_type)),
        ("id", s(&id)),
        ("schemaVersion", Json::Num(SCHEMA_VERSION as f64)),
        ("catalogId", s(CATALOG_ID)),
        ("headline", s(&headline)),
    ];
    let abstract_text = plain_text(&item.summary, 1000);
    if !abstract_text.is_empty() {
        pairs.push(("abstract", s(&abstract_text)));
    }
    let link = item.link.trim();
    let has_url = link.starts_with("https://") && !host_of(link).is_empty();
    if has_url {
        pairs.push(("url", s(&truncate_chars(link, 2048))));
    }
    let service = if has_url {
        host_of(link)
    } else if !item.source.trim().is_empty() {
        truncate_chars(item.source.trim(), 100)
    } else {
        category.to_string()
    };
    if !item.author.trim().is_empty() {
        pairs.push((
            "attributedTo",
            obj(vec![
                ("$type", s("rf:Account")),
                ("name", s(&truncate_chars(item.author.trim(), 200))),
                ("service", s(&truncate_chars(&service, 100))),
            ]),
        ));
    }
    if !item.source.trim().is_empty() {
        pairs.push((
            "container",
            obj(vec![
                ("$type", s("rf:Container")),
                ("name", s(&truncate_chars(item.source.trim(), 200))),
                ("service", s(&truncate_chars(&service, 100))),
            ]),
        ));
    }
    pairs.push(("publishedAt", s(&iso_from_ms(published_ms))));
    if fetched_ms > 0 {
        pairs.push(("fetchedAt", s(&iso_from_ms(fetched_ms))));
    }
    if !item.tags.is_empty() {
        let concepts: Vec<Json> = item
            .tags
            .iter()
            .take(32)
            .filter(|t| !t.trim().is_empty())
            .map(|t| {
                obj(vec![
                    ("label", s(&truncate_chars(t.trim(), 128))),
                    ("scheme", s("source")),
                ])
            })
            .collect();
        if !concepts.is_empty() {
            pairs.push(("concepts", Json::Arr(concepts)));
        }
    }
    pairs.push((
        "provenance",
        obj(vec![
            ("kind", s("source")),
            ("signatureStatus", s("unsigned")),
        ]),
    ));
    let mut ranking: Vec<(&str, Json)> = vec![
        ("category", s(category)),
        (
            "reasons",
            arr_strs(&["source item".to_string(), format!("category: {category}")]),
        ),
    ];
    if item.score != 0 {
        ranking.push(("score", Json::Num(item.score as f64)));
    }
    if !item.tags.is_empty() {
        ranking.push((
            "matchedConcepts",
            Json::Arr(
                item.tags
                    .iter()
                    .take(32)
                    .map(|t| s(&truncate_chars(t.trim(), 128)))
                    .collect(),
            ),
        ));
    }
    pairs.push(("ranking", obj(ranking)));
    let mut actions: Vec<String> = Vec::new();
    if has_url {
        actions.push("openSource".to_string());
    }
    for action in ["save", "dismiss", "muteSource", "muteTopic", "whyShown"] {
        actions.push(action.to_string());
    }
    pairs.push(("actions", arr_strs(&actions)));
    obj(pairs)
}
