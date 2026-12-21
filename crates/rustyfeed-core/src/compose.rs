//! Declarative component composition: new feed components built
//! from existing primitive components as ontology data, with no
//! renderer code change and no scripts.
//!
//! A component definition (`rf:ComponentDefinition`) is pure data:
//! named typed slots plus a template tree (and a mandatory fallback
//! tree) over the closed [`PRIMITIVES`] set. Leaves bind to slot
//! data (`"price"` reads `data["price"]`) or to item fields
//! (`"$item.headline"`). There are no expressions, scripts or code
//! fields anywhere: unknown node fields are rejected, strings are
//! plain text (no HTML), literal URLs must be https, and every
//! tree is bounded (depth, node count, children, string length).
//! [`resolve`] turns a definition plus slot data plus the item
//! into a [`ResolvedNode`] tree the shell renders with its fixed
//! primitive renderers.

use crate::json::{parse as parse_json, Json};
use crate::ontology::ACTIONS;
use std::collections::BTreeMap;

/// The closed primitive set a template may compose. Containers are
/// `row` / `column` / `stack`; everything else is a leaf.
pub const PRIMITIVES: [&str; 13] = [
    "text",
    "heading",
    "badge",
    "divider",
    "keyValue",
    "progress",
    "checklist",
    "image",
    "action",
    "chartLite",
    "row",
    "column",
    "stack",
];

pub const MAX_DEPTH: usize = 6;
pub const MAX_NODES: usize = 64;
pub const MAX_CHILDREN: usize = 16;
pub const MAX_SLOTS: usize = 24;
pub const MAX_STRING_CHARS: usize = 500;
pub const MAX_DATA_STRING_CHARS: usize = 1000;
pub const MAX_SERIES: usize = 32;
pub const MAX_CHECKLIST: usize = 20;

const SLOT_KINDS: [&str; 6] = ["string", "number", "boolean", "series", "checklist", "url"];
const TEXT_STYLES: [&str; 4] = ["normal", "muted", "accent", "error"];
const DEFINITION_FIELDS: [&str; 12] = [
    "$type",
    "id",
    "name",
    "version",
    "title",
    "description",
    "slots",
    "template",
    "fallback",
    "labels",
    "sample",
    "provenance",
];

#[derive(Clone, Debug, PartialEq)]
pub struct ComposeError {
    pub code: String,
    pub path: String,
    pub message: String,
}

impl ComposeError {
    fn new(code: &str, path: &str, message: impl Into<String>) -> Self {
        ComposeError {
            code: code.to_string(),
            path: path.to_string(),
            message: message.into(),
        }
    }
    pub fn to_json(&self) -> Json {
        let mut m = BTreeMap::new();
        m.insert("code".to_string(), Json::Str(self.code.clone()));
        m.insert("path".to_string(), Json::Str(self.path.clone()));
        m.insert("message".to_string(), Json::Str(self.message.clone()));
        Json::Obj(m)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SlotDef {
    pub name: String,
    /// One of `string|number|boolean|series|checklist|url`.
    pub kind: String,
    pub required: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComponentDefinition {
    pub raw: Json,
    pub name: String,
    pub version: i32,
    pub title: String,
    pub description: String,
    pub slots: Vec<SlotDef>,
    pub template: Json,
    pub fallback: Json,
    pub labels: Vec<String>,
    /// Sample slot data (empty object when the definition omits it).
    pub sample: Json,
}

impl ComponentDefinition {
    pub fn slot(&self, name: &str) -> Option<&SlotDef> {
        self.slots.iter().find(|s| s.name == name)
    }
}

/// A template tree resolved against slot data and the item: the
/// shell renders these with its fixed primitive renderers.
#[derive(Clone, Debug, PartialEq)]
pub enum ResolvedNode {
    Text { text: String, style: String },
    Heading { text: String },
    Badge { text: String },
    Divider,
    KeyValue { label: String, value: String },
    Progress { label: String, fraction: f64 },
    Checklist { items: Vec<(String, bool)> },
    Image { url: String, alt: String },
    Action { label: String, action: String },
    ChartLite { label: String, values: Vec<f64> },
    Row { children: Vec<ResolvedNode> },
    Column { children: Vec<ResolvedNode> },
    Stack { children: Vec<ResolvedNode> },
}

pub fn node_count(node: &ResolvedNode) -> usize {
    match node {
        ResolvedNode::Row { children }
        | ResolvedNode::Column { children }
        | ResolvedNode::Stack { children } => 1 + children.iter().map(node_count).sum::<usize>(),
        _ => 1,
    }
}

// ---------------------------------------------------------------- helpers

fn get_str<'a>(v: &'a Json, key: &str) -> Option<&'a str> {
    match v.get(key) {
        Some(Json::Str(s)) => Some(s),
        _ => None,
    }
}

fn err(errors: &mut Vec<ComposeError>, code: &str, path: &str, message: impl Into<String>) {
    errors.push(ComposeError::new(code, path, message));
}

/// `^(rf|x-[a-z0-9-]+):[A-Z][A-Za-z0-9]*$`
pub(crate) fn valid_component_name(name: &str) -> bool {
    let (prefix, local) = match name.split_once(':') {
        Some(pair) => pair,
        None => return false,
    };
    let prefix_ok = prefix == "rf"
        || (prefix.len() > 2
            && prefix.starts_with("x-")
            && prefix[2..]
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'));
    let mut chars = local.chars();
    let local_ok = match chars.next() {
        Some(c) => c.is_ascii_uppercase() && chars.all(|c| c.is_ascii_alphanumeric()),
        None => false,
    };
    prefix_ok && local_ok
}

fn valid_identifier(name: &str) -> bool {
    let mut chars = name.chars();
    match chars.next() {
        Some(c) => {
            (c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

fn is_plain_text(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    for pair in chars.windows(2) {
        if pair[0] == '<' && (pair[1].is_ascii_alphabetic() || pair[1] == '/') {
            return false;
        }
    }
    !text
        .chars()
        .any(|c| (c as u32) < 0x20 && !matches!(c, '\n' | '\t' | '\r'))
}

fn host_of(url: &str) -> &str {
    let rest = url.split("://").nth(1).unwrap_or("");
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("");
    host.split(':').next().unwrap_or("")
}

fn is_https_url(url: &str) -> bool {
    url.starts_with("https://")
        && !host_of(url).is_empty()
        && !url.chars().any(|c| c.is_whitespace() || (c as u32) < 0x20)
}

/// String field with the definition-wide bounds (<=500 chars,
/// plain text). Returns the value when present and a string.
fn check_string(
    errors: &mut Vec<ComposeError>,
    v: &Json,
    key: &str,
    path: &str,
    required: bool,
) -> Option<String> {
    match v.get(key) {
        None => {
            if required {
                err(errors, "missing_field", path, format!("{key} is required"));
            }
            None
        }
        Some(Json::Str(text)) => {
            if required && text.trim().is_empty() {
                err(errors, "missing_field", path, format!("{key} is required"));
            }
            if text.chars().count() > MAX_STRING_CHARS {
                err(
                    errors,
                    "too_long",
                    path,
                    format!("{key} exceeds {MAX_STRING_CHARS} chars"),
                );
            }
            if !is_plain_text(text) {
                err(
                    errors,
                    "html_not_allowed",
                    path,
                    "plain text only: HTML markup is not allowed",
                );
            }
            Some(text.clone())
        }
        Some(_) => {
            err(
                errors,
                "invalid_type",
                path,
                format!("{key} must be a string"),
            );
            None
        }
    }
}

fn check_unknown(
    errors: &mut Vec<ComposeError>,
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
                err(
                    errors,
                    "unknown_field",
                    &format!("{path}.{key}"),
                    format!("unknown field '{key}' (no expressions, scripts or code fields)"),
                );
            }
        }
    }
}

// ---------------------------------------------------------------- bindings

enum BindTarget {
    Slot(String),
    Item(Vec<String>),
}

fn parse_bind(bind: &str) -> Option<BindTarget> {
    if let Some(rest) = bind.strip_prefix("$item.") {
        let segments: Vec<String> = rest.split('.').map(|s| s.to_string()).collect();
        if segments.iter().all(|s| valid_identifier(s)) {
            return Some(BindTarget::Item(segments));
        }
        return None;
    }
    if bind.starts_with('$') {
        return None;
    }
    if valid_identifier(bind) {
        return Some(BindTarget::Slot(bind.to_string()));
    }
    None
}

/// Validate a `bind` string against the declared slots and the
/// slot kinds this leaf can render.
fn check_bind(
    errors: &mut Vec<ComposeError>,
    bind: &str,
    slots: &[SlotDef],
    allowed_kinds: &[&str],
    path: &str,
) {
    match parse_bind(bind) {
        Some(BindTarget::Slot(name)) => match slots.iter().find(|s| s.name == name) {
            Some(slot) => {
                if !allowed_kinds.contains(&slot.kind.as_str()) {
                    err(
                        errors,
                        "invalid_bind",
                        path,
                        format!(
                            "slot '{name}' is {} but this node needs {}",
                            slot.kind,
                            allowed_kinds.join("|")
                        ),
                    );
                }
            }
            None => err(
                errors,
                "unknown_slot",
                path,
                format!("bind references undeclared slot '{name}'"),
            ),
        },
        Some(BindTarget::Item(_)) => {}
        None => err(
            errors,
            "invalid_bind",
            path,
            "bind must be a slot name or an $item.<field> path (no expressions)",
        ),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum LiteralKind {
    Text,
    Number,
    Url,
}

/// Exactly one of `bind` / `value`, each validated for this leaf.
fn check_bind_or_value(
    errors: &mut Vec<ComposeError>,
    node: &Json,
    slots: &[SlotDef],
    allowed_kinds: &[&str],
    literal: LiteralKind,
    path: &str,
) {
    match (node.get("bind"), node.get("value")) {
        (Some(_), Some(_)) => err(
            errors,
            "invalid_value",
            path,
            "give exactly one of bind / value, not both",
        ),
        (None, None) => err(
            errors,
            "missing_field",
            path,
            "one of bind / value is required",
        ),
        (Some(Json::Str(bind)), None) => {
            check_bind(errors, bind, slots, allowed_kinds, &format!("{path}.bind"))
        }
        (Some(_), None) => err(
            errors,
            "invalid_type",
            &format!("{path}.bind"),
            "bind must be a string",
        ),
        (None, Some(value)) => match (literal, value) {
            (LiteralKind::Text, Json::Str(text)) => {
                if text.chars().count() > MAX_STRING_CHARS {
                    err(
                        errors,
                        "too_long",
                        &format!("{path}.value"),
                        format!("value exceeds {MAX_STRING_CHARS} chars"),
                    );
                }
                if !is_plain_text(text) {
                    err(
                        errors,
                        "html_not_allowed",
                        &format!("{path}.value"),
                        "plain text only: HTML markup is not allowed",
                    );
                }
            }
            (LiteralKind::Url, Json::Str(url)) => {
                if url.chars().count() > MAX_STRING_CHARS {
                    err(
                        errors,
                        "too_long",
                        &format!("{path}.value"),
                        format!("value exceeds {MAX_STRING_CHARS} chars"),
                    );
                }
                if !is_https_url(url) {
                    err(
                        errors,
                        "invalid_url",
                        &format!("{path}.value"),
                        "image URL must be an https URI with a host",
                    );
                }
            }
            (LiteralKind::Number, Json::Num(n)) => {
                if !n.is_finite() {
                    err(
                        errors,
                        "invalid_value",
                        &format!("{path}.value"),
                        "value must be a finite number",
                    );
                }
            }
            _ => err(
                errors,
                "invalid_type",
                &format!("{path}.value"),
                match literal {
                    LiteralKind::Number => "value must be a number",
                    _ => "value must be a string",
                },
            ),
        },
    }
}

fn check_required_bind(
    errors: &mut Vec<ComposeError>,
    node: &Json,
    slots: &[SlotDef],
    allowed_kinds: &[&str],
    path: &str,
) {
    match node.get("bind") {
        Some(Json::Str(bind)) => {
            check_bind(errors, bind, slots, allowed_kinds, &format!("{path}.bind"))
        }
        Some(_) => err(
            errors,
            "invalid_type",
            &format!("{path}.bind"),
            "bind must be a string",
        ),
        None => err(
            errors,
            "missing_field",
            &format!("{path}.bind"),
            "bind is required",
        ),
    }
}

// ---------------------------------------------------------------- node validation

struct NodeValidator<'a> {
    slots: &'a [SlotDef],
    errors: Vec<ComposeError>,
    nodes: usize,
    node_limit_reported: bool,
}

impl NodeValidator<'_> {
    fn validate(&mut self, node: &Json, path: &str, depth: usize) {
        self.nodes += 1;
        if self.nodes > MAX_NODES && !self.node_limit_reported {
            self.node_limit_reported = true;
            err(
                &mut self.errors,
                "too_many_nodes",
                path,
                format!("template + fallback exceed {MAX_NODES} nodes in total"),
            );
        }
        if depth > MAX_DEPTH {
            err(
                &mut self.errors,
                "too_deep",
                path,
                format!("node tree exceeds depth {MAX_DEPTH}"),
            );
            return;
        }
        if node.as_map().is_none() {
            err(
                &mut self.errors,
                "invalid_type",
                path,
                "node must be an object",
            );
            return;
        }
        let kind = match get_str(node, "kind") {
            Some(kind) if PRIMITIVES.contains(&kind) => kind.to_string(),
            Some(kind) => {
                err(
                    &mut self.errors,
                    "unknown_kind",
                    &format!("{path}.kind"),
                    format!(
                        "unknown primitive '{kind}'; allowed: {}",
                        PRIMITIVES.join(", ")
                    ),
                );
                return;
            }
            None => {
                err(
                    &mut self.errors,
                    "missing_field",
                    &format!("{path}.kind"),
                    "kind is required",
                );
                return;
            }
        };

        let allowed: &[&str] = match kind.as_str() {
            "row" | "column" | "stack" => &["kind", "children"],
            "divider" => &["kind"],
            "text" => &["kind", "bind", "value", "prefix", "suffix", "style"],
            "heading" | "badge" => &["kind", "bind", "value", "prefix", "suffix"],
            "keyValue" => &["kind", "label", "bind", "value"],
            "progress" => &["kind", "label", "bind", "value", "max"],
            "checklist" => &["kind", "bind"],
            "image" => &["kind", "bind", "value", "alt", "altBind"],
            "action" => &["kind", "label", "action"],
            "chartLite" => &["kind", "label", "bind"],
            _ => unreachable!(),
        };
        check_unknown(&mut self.errors, node, allowed, path, false);

        match kind.as_str() {
            "row" | "column" | "stack" => match node.get("children") {
                Some(Json::Arr(children)) => {
                    if children.is_empty() {
                        err(
                            &mut self.errors,
                            "missing_field",
                            &format!("{path}.children"),
                            "children must be a nonempty array",
                        );
                    }
                    if children.len() > MAX_CHILDREN {
                        err(
                            &mut self.errors,
                            "too_many",
                            &format!("{path}.children"),
                            format!("at most {MAX_CHILDREN} children per container"),
                        );
                    }
                    for (i, child) in children.iter().enumerate() {
                        self.validate(child, &format!("{path}.children[{i}]"), depth + 1);
                    }
                }
                Some(_) => err(
                    &mut self.errors,
                    "invalid_type",
                    &format!("{path}.children"),
                    "children must be an array",
                ),
                None => err(
                    &mut self.errors,
                    "missing_field",
                    &format!("{path}.children"),
                    "children is required",
                ),
            },
            "divider" => {}
            "text" | "heading" | "badge" => {
                check_bind_or_value(
                    &mut self.errors,
                    node,
                    self.slots,
                    &["string", "number", "boolean", "url"],
                    LiteralKind::Text,
                    path,
                );
                check_string(
                    &mut self.errors,
                    node,
                    "prefix",
                    &format!("{path}.prefix"),
                    false,
                );
                check_string(
                    &mut self.errors,
                    node,
                    "suffix",
                    &format!("{path}.suffix"),
                    false,
                );
                if kind == "text" {
                    if let Some(style) = node.get("style") {
                        match style {
                            Json::Str(s) if TEXT_STYLES.contains(&s.as_str()) => {}
                            _ => err(
                                &mut self.errors,
                                "invalid_enum",
                                &format!("{path}.style"),
                                "style must be normal|muted|accent|error",
                            ),
                        }
                    }
                }
            }
            "keyValue" => {
                check_string(
                    &mut self.errors,
                    node,
                    "label",
                    &format!("{path}.label"),
                    true,
                );
                check_bind_or_value(
                    &mut self.errors,
                    node,
                    self.slots,
                    &["string", "number", "boolean", "url"],
                    LiteralKind::Text,
                    path,
                );
            }
            "progress" => {
                check_string(
                    &mut self.errors,
                    node,
                    "label",
                    &format!("{path}.label"),
                    false,
                );
                check_bind_or_value(
                    &mut self.errors,
                    node,
                    self.slots,
                    &["number"],
                    LiteralKind::Number,
                    path,
                );
                if let Some(max) = node.get("max") {
                    match max {
                        Json::Num(n) if n.is_finite() && *n > 0.0 => {}
                        _ => err(
                            &mut self.errors,
                            "invalid_value",
                            &format!("{path}.max"),
                            "max must be a finite number > 0",
                        ),
                    }
                }
            }
            "checklist" => {
                check_required_bind(&mut self.errors, node, self.slots, &["checklist"], path)
            }
            "image" => {
                check_bind_or_value(
                    &mut self.errors,
                    node,
                    self.slots,
                    &["url", "string"],
                    LiteralKind::Url,
                    path,
                );
                check_string(&mut self.errors, node, "alt", &format!("{path}.alt"), false);
                match (node.get("alt"), node.get("altBind")) {
                    (Some(_), Some(_)) => err(
                        &mut self.errors,
                        "invalid_value",
                        path,
                        "give at most one of alt / altBind",
                    ),
                    (None, Some(Json::Str(bind))) => check_bind(
                        &mut self.errors,
                        bind,
                        self.slots,
                        &["string", "number", "boolean", "url"],
                        &format!("{path}.altBind"),
                    ),
                    (None, Some(_)) => err(
                        &mut self.errors,
                        "invalid_type",
                        &format!("{path}.altBind"),
                        "altBind must be a string",
                    ),
                    _ => {}
                }
            }
            "action" => {
                check_string(
                    &mut self.errors,
                    node,
                    "label",
                    &format!("{path}.label"),
                    true,
                );
                match get_str(node, "action") {
                    Some(action) if ACTIONS.contains(&action) => {}
                    Some(action) => err(
                        &mut self.errors,
                        "unknown_action",
                        &format!("{path}.action"),
                        format!("unknown action '{action}'; allowed: {}", ACTIONS.join(", ")),
                    ),
                    None => err(
                        &mut self.errors,
                        "missing_field",
                        &format!("{path}.action"),
                        "action is required",
                    ),
                }
            }
            "chartLite" => {
                check_string(
                    &mut self.errors,
                    node,
                    "label",
                    &format!("{path}.label"),
                    false,
                );
                check_required_bind(&mut self.errors, node, self.slots, &["series"], path);
            }
            _ => unreachable!(),
        }
    }
}

/// Provenance is metadata only; still refuse script/code-shaped
/// keys anywhere inside it.
fn scan_forbidden_keys(errors: &mut Vec<ComposeError>, v: &Json, path: &str, depth: usize) {
    if depth > 4 {
        err(errors, "too_deep", path, "provenance nested too deeply");
        return;
    }
    match v {
        Json::Obj(map) => {
            for (key, value) in map {
                let lower = key.to_lowercase();
                if [
                    "script",
                    "code",
                    "expression",
                    "eval",
                    "javascript",
                    "html",
                    "css",
                ]
                .contains(&lower.as_str())
                {
                    err(
                        errors,
                        "unknown_field",
                        &format!("{path}.{key}"),
                        format!("field '{key}' is not allowed (no scripts or code)"),
                    );
                }
                scan_forbidden_keys(errors, value, &format!("{path}.{key}"), depth + 1);
            }
        }
        Json::Arr(items) => {
            for (i, item) in items.iter().enumerate() {
                scan_forbidden_keys(errors, item, &format!("{path}[{i}]"), depth + 1);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- definition parsing

/// Parse and validate an `rf:ComponentDefinition`. Collects every
/// violation; on success the definition is safe to store and
/// resolve (bounded, plain text, https literals, closed kinds).
pub fn parse_definition(v: &Json) -> Result<ComponentDefinition, Vec<ComposeError>> {
    let mut errors: Vec<ComposeError> = Vec::new();
    if v.as_map().is_none() {
        return Err(vec![ComposeError::new(
            "invalid_type",
            "$",
            "component definition must be a JSON object",
        )]);
    }
    check_unknown(&mut errors, v, &DEFINITION_FIELDS, "$", true);

    match get_str(v, "$type") {
        Some("rf:ComponentDefinition") => {}
        Some(other) => err(
            &mut errors,
            "unknown_type",
            "$.$type",
            format!("$type must be rf:ComponentDefinition, got '{other}'"),
        ),
        None => err(
            &mut errors,
            "missing_field",
            "$.$type",
            "$type is required (rf:ComponentDefinition)",
        ),
    }

    let id = check_string(&mut errors, v, "id", "$.id", true).unwrap_or_default();
    if !id.is_empty() && id.chars().any(|c| c.is_whitespace()) {
        err(
            &mut errors,
            "invalid_value",
            "$.id",
            "id must not contain whitespace",
        );
    }

    let name = check_string(&mut errors, v, "name", "$.name", true).unwrap_or_default();
    if !name.is_empty() && !valid_component_name(&name) {
        err(
            &mut errors,
            "invalid_name",
            "$.name",
            "name must look like rf:PriceCard or x-acme:PriceCard",
        );
    }

    let version = match v.get("version") {
        Some(Json::Num(n)) if n.fract() == 0.0 && (1.0..=999.0).contains(n) => *n as i32,
        Some(_) => {
            err(
                &mut errors,
                "invalid_value",
                "$.version",
                "version must be an integer in 1..=999",
            );
            0
        }
        None => {
            err(
                &mut errors,
                "missing_field",
                "$.version",
                "version is required",
            );
            0
        }
    };

    let title = check_string(&mut errors, v, "title", "$.title", true).unwrap_or_default();
    let description =
        check_string(&mut errors, v, "description", "$.description", false).unwrap_or_default();

    // Slots.
    let mut slots: Vec<SlotDef> = Vec::new();
    match v.get("slots") {
        None => {}
        Some(Json::Arr(list)) => {
            if list.len() > MAX_SLOTS {
                err(
                    &mut errors,
                    "too_many",
                    "$.slots",
                    format!("at most {MAX_SLOTS} slots"),
                );
            }
            for (i, raw) in list.iter().enumerate() {
                let path = format!("$.slots[{i}]");
                if raw.as_map().is_none() {
                    err(&mut errors, "invalid_type", &path, "slot must be an object");
                    continue;
                }
                check_unknown(
                    &mut errors,
                    raw,
                    &["name", "type", "required"],
                    &path,
                    false,
                );
                let slot_name =
                    check_string(&mut errors, raw, "name", &format!("{path}.name"), true)
                        .unwrap_or_default();
                if !slot_name.is_empty()
                    && (!valid_identifier(&slot_name) || slot_name.chars().count() > 64)
                {
                    err(
                        &mut errors,
                        "invalid_name",
                        &format!("{path}.name"),
                        "slot name must be an identifier of at most 64 chars",
                    );
                }
                if slots.iter().any(|s: &SlotDef| s.name == slot_name) && !slot_name.is_empty() {
                    err(
                        &mut errors,
                        "duplicate_slot",
                        &format!("{path}.name"),
                        format!("duplicate slot '{slot_name}'"),
                    );
                }
                let kind = match get_str(raw, "type") {
                    Some(kind) if SLOT_KINDS.contains(&kind) => kind.to_string(),
                    Some(kind) => {
                        err(
                            &mut errors,
                            "invalid_enum",
                            &format!("{path}.type"),
                            format!(
                                "unknown slot type '{kind}'; allowed: {}",
                                SLOT_KINDS.join("|")
                            ),
                        );
                        kind.to_string()
                    }
                    None => {
                        err(
                            &mut errors,
                            "missing_field",
                            &format!("{path}.type"),
                            "slot type is required",
                        );
                        String::new()
                    }
                };
                let required = match raw.get("required") {
                    Some(Json::Bool(b)) => *b,
                    Some(_) => {
                        err(
                            &mut errors,
                            "invalid_type",
                            &format!("{path}.required"),
                            "required must be a boolean",
                        );
                        false
                    }
                    None => false,
                };
                slots.push(SlotDef {
                    name: slot_name,
                    kind,
                    required,
                });
            }
        }
        Some(_) => err(
            &mut errors,
            "invalid_type",
            "$.slots",
            "slots must be an array",
        ),
    }

    // Labels.
    let mut labels: Vec<String> = Vec::new();
    match v.get("labels") {
        None => {}
        Some(Json::Arr(list)) => {
            if list.len() > 16 {
                err(&mut errors, "too_many", "$.labels", "at most 16 labels");
            }
            for (i, item) in list.iter().enumerate() {
                match item {
                    Json::Str(text)
                        if !text.trim().is_empty()
                            && text.chars().count() <= MAX_STRING_CHARS
                            && is_plain_text(text) =>
                    {
                        if !labels.contains(text) {
                            labels.push(text.clone());
                        }
                    }
                    _ => err(
                        &mut errors,
                        "invalid_value",
                        &format!("$.labels[{i}]"),
                        "label must be a nonempty plain-text string",
                    ),
                }
            }
        }
        Some(_) => err(
            &mut errors,
            "invalid_type",
            "$.labels",
            "labels must be an array",
        ),
    }

    if let Some(provenance) = v.get("provenance") {
        if provenance.as_map().is_none() {
            err(
                &mut errors,
                "invalid_type",
                "$.provenance",
                "provenance must be an object",
            );
        } else {
            scan_forbidden_keys(&mut errors, provenance, "$.provenance", 0);
        }
    }

    // Template + fallback share the node budget.
    let template = v.get("template").cloned().unwrap_or(Json::Null);
    let fallback = v.get("fallback").cloned().unwrap_or(Json::Null);
    let mut validator = NodeValidator {
        slots: &slots,
        errors: Vec::new(),
        nodes: 0,
        node_limit_reported: false,
    };
    if v.get("template").is_none() {
        err(
            &mut errors,
            "missing_field",
            "$.template",
            "template is required",
        );
    } else {
        validator.validate(&template, "$.template", 1);
    }
    if v.get("fallback").is_none() {
        err(
            &mut errors,
            "missing_field",
            "$.fallback",
            "fallback is required: a node tree shown when the definition is unknown or unapproved",
        );
    } else {
        validator.validate(&fallback, "$.fallback", 1);
    }
    errors.extend(validator.errors);

    let sample = match v.get("sample") {
        None => Json::Obj(BTreeMap::new()),
        Some(sample @ Json::Obj(_)) => sample.clone(),
        Some(_) => {
            err(
                &mut errors,
                "invalid_type",
                "$.sample",
                "sample must be an object of slot data",
            );
            Json::Obj(BTreeMap::new())
        }
    };

    let definition = ComponentDefinition {
        raw: v.clone(),
        name,
        version,
        title,
        description,
        slots,
        template,
        fallback,
        labels,
        sample: sample.clone(),
    };

    // A present sample must itself be valid slot data.
    if v.get("sample").is_some() && sample.as_map().is_some() {
        for mut e in validate_data(&definition, &sample) {
            e.path = e.path.replacen("$.data", "$.sample", 1);
            errors.push(e);
        }
    }

    if errors.is_empty() {
        Ok(definition)
    } else {
        Err(errors)
    }
}

// ---------------------------------------------------------------- data validation

fn check_data_string(errors: &mut Vec<ComposeError>, text: &str, path: &str, max: usize) {
    if text.chars().count() > max {
        err(
            errors,
            "too_long",
            path,
            format!("string exceeds {max} chars"),
        );
    }
    if !is_plain_text(text) {
        err(
            errors,
            "html_not_allowed",
            path,
            "plain text only: HTML markup is not allowed",
        );
    }
}

/// Validate slot data for an item using this definition: required
/// slots present, types match, unknown keys rejected
/// (underscore-prefixed extensions allowed). A `null` value counts
/// as absent.
pub fn validate_data(def: &ComponentDefinition, data: &Json) -> Vec<ComposeError> {
    let mut errors: Vec<ComposeError> = Vec::new();
    let map = match data.as_map() {
        Some(map) => map,
        None => {
            return vec![ComposeError::new(
                "invalid_type",
                "$.data",
                "component data must be an object",
            )];
        }
    };
    for key in map.keys() {
        if key.starts_with('_') {
            continue;
        }
        if def.slot(key).is_none() {
            err(
                &mut errors,
                "unknown_field",
                &format!("$.data.{key}"),
                format!("unknown data key '{key}' (not a declared slot)"),
            );
        }
    }
    for slot in &def.slots {
        let path = format!("$.data.{}", slot.name);
        let value = match map.get(&slot.name) {
            Some(Json::Null) | None => {
                if slot.required {
                    err(
                        &mut errors,
                        "missing_field",
                        &path,
                        format!("required slot '{}' is missing", slot.name),
                    );
                }
                continue;
            }
            Some(value) => value,
        };
        match slot.kind.as_str() {
            "string" => match value {
                Json::Str(text) => {
                    check_data_string(&mut errors, text, &path, MAX_DATA_STRING_CHARS)
                }
                _ => err(&mut errors, "invalid_type", &path, "slot must be a string"),
            },
            "url" => match value {
                Json::Str(url) => {
                    if url.chars().count() > 2048 {
                        err(&mut errors, "too_long", &path, "url exceeds 2048 chars");
                    }
                    if !is_https_url(url) {
                        err(
                            &mut errors,
                            "invalid_url",
                            &path,
                            "url slot must be an https URI with a host",
                        );
                    }
                }
                _ => err(
                    &mut errors,
                    "invalid_type",
                    &path,
                    "slot must be a url string",
                ),
            },
            "number" => match value {
                Json::Num(n) if n.is_finite() => {}
                _ => err(
                    &mut errors,
                    "invalid_type",
                    &path,
                    "slot must be a finite number",
                ),
            },
            "boolean" => match value {
                Json::Bool(_) => {}
                _ => err(&mut errors, "invalid_type", &path, "slot must be a boolean"),
            },
            "series" => match value.as_list() {
                Some(list) => {
                    if list.len() > MAX_SERIES {
                        err(
                            &mut errors,
                            "too_many",
                            &path,
                            format!("series holds at most {MAX_SERIES} numbers"),
                        );
                    }
                    for (i, item) in list.iter().enumerate() {
                        if !matches!(item, Json::Num(n) if n.is_finite()) {
                            err(
                                &mut errors,
                                "invalid_type",
                                &format!("{path}[{i}]"),
                                "series entries must be finite numbers",
                            );
                        }
                    }
                }
                None => err(
                    &mut errors,
                    "invalid_type",
                    &path,
                    "slot must be an array of numbers",
                ),
            },
            "checklist" => match value.as_list() {
                Some(list) => {
                    if list.len() > MAX_CHECKLIST {
                        err(
                            &mut errors,
                            "too_many",
                            &path,
                            format!("checklist holds at most {MAX_CHECKLIST} entries"),
                        );
                    }
                    for (i, item) in list.iter().enumerate() {
                        let entry_path = format!("{path}[{i}]");
                        match item {
                            Json::Str(text) => {
                                check_data_string(&mut errors, text, &entry_path, MAX_STRING_CHARS)
                            }
                            Json::Obj(_) => {
                                check_unknown(
                                    &mut errors,
                                    item,
                                    &["label", "done"],
                                    &entry_path,
                                    false,
                                );
                                match get_str(item, "label") {
                                    Some(label) => check_data_string(
                                        &mut errors,
                                        label,
                                        &format!("{entry_path}.label"),
                                        MAX_STRING_CHARS,
                                    ),
                                    None => err(
                                        &mut errors,
                                        "missing_field",
                                        &format!("{entry_path}.label"),
                                        "checklist entry label is required",
                                    ),
                                }
                                if let Some(done) = item.get("done") {
                                    if !matches!(done, Json::Bool(_)) {
                                        err(
                                            &mut errors,
                                            "invalid_type",
                                            &format!("{entry_path}.done"),
                                            "done must be a boolean",
                                        );
                                    }
                                }
                            }
                            _ => err(
                                &mut errors,
                                "invalid_type",
                                &entry_path,
                                "checklist entries must be strings or {label, done}",
                            ),
                        }
                    }
                }
                None => err(
                    &mut errors,
                    "invalid_type",
                    &path,
                    "slot must be an array of checklist entries",
                ),
            },
            _ => err(
                &mut errors,
                "invalid_type",
                &path,
                format!("unknown slot type '{}'", slot.kind),
            ),
        }
    }
    errors
}

// ---------------------------------------------------------------- resolution

fn lookup(bind: &str, data: &Json, item: &Json) -> Option<Json> {
    match parse_bind(bind)? {
        BindTarget::Slot(name) => match data.get(&name) {
            Some(Json::Null) | None => None,
            Some(value) => Some(value.clone()),
        },
        BindTarget::Item(segments) => {
            let mut current = item;
            for segment in &segments {
                current = current.get(segment)?;
            }
            match current {
                Json::Null => None,
                value => Some(value.clone()),
            }
        }
    }
}

/// Bound/literal scalar as display text. Missing (optional) binds
/// resolve to empty text with no prefix/suffix; a present
/// array/object is a structural mismatch.
fn scalar_text(
    node: &Json,
    data: &Json,
    item: &Json,
    prefix: &str,
    suffix: &str,
) -> Result<String, String> {
    let value = if let Some(bind) = get_str(node, "bind") {
        lookup(bind, data, item)
    } else {
        node.get("value").cloned()
    };
    match value {
        None | Some(Json::Null) => Ok(String::new()),
        Some(Json::Str(text)) => {
            if text.is_empty() {
                Ok(String::new())
            } else {
                Ok(format!("{prefix}{text}{suffix}"))
            }
        }
        Some(Json::Num(n)) => {
            if !n.is_finite() {
                return Err("bound number is not finite".to_string());
            }
            Ok(format!("{prefix}{}{suffix}", Json::Num(n).as_string()))
        }
        Some(Json::Bool(b)) => Ok(format!("{prefix}{b}{suffix}")),
        Some(_) => Err("bound value is not a scalar".to_string()),
    }
}

fn resolve_node(
    node: &Json,
    data: &Json,
    item: &Json,
    depth: usize,
) -> Result<ResolvedNode, String> {
    if depth > MAX_DEPTH + 10 {
        return Err("node tree nested too deeply".to_string());
    }
    let kind = get_str(node, "kind").ok_or("node kind is missing")?;
    if !PRIMITIVES.contains(&kind) {
        return Err(format!("unknown primitive '{kind}'"));
    }
    let prefix = get_str(node, "prefix").unwrap_or("");
    let suffix = get_str(node, "suffix").unwrap_or("");
    match kind {
        "row" | "column" | "stack" => {
            let children = node
                .get("children")
                .and_then(|c| c.as_list())
                .ok_or("container children must be an array")?;
            let mut resolved = Vec::new();
            for child in children.iter().take(MAX_CHILDREN) {
                resolved.push(resolve_node(child, data, item, depth + 1)?);
            }
            Ok(match kind {
                "row" => ResolvedNode::Row { children: resolved },
                "column" => ResolvedNode::Column { children: resolved },
                _ => ResolvedNode::Stack { children: resolved },
            })
        }
        "divider" => Ok(ResolvedNode::Divider),
        "text" => {
            let style = get_str(node, "style").unwrap_or("normal");
            if !TEXT_STYLES.contains(&style) {
                return Err(format!("unknown text style '{style}'"));
            }
            Ok(ResolvedNode::Text {
                text: scalar_text(node, data, item, prefix, suffix)?,
                style: style.to_string(),
            })
        }
        "heading" => Ok(ResolvedNode::Heading {
            text: scalar_text(node, data, item, prefix, suffix)?,
        }),
        "badge" => Ok(ResolvedNode::Badge {
            text: scalar_text(node, data, item, prefix, suffix)?,
        }),
        "keyValue" => Ok(ResolvedNode::KeyValue {
            label: get_str(node, "label").unwrap_or("").to_string(),
            value: scalar_text(node, data, item, "", "")?,
        }),
        "progress" => {
            let value = if let Some(bind) = get_str(node, "bind") {
                match lookup(bind, data, item) {
                    None => 0.0,
                    Some(Json::Num(n)) if n.is_finite() => n,
                    Some(_) => return Err("progress bind is not a number".to_string()),
                }
            } else {
                match node.get("value") {
                    Some(Json::Num(n)) if n.is_finite() => *n,
                    _ => return Err("progress value is not a number".to_string()),
                }
            };
            let max = match node.get("max") {
                Some(Json::Num(n)) if n.is_finite() && *n > 0.0 => *n,
                Some(_) => return Err("progress max must be a number > 0".to_string()),
                None => {
                    if value <= 1.0 {
                        1.0
                    } else {
                        100.0
                    }
                }
            };
            Ok(ResolvedNode::Progress {
                label: get_str(node, "label").unwrap_or("").to_string(),
                fraction: (value / max).clamp(0.0, 1.0),
            })
        }
        "checklist" => {
            let bind = get_str(node, "bind").ok_or("checklist bind is missing")?;
            let items = match lookup(bind, data, item) {
                None => Vec::new(),
                Some(Json::Arr(list)) => {
                    let mut out = Vec::new();
                    for entry in list.iter().take(MAX_CHECKLIST) {
                        match entry {
                            Json::Str(text) => out.push((text.clone(), false)),
                            Json::Obj(_) => {
                                let label = get_str(entry, "label")
                                    .ok_or("checklist entry label is missing")?;
                                let done = matches!(entry.get("done"), Some(Json::Bool(true)));
                                out.push((label.to_string(), done));
                            }
                            _ => return Err("checklist entry is not a string or object".into()),
                        }
                    }
                    out
                }
                Some(_) => return Err("checklist bind is not an array".to_string()),
            };
            Ok(ResolvedNode::Checklist { items })
        }
        "image" => {
            let url = if let Some(bind) = get_str(node, "bind") {
                match lookup(bind, data, item) {
                    None => String::new(),
                    Some(Json::Str(url)) => url,
                    Some(_) => return Err("image bind is not a string".to_string()),
                }
            } else {
                match node.get("value") {
                    Some(Json::Str(url)) => url.clone(),
                    _ => return Err("image value is not a string".to_string()),
                }
            };
            if !url.is_empty() && !is_https_url(&url) {
                return Err("image url must be https".to_string());
            }
            let alt = if let Some(bind) = get_str(node, "altBind") {
                match lookup(bind, data, item) {
                    None => String::new(),
                    Some(Json::Str(text)) => text,
                    Some(Json::Num(n)) => Json::Num(n).as_string(),
                    Some(Json::Bool(b)) => b.to_string(),
                    Some(_) => return Err("image altBind is not a scalar".to_string()),
                }
            } else {
                get_str(node, "alt").unwrap_or("").to_string()
            };
            Ok(ResolvedNode::Image { url, alt })
        }
        "action" => {
            let label = get_str(node, "label").ok_or("action label is missing")?;
            let action = get_str(node, "action").ok_or("action is missing")?;
            if !ACTIONS.contains(&action) {
                return Err(format!("unknown action '{action}'"));
            }
            Ok(ResolvedNode::Action {
                label: label.to_string(),
                action: action.to_string(),
            })
        }
        "chartLite" => {
            let bind = get_str(node, "bind").ok_or("chartLite bind is missing")?;
            let values = match lookup(bind, data, item) {
                None => Vec::new(),
                Some(Json::Arr(list)) => {
                    let mut out = Vec::new();
                    for entry in list.iter().take(MAX_SERIES) {
                        match entry {
                            Json::Num(n) if n.is_finite() => out.push(*n),
                            _ => return Err("chartLite entries must be finite numbers".into()),
                        }
                    }
                    out
                }
                Some(_) => return Err("chartLite bind is not an array".to_string()),
            };
            Ok(ResolvedNode::ChartLite {
                label: get_str(node, "label").unwrap_or("").to_string(),
                values,
            })
        }
        _ => unreachable!(),
    }
}

/// Resolve the definition's template against slot `data` and the
/// item JSON (`$item.*` binds). Missing optional slots resolve to
/// empty leaves; `Err` only on structural mismatch.
pub fn resolve(
    def: &ComponentDefinition,
    data: &Json,
    item: &Json,
) -> Result<ResolvedNode, String> {
    resolve_node(&def.template, data, item, 1)
}

/// Resolve the definition's mandatory fallback tree.
pub fn resolve_fallback(
    def: &ComponentDefinition,
    data: &Json,
    item: &Json,
) -> Result<ResolvedNode, String> {
    resolve_node(&def.fallback, data, item, 1)
}

// ---------------------------------------------------------------- builtins

const PRICE_CARD: &str = r##"{
  "$type": "rf:ComponentDefinition",
  "id": "urn:rf:component:x-rustyfeed:PriceCard:1",
  "name": "x-rustyfeed:PriceCard",
  "version": 1,
  "title": "Price card",
  "description": "Product price with optional discount, price history sparkline and shop.",
  "slots": [
    {"name": "product", "type": "string", "required": true},
    {"name": "price", "type": "string", "required": true},
    {"name": "oldPrice", "type": "string", "required": false},
    {"name": "discount", "type": "string", "required": false},
    {"name": "history", "type": "series", "required": false},
    {"name": "shop", "type": "string", "required": false}
  ],
  "template": {
    "kind": "column",
    "children": [
      {"kind": "heading", "bind": "product"},
      {"kind": "row", "children": [
        {"kind": "badge", "bind": "discount"},
        {"kind": "text", "bind": "price", "style": "accent"},
        {"kind": "text", "bind": "oldPrice", "style": "muted", "prefix": "(", "suffix": ")"}
      ]},
      {"kind": "chartLite", "label": "Price history", "bind": "history"},
      {"kind": "keyValue", "label": "Shop", "bind": "shop"},
      {"kind": "action", "label": "Open source", "action": "openSource"}
    ]
  },
  "fallback": {
    "kind": "column",
    "children": [
      {"kind": "heading", "bind": "$item.headline"},
      {"kind": "text", "bind": "price", "prefix": "Price: "},
      {"kind": "text", "bind": "$item.abstract", "style": "muted"}
    ]
  },
  "labels": ["price"],
  "sample": {
    "product": "Example headphones",
    "price": "1 299 zł",
    "oldPrice": "1 599 zł",
    "discount": "-19%",
    "history": [1599, 1499, 1399, 1299],
    "shop": "example.org"
  }
}"##;

const MATCH_RESULT: &str = r##"{
  "$type": "rf:ComponentDefinition",
  "id": "urn:rf:component:x-rustyfeed:MatchResult:1",
  "name": "x-rustyfeed:MatchResult",
  "version": 1,
  "title": "Match result",
  "description": "Two teams, score, optional minute, possession and scorers.",
  "slots": [
    {"name": "homeTeam", "type": "string", "required": true},
    {"name": "awayTeam", "type": "string", "required": true},
    {"name": "homeScore", "type": "number", "required": true},
    {"name": "awayScore", "type": "number", "required": true},
    {"name": "minute", "type": "string", "required": false},
    {"name": "possession", "type": "number", "required": false},
    {"name": "scorers", "type": "checklist", "required": false}
  ],
  "template": {
    "kind": "column",
    "children": [
      {"kind": "row", "children": [
        {"kind": "heading", "bind": "homeTeam"},
        {"kind": "heading", "bind": "homeScore"},
        {"kind": "text", "value": ":", "style": "muted"},
        {"kind": "heading", "bind": "awayScore"},
        {"kind": "heading", "bind": "awayTeam"}
      ]},
      {"kind": "badge", "bind": "minute"},
      {"kind": "progress", "label": "Home possession %", "bind": "possession", "max": 100},
      {"kind": "checklist", "bind": "scorers"}
    ]
  },
  "fallback": {
    "kind": "column",
    "children": [
      {"kind": "heading", "bind": "$item.headline"},
      {"kind": "keyValue", "label": "Home", "bind": "homeTeam"},
      {"kind": "keyValue", "label": "Away", "bind": "awayTeam"}
    ]
  },
  "labels": ["sport"],
  "sample": {
    "homeTeam": "Legia",
    "awayTeam": "Lech",
    "homeScore": 2,
    "awayScore": 1,
    "minute": "78'",
    "possession": 57,
    "scorers": [
      {"label": "Home striker 23'", "done": true},
      {"label": "Away winger 51'", "done": true},
      {"label": "Home captain 78'", "done": true}
    ]
  }
}"##;

/// Definitions shipped with rustyfeed, seeded approved. Both are
/// valid per [`parse_definition`] and carry sample data.
pub fn builtin_definitions() -> Vec<Json> {
    vec![parse_json(PRICE_CARD), parse_json(MATCH_RESULT)]
}
