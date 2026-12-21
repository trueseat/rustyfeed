//! Declarative component composition tests: definition parsing
//! bounds, data validation, resolution, the publish gate,
//! propose/approve, bundle import, persistence and dispatch.

use rustyfeed_core::compose::{
    builtin_definitions, node_count, parse_definition, resolve, resolve_fallback, validate_data,
    ComposeError, ResolvedNode, PRIMITIVES,
};
use rustyfeed_core::date::parse_date;
use rustyfeed_core::json::{self, Json};
use rustyfeed_core::ontology::{parse_item, AgentStore, Guideline, Outcome};
use std::collections::BTreeMap;

const TZ: i32 = 60;

fn now() -> i64 {
    parse_date("2026-12-21T12:00:00+01:00", TZ)
}

fn new_store() -> AgentStore {
    AgentStore::new(Guideline::default_guideline(
        vec!["technologia".to_string()],
    ))
}

fn obj(pairs: Vec<(&str, Json)>) -> Json {
    let mut map = BTreeMap::new();
    for (key, value) in pairs {
        map.insert(key.to_string(), value);
    }
    Json::Obj(map)
}

fn s(text: &str) -> Json {
    Json::Str(text.to_string())
}

fn set_field(v: &mut Json, key: &str, value: Json) {
    if let Json::Obj(map) = v {
        map.insert(key.to_string(), value);
    }
}

fn remove_field(v: &mut Json, key: &str) {
    if let Json::Obj(map) = v {
        map.remove(key);
    }
}

fn compose_codes(errors: &[ComposeError]) -> Vec<String> {
    errors.iter().map(|e| e.code.clone()).collect()
}

fn outcome_codes(outcome: &Outcome) -> Vec<String> {
    match outcome {
        Outcome::Reject { errors } => errors.iter().map(|e| e.code.clone()).collect(),
        _ => Vec::new(),
    }
}

/// A valid custom definition exercising most slot kinds.
fn weather_definition() -> Json {
    json::parse(
        r##"{
          "$type": "rf:ComponentDefinition",
          "id": "urn:rf:component:x-acme:WeatherCard:1",
          "name": "x-acme:WeatherCard",
          "version": 1,
          "title": "Weather card",
          "description": "City, temperature and hourly series.",
          "slots": [
            {"name": "city", "type": "string", "required": true},
            {"name": "temp", "type": "number", "required": true},
            {"name": "note", "type": "string", "required": false},
            {"name": "hourly", "type": "series", "required": false},
            {"name": "tasks", "type": "checklist", "required": false},
            {"name": "link", "type": "url", "required": false}
          ],
          "template": {"kind": "column", "children": [
            {"kind": "heading", "bind": "city"},
            {"kind": "text", "bind": "temp", "suffix": " °C", "style": "accent"},
            {"kind": "chartLite", "label": "Hourly", "bind": "hourly"},
            {"kind": "checklist", "bind": "tasks"},
            {"kind": "divider"},
            {"kind": "action", "label": "Open source", "action": "openSource"}
          ]},
          "fallback": {"kind": "column", "children": [
            {"kind": "heading", "bind": "$item.headline"},
            {"kind": "keyValue", "label": "City", "bind": "city"}
          ]},
          "labels": ["weather"],
          "sample": {"city": "Warszawa", "temp": 3, "hourly": [1, 2, 3]}
        }"##,
    )
}

fn item_with_component(id: &str, component: Json) -> Json {
    let mut item = json::parse(&format!(
        r#"{{"$type":"rf:Post","id":"{id}","schemaVersion":1,
            "catalogId":"rustyfeed:catalog/v1","headline":"Component item {id}",
            "abstract":"Abstract text",
            "url":"https://example.org/{id}",
            "container":{{"$type":"rf:Container","name":"example","service":"example"}},
            "publishedAt":"2026-12-21T11:30:00+01:00",
            "provenance":{{"kind":"source"}},
            "ranking":{{"category":"custom"}},
            "actions":["openSource","save","whyShown"]}}"#
    ));
    set_field(&mut item, "component", component);
    item
}

fn collect_texts(node: &ResolvedNode, out: &mut Vec<String>) {
    match node {
        ResolvedNode::Text { text, .. }
        | ResolvedNode::Heading { text }
        | ResolvedNode::Badge { text } => out.push(text.clone()),
        ResolvedNode::KeyValue { label, value } => {
            out.push(label.clone());
            out.push(value.clone());
        }
        ResolvedNode::Row { children }
        | ResolvedNode::Column { children }
        | ResolvedNode::Stack { children } => {
            for child in children {
                collect_texts(child, out);
            }
        }
        _ => {}
    }
}

fn texts(node: &ResolvedNode) -> Vec<String> {
    let mut out = Vec::new();
    collect_texts(node, &mut out);
    out
}

// ---------------------------------------------------------------- builtins + resolve

#[test]
fn builtins_valid_and_seeded_approved() {
    let builtins = builtin_definitions();
    assert_eq!(builtins.len(), 2);
    let names: Vec<String> = builtins
        .iter()
        .map(|raw| {
            let def = parse_definition(raw).expect("builtin definition must parse");
            assert_eq!(def.version, 1);
            assert!(validate_data(&def, &def.sample).is_empty());
            def.name
        })
        .collect();
    assert_eq!(
        names,
        vec!["x-rustyfeed:PriceCard", "x-rustyfeed:MatchResult"]
    );

    let store = new_store();
    for name in &names {
        assert!(store.approved_definition(name, 1).is_some(), "{name}");
    }
    assert!(store
        .components
        .iter()
        .all(|c| c.status == "approved" && c.caller == "builtin"));
    assert!(store.proposed_components().is_empty());
}

#[test]
fn resolve_price_card_with_sample() {
    let def = parse_definition(&builtin_definitions()[0]).unwrap();
    let item = json::parse(r#"{"headline":"Headphones deal","abstract":"Cheaper now"}"#);
    let node = resolve(&def, &def.sample, &item).unwrap();
    assert_eq!(node_count(&node), 9);
    let texts = texts(&node);
    assert!(texts.contains(&"Example headphones".to_string()));
    assert!(texts.contains(&"-19%".to_string()));
    assert!(texts.contains(&"1 299 zł".to_string()));
    assert!(texts.contains(&"(1 599 zł)".to_string()));
    assert!(texts.contains(&"example.org".to_string()));
    match &node {
        ResolvedNode::Column { children } => {
            assert!(matches!(
                &children[2],
                ResolvedNode::ChartLite { values, .. } if values == &vec![1599.0, 1499.0, 1399.0, 1299.0]
            ));
            assert!(matches!(
                &children[4],
                ResolvedNode::Action { action, .. } if action == "openSource"
            ));
        }
        other => panic!("expected column, got {other:?}"),
    }
}

#[test]
fn resolve_match_result_with_sample() {
    let def = parse_definition(&builtin_definitions()[1]).unwrap();
    let item = json::parse(r#"{"headline":"Legia vs Lech"}"#);
    let node = resolve(&def, &def.sample, &item).unwrap();
    let texts = texts(&node);
    for expected in ["Legia", "2", ":", "1", "Lech", "78'"] {
        assert!(texts.contains(&expected.to_string()), "missing {expected}");
    }
    match &node {
        ResolvedNode::Column { children } => {
            match &children[2] {
                ResolvedNode::Progress { fraction, .. } => {
                    assert!((fraction - 0.57).abs() < 1e-9)
                }
                other => panic!("expected progress, got {other:?}"),
            }
            match &children[3] {
                ResolvedNode::Checklist { items } => {
                    assert_eq!(items.len(), 3);
                    assert!(items.iter().all(|(_, done)| *done));
                }
                other => panic!("expected checklist, got {other:?}"),
            }
        }
        other => panic!("expected column, got {other:?}"),
    }
}

#[test]
fn resolve_missing_optional_slots_and_fallback() {
    let def = parse_definition(&builtin_definitions()[0]).unwrap();
    let data = json::parse(r#"{"product":"Thing","price":"10 zł"}"#);
    let item = json::parse(r#"{"headline":"Thing deal","abstract":"Abstract here"}"#);
    let node = resolve(&def, &data, &item).unwrap();
    let texts = texts(&node);
    // Missing optional discount/oldPrice resolve empty, no stray parens.
    assert!(texts.contains(&String::new()));
    assert!(!texts.iter().any(|t| t.contains('(')));
    match &node {
        ResolvedNode::Column { children } => {
            assert!(matches!(
                &children[2],
                ResolvedNode::ChartLite { values, .. } if values.is_empty()
            ));
        }
        other => panic!("expected column, got {other:?}"),
    }

    let fallback = resolve_fallback(&def, &data, &item).unwrap();
    let texts = self::texts(&fallback);
    assert!(texts.contains(&"Thing deal".to_string()));
    assert!(texts.contains(&"Price: 10 zł".to_string()));
    assert!(texts.contains(&"Abstract here".to_string()));
}

#[test]
fn resolve_progress_clamps_and_defaults_max() {
    let mut raw = weather_definition();
    set_field(
        &mut raw,
        "template",
        json::parse(r#"{"kind":"progress","label":"Fill","bind":"temp"}"#),
    );
    let def = parse_definition(&raw).unwrap();
    let item = obj(vec![]);
    let fraction = |temp: f64| match resolve(
        &def,
        &obj(vec![("city", s("X")), ("temp", Json::Num(temp))]),
        &item,
    )
    .unwrap()
    {
        ResolvedNode::Progress { fraction, .. } => fraction,
        other => panic!("expected progress, got {other:?}"),
    };
    assert_eq!(fraction(0.25), 0.25); // value <= 1 -> max 1
    assert_eq!(fraction(50.0), 0.5); // value > 1 -> max 100
    assert_eq!(fraction(150.0), 1.0); // clamped
    assert_eq!(fraction(-5.0), 0.0); // clamped
}

// ---------------------------------------------------------------- parse bounds

fn nested_template(containers: usize) -> Json {
    let mut node = json::parse(r#"{"kind":"text","value":"leaf"}"#);
    for _ in 0..containers {
        node = obj(vec![
            ("kind", s("column")),
            ("children", Json::Arr(vec![node])),
        ]);
    }
    node
}

#[test]
fn parse_bounds_depth_nodes_children_slots() {
    // Depth: 5 containers + leaf = depth 6, allowed; 6 + leaf = 7, rejected.
    let mut raw = weather_definition();
    set_field(&mut raw, "template", nested_template(5));
    assert!(parse_definition(&raw).is_ok());
    set_field(&mut raw, "template", nested_template(6));
    let errors = parse_definition(&raw).unwrap_err();
    assert!(compose_codes(&errors).contains(&"too_deep".to_string()));

    // Children: 17 in one container.
    let mut raw = weather_definition();
    let children: Vec<Json> = (0..17)
        .map(|_| json::parse(r#"{"kind":"divider"}"#))
        .collect();
    set_field(
        &mut raw,
        "template",
        obj(vec![
            ("kind", s("column")),
            ("children", Json::Arr(children)),
        ]),
    );
    let errors = parse_definition(&raw).unwrap_err();
    assert!(compose_codes(&errors).contains(&"too_many".to_string()));

    // Total nodes: column + 16 rows x (row + 4 leaves) = 81 > 64.
    let mut raw = weather_definition();
    let rows: Vec<Json> = (0..16)
        .map(|_| {
            obj(vec![
                ("kind", s("row")),
                (
                    "children",
                    Json::Arr(
                        (0..4)
                            .map(|_| json::parse(r#"{"kind":"divider"}"#))
                            .collect(),
                    ),
                ),
            ])
        })
        .collect();
    set_field(
        &mut raw,
        "template",
        obj(vec![("kind", s("column")), ("children", Json::Arr(rows))]),
    );
    let errors = parse_definition(&raw).unwrap_err();
    assert!(compose_codes(&errors).contains(&"too_many_nodes".to_string()));

    // Slots: 25 > 24, and duplicate slot names.
    let mut raw = weather_definition();
    let slots: Vec<Json> = (0..25)
        .map(|i| {
            obj(vec![
                ("name", s(&format!("slot{i}"))),
                ("type", s("string")),
                ("required", Json::Bool(false)),
            ])
        })
        .collect();
    set_field(&mut raw, "slots", Json::Arr(slots));
    set_field(
        &mut raw,
        "template",
        json::parse(r#"{"kind":"text","value":"x"}"#),
    );
    set_field(
        &mut raw,
        "fallback",
        json::parse(r#"{"kind":"text","value":"x"}"#),
    );
    remove_field(&mut raw, "sample");
    let errors = parse_definition(&raw).unwrap_err();
    assert!(compose_codes(&errors).contains(&"too_many".to_string()));

    let mut raw = weather_definition();
    let mut slots = raw.get("slots").unwrap().as_list().unwrap().clone();
    slots.push(slots[0].clone());
    set_field(&mut raw, "slots", Json::Arr(slots));
    let errors = parse_definition(&raw).unwrap_err();
    assert!(compose_codes(&errors).contains(&"duplicate_slot".to_string()));
}

#[test]
fn parse_rejects_scripts_unknown_kind_missing_fallback_bad_name() {
    // Script field inside a node.
    let mut raw = weather_definition();
    let mut template = raw.get("template").unwrap().clone();
    if let Json::Obj(map) = &mut template {
        if let Some(Json::Arr(children)) = map.get_mut("children") {
            set_field(&mut children[0], "script", s("alert(1)"));
        }
    }
    set_field(&mut raw, "template", template);
    let errors = parse_definition(&raw).unwrap_err();
    assert!(compose_codes(&errors).contains(&"unknown_field".to_string()));

    // Script field at the top level.
    let mut raw = weather_definition();
    set_field(&mut raw, "script", s("alert(1)"));
    let errors = parse_definition(&raw).unwrap_err();
    assert!(compose_codes(&errors).contains(&"unknown_field".to_string()));

    // Unknown primitive kind.
    let mut raw = weather_definition();
    set_field(
        &mut raw,
        "template",
        json::parse(r#"{"kind":"video","bind":"city"}"#),
    );
    let errors = parse_definition(&raw).unwrap_err();
    assert!(compose_codes(&errors).contains(&"unknown_kind".to_string()));

    // Missing fallback is fatal.
    let mut raw = weather_definition();
    remove_field(&mut raw, "fallback");
    let errors = parse_definition(&raw).unwrap_err();
    assert!(errors
        .iter()
        .any(|e| e.code == "missing_field" && e.path == "$.fallback"));

    // Bad names and versions.
    for bad in [
        "WeatherCard",
        "x-Acme:WeatherCard",
        "rf:weatherCard",
        "x-acme:",
    ] {
        let mut raw = weather_definition();
        set_field(&mut raw, "name", s(bad));
        let errors = parse_definition(&raw).unwrap_err();
        assert!(
            compose_codes(&errors).contains(&"invalid_name".to_string()),
            "{bad}"
        );
    }
    for bad_version in [0.0, 1000.0, 1.5] {
        let mut raw = weather_definition();
        set_field(&mut raw, "version", Json::Num(bad_version));
        assert!(parse_definition(&raw).is_err(), "{bad_version}");
    }

    // Undeclared slot bind, bind+value, http image, unknown action, HTML literal.
    let cases = [
        r#"{"kind":"text","bind":"nope"}"#,
        r#"{"kind":"text","bind":"city","value":"x"}"#,
        r#"{"kind":"image","value":"http://example.org/x.png"}"#,
        r#"{"kind":"action","label":"Go","action":"launchMissiles"}"#,
        r#"{"kind":"text","value":"<b>bold</b>"}"#,
        r#"{"kind":"chartLite","bind":"city"}"#,
    ];
    for template in cases {
        let mut raw = weather_definition();
        set_field(&mut raw, "template", json::parse(template));
        assert!(parse_definition(&raw).is_err(), "{template}");
    }

    // Overlong literal string.
    let mut raw = weather_definition();
    set_field(
        &mut raw,
        "template",
        obj(vec![("kind", s("text")), ("value", s(&"x".repeat(501)))]),
    );
    let errors = parse_definition(&raw).unwrap_err();
    assert!(compose_codes(&errors).contains(&"too_long".to_string()));

    // Sample data must validate against the slots.
    let mut raw = weather_definition();
    set_field(&mut raw, "sample", json::parse(r#"{"city":"Warszawa"}"#));
    let errors = parse_definition(&raw).unwrap_err();
    assert!(errors.iter().any(|e| e.path == "$.sample.temp"));
}

// ---------------------------------------------------------------- data validation

#[test]
fn validate_data_type_errors() {
    let def = parse_definition(&weather_definition()).unwrap();
    let ok = json::parse(
        r#"{"city":"Warszawa","temp":3,"hourly":[1,2],"tasks":["a",{"label":"b","done":true}],"link":"https://example.org","_ext":1}"#,
    );
    assert!(validate_data(&def, &ok).is_empty());

    let cases: Vec<(Json, &str)> = vec![
        (json::parse(r#"{"temp":3}"#), "missing_field"),
        (json::parse(r#"{"city":3,"temp":3}"#), "invalid_type"),
        (json::parse(r#"{"city":"X","temp":"3"}"#), "invalid_type"),
        (
            json::parse(r#"{"city":"X","temp":3,"bogus":1}"#),
            "unknown_field",
        ),
        (
            json::parse(r#"{"city":"X","temp":3,"link":"http://example.org"}"#),
            "invalid_url",
        ),
        (
            json::parse(r#"{"city":"X","temp":3,"hourly":[1,"2"]}"#),
            "invalid_type",
        ),
        (
            json::parse(r#"{"city":"X","temp":3,"tasks":[{"done":true}]}"#),
            "missing_field",
        ),
    ];
    for (data, code) in cases {
        let errors = validate_data(&def, &data);
        assert!(
            compose_codes(&errors).contains(&code.to_string()),
            "{data:?} -> {errors:?}"
        );
    }

    // Bounds: series 33, checklist 21, string 1001 chars.
    let mut data = json::parse(r#"{"city":"X","temp":3}"#);
    set_field(
        &mut data,
        "hourly",
        Json::Arr((0..33).map(|i| Json::Num(i as f64)).collect()),
    );
    assert!(compose_codes(&validate_data(&def, &data)).contains(&"too_many".to_string()));
    set_field(&mut data, "hourly", Json::Arr(vec![Json::Num(1.0)]));
    set_field(
        &mut data,
        "tasks",
        Json::Arr((0..21).map(|_| s("task")).collect()),
    );
    assert!(compose_codes(&validate_data(&def, &data)).contains(&"too_many".to_string()));
    set_field(&mut data, "tasks", Json::Arr(vec![]));
    set_field(&mut data, "city", s(&"x".repeat(1001)));
    assert!(compose_codes(&validate_data(&def, &data)).contains(&"too_long".to_string()));

    // Non-object data.
    assert!(!validate_data(&def, &Json::Arr(vec![])).is_empty());
}

// ---------------------------------------------------------------- gate

#[test]
fn gate_unknown_component_with_fallback_publishes_labelled() {
    let mut store = new_store();
    let item = item_with_component(
        "unknown-fallback",
        json::parse(
            r#"{"definition":"x-acme:Nope","version":1,"data":{},
                "fallback":{"headline":"Fallback headline","text":"Fallback text"}}"#,
        ),
    );
    // fallback_text prefers text over headline.
    let parsed = parse_item(&item, TZ).unwrap();
    let component = parsed.component.as_ref().unwrap();
    assert_eq!(component.definition, "x-acme:Nope");
    assert_eq!(component.fallback_text, "Fallback text");

    let (outcome, id) = store.publish(&item, now(), TZ, "agent:test", &[], &[]);
    assert_eq!(outcome.status_str(), "published");
    assert!(outcome.labels().contains(&"component-fallback".to_string()));
    let why = store.why_shown(&id);
    assert!(
        why.iter()
            .any(|line| line.contains("x-acme:Nope") && line.contains("fallback")),
        "{why:?}"
    );
}

#[test]
fn gate_unknown_component_without_fallback_rejects() {
    let mut store = new_store();
    let item = item_with_component(
        "unknown-nofallback",
        json::parse(r#"{"definition":"x-acme:Nope","version":1,"data":{}}"#),
    );
    let (outcome, _) = store.publish(&item, now(), TZ, "agent:test", &[], &[]);
    assert_eq!(outcome.status_str(), "rejected");
    assert!(outcome_codes(&outcome).contains(&"unknown_component".to_string()));

    // Headline-only fallback is enough.
    let item = item_with_component(
        "unknown-headline-fallback",
        json::parse(
            r#"{"definition":"x-acme:Nope","version":2,"data":{},
                "fallback":{"headline":"Only headline"}}"#,
        ),
    );
    let (outcome, _) = store.publish(&item, now(), TZ, "agent:test", &[], &[]);
    assert_eq!(outcome.status_str(), "published");
    assert!(outcome.labels().contains(&"component-fallback".to_string()));
}

#[test]
fn gate_approved_component_validates_data() {
    let mut store = new_store();
    let good = item_with_component(
        "price-good",
        json::parse(
            r#"{"definition":"x-rustyfeed:PriceCard","version":1,
                "data":{"product":"Thing","price":"10 zł"}}"#,
        ),
    );
    let (outcome, id) = store.publish(&good, now(), TZ, "agent:test", &[], &[]);
    assert_eq!(outcome.status_str(), "published");
    assert!(!outcome.labels().contains(&"component-fallback".to_string()));
    assert!(store
        .why_shown(&id)
        .iter()
        .any(|line| line.contains("x-rustyfeed:PriceCard v1 (approved")));

    let bad = item_with_component(
        "price-bad",
        json::parse(
            r#"{"definition":"x-rustyfeed:PriceCard","version":1,
                "data":{"product":"Thing","price":10,"bogus":true},
                "fallback":{"text":"even with fallback, approved data must validate"}}"#,
        ),
    );
    let (outcome, _) = store.publish(&bad, now(), TZ, "agent:test", &[], &[]);
    assert_eq!(outcome.status_str(), "rejected");
    assert!(outcome_codes(&outcome)
        .iter()
        .all(|code| code == "invalid_component_data"));
}

#[test]
fn parse_item_component_shape_errors() {
    let cases = [
        r#"{"definition":"Nope","version":1,"data":{}}"#,
        r#"{"definition":"x-acme:Nope","version":0,"data":{}}"#,
        r#"{"definition":"x-acme:Nope","version":1,"data":[]}"#,
        r#"{"definition":"x-acme:Nope","version":1,"data":{},"script":"x"}"#,
        r#"{"definition":"x-acme:Nope","version":1,"fallback":{"html":"<b>x</b>"}}"#,
    ];
    for (i, component) in cases.iter().enumerate() {
        let item = item_with_component(&format!("shape-{i}"), json::parse(component));
        assert!(parse_item(&item, TZ).is_err(), "{component}");
    }
}

// ---------------------------------------------------------------- propose / approve

#[test]
fn propose_approve_reject_flow() {
    let mut store = new_store();
    let definition = weather_definition();

    let (status, errors) = store.propose_component(&definition, "agent:test", now());
    assert_eq!(status, "proposed");
    assert!(errors.is_empty());
    assert!(store.approved_definition("x-acme:WeatherCard", 1).is_none());
    assert_eq!(store.proposed_components().len(), 1);

    // Duplicate proposal (already proposed) is rejected.
    let (status, errors) = store.propose_component(&definition, "agent:test", now());
    assert_eq!(status, "rejected");
    assert_eq!(errors[0].code, "duplicate_component");

    // Invalid definition is rejected with structured errors, not stored.
    let mut invalid = weather_definition();
    set_field(&mut invalid, "name", s("x-acme:OtherCard"));
    remove_field(&mut invalid, "fallback");
    let (status, errors) = store.propose_component(&invalid, "agent:test", now());
    assert_eq!(status, "rejected");
    assert!(!errors.is_empty());
    assert_eq!(store.proposed_components().len(), 1);

    // Before approval an item renders on fallback only.
    let item = item_with_component(
        "weather-before",
        json::parse(
            r#"{"definition":"x-acme:WeatherCard","version":1,
                "data":{"city":"Warszawa","temp":3},
                "fallback":{"text":"Weather fallback"}}"#,
        ),
    );
    let (outcome, _) = store.publish(&item, now(), TZ, "agent:test", &[], &[]);
    assert!(outcome.labels().contains(&"component-fallback".to_string()));

    // Approve: now the definition renders and data is validated.
    assert!(store.approve_component("x-acme:WeatherCard", 1, now()));
    assert!(!store.approve_component("x-acme:WeatherCard", 1, now()));
    assert!(store.approved_definition("x-acme:WeatherCard", 1).is_some());
    assert!(store.proposed_components().is_empty());

    // Rejecting an approved component disables it; re-proposal works.
    assert!(store.reject_component("x-acme:WeatherCard", 1, now()));
    assert!(store.approved_definition("x-acme:WeatherCard", 1).is_none());
    assert!(!store.reject_component("x-acme:WeatherCard", 1, now()));
    let (status, _) = store.propose_component(&definition, "agent:test", now());
    assert_eq!(status, "proposed");

    // Paused store rejects proposals.
    store.paused = true;
    let mut other = weather_definition();
    set_field(&mut other, "name", s("x-acme:OtherCard"));
    let (status, errors) = store.propose_component(&other, "agent:test", now());
    assert_eq!(status, "rejected");
    assert_eq!(errors[0].code, "paused");
}

// ---------------------------------------------------------------- bundle + persistence

#[test]
fn bundle_import_proposes_component_never_approves() {
    let mut store = new_store();
    let item = item_with_component(
        "weather-bundle",
        json::parse(
            r#"{"definition":"x-acme:WeatherCard","version":1,
                "data":{"city":"Warszawa","temp":3},
                "fallback":{"text":"Weather fallback"}}"#,
        ),
    );
    let bundle = obj(vec![(
        "@graph",
        Json::Arr(vec![weather_definition(), item]),
    )]);
    let summary = store.import_bundle(&bundle, now(), TZ, "agent:test", &[], &[]);
    assert_eq!(summary.get("componentsProposed"), Some(&Json::Num(1.0)));
    assert_eq!(summary.get("published"), Some(&Json::Num(1.0)));
    let results = summary.get("results").unwrap().as_list().unwrap();
    assert_eq!(results[0].get("status"), Some(&s("proposed")));
    assert_eq!(results[0].get("name"), Some(&s("x-acme:WeatherCard")));
    // Proposed, not approved: the bundled item published on fallback.
    assert!(store.approved_definition("x-acme:WeatherCard", 1).is_none());
    assert_eq!(store.proposed_components().len(), 1);

    // An invalid definition in a bundle is rejected and counted.
    let mut invalid = weather_definition();
    set_field(&mut invalid, "name", s("x-acme:BrokenCard"));
    remove_field(&mut invalid, "template");
    let summary = store.import_bundle(&Json::Arr(vec![invalid]), now(), TZ, "agent:test", &[], &[]);
    assert_eq!(summary.get("componentsProposed"), Some(&Json::Num(0.0)));
    assert_eq!(summary.get("rejected"), Some(&Json::Num(1.0)));
    let results = summary.get("results").unwrap().as_list().unwrap();
    assert_eq!(results[0].get("status"), Some(&s("rejected")));
}

#[test]
fn persistence_roundtrip_and_old_store_seeding() {
    let mut store = new_store();
    let (status, _) = store.propose_component(&weather_definition(), "agent:test", now());
    assert_eq!(status, "proposed");
    assert!(store.approve_component("x-acme:WeatherCard", 1, now()));
    let item = item_with_component(
        "weather-persist",
        json::parse(
            r#"{"definition":"x-acme:WeatherCard","version":1,
                "data":{"city":"Warszawa","temp":3}}"#,
        ),
    );
    let (outcome, _) = store.publish(&item, now(), TZ, "agent:test", &[], &[]);
    assert_eq!(outcome.status_str(), "published");

    let restored = AgentStore::from_json(&store.to_json(), TZ).unwrap();
    assert!(restored
        .approved_definition("x-acme:WeatherCard", 1)
        .is_some());
    assert!(restored
        .approved_definition("x-rustyfeed:PriceCard", 1)
        .is_some());
    let stored = &restored.items[0].item;
    let component = stored.component.as_ref().unwrap();
    assert_eq!(component.definition, "x-acme:WeatherCard");
    assert_eq!(component.data.get("city"), Some(&s("Warszawa")));

    // Old store without a components key upgrades with seeded builtins.
    let mut old = store.to_json();
    remove_field(&mut old, "components");
    let restored = AgentStore::from_json(&old, TZ).unwrap();
    assert!(restored
        .approved_definition("x-rustyfeed:PriceCard", 1)
        .is_some());
    assert!(restored
        .approved_definition("x-rustyfeed:MatchResult", 1)
        .is_some());
    assert!(restored
        .approved_definition("x-acme:WeatherCard", 1)
        .is_none());

    // A rejected builtin stays rejected across persistence (not reseeded).
    let mut store = new_store();
    assert!(store.reject_component("x-rustyfeed:PriceCard", 1, now()));
    let restored = AgentStore::from_json(&store.to_json(), TZ).unwrap();
    assert!(restored
        .approved_definition("x-rustyfeed:PriceCard", 1)
        .is_none());
    assert!(restored
        .components
        .iter()
        .any(|c| c.definition.name == "x-rustyfeed:PriceCard" && c.status == "rejected"));
}

// ---------------------------------------------------------------- dispatch

fn dispatch(store: &mut AgentStore, method: &str, params: Json) -> Json {
    let request = obj(vec![
        ("jsonrpc", s("2.0")),
        ("id", Json::Num(1.0)),
        ("method", s(method)),
        ("params", params),
    ]);
    let response = store.dispatch(&request, now(), TZ, "agent:test", &[], &[], &[]);
    response
        .get("result")
        .and_then(|r| r.get("structuredContent"))
        .cloned()
        .unwrap_or_else(|| panic!("no structuredContent in {response:?}"))
}

#[test]
fn dispatch_list_propose_describe_resources() {
    let mut store = new_store();

    let listed = dispatch(&mut store, "feed.list_components", obj(vec![]));
    let components = listed.get("components").unwrap().as_list().unwrap();
    assert_eq!(components.len(), 2);
    assert!(components
        .iter()
        .all(|c| c.get("status") == Some(&s("approved")) && c.get("definition").is_some()));
    assert!(components[0].get("slots").is_some());
    assert!(components[0].get("labels").is_some());

    let proposed = dispatch(
        &mut store,
        "feed.propose_component",
        obj(vec![("definition", weather_definition())]),
    );
    assert_eq!(proposed.get("status"), Some(&s("proposed")));
    assert_eq!(proposed.get("name"), Some(&s("x-acme:WeatherCard")));

    let listed = dispatch(&mut store, "feed.list_components", obj(vec![]));
    let components = listed.get("components").unwrap().as_list().unwrap();
    assert_eq!(components.len(), 3);
    let weather = components
        .iter()
        .find(|c| c.get("name") == Some(&s("x-acme:WeatherCard")))
        .unwrap();
    assert_eq!(weather.get("status"), Some(&s("proposed")));
    assert!(weather.get("definition").is_none());

    let described = dispatch(&mut store, "agent.describe", obj(vec![]));
    let tools = described.get("tools").unwrap().as_list().unwrap();
    let tool_names: Vec<String> = tools
        .iter()
        .filter_map(|t| match t.get("name") {
            Some(Json::Str(name)) => Some(name.clone()),
            _ => None,
        })
        .collect();
    assert!(tool_names.contains(&"feed.propose_component".to_string()));
    assert!(tool_names.contains(&"feed.list_components".to_string()));
    let capabilities = described.get("capabilities").unwrap();
    assert_eq!(
        capabilities
            .get("primitives")
            .unwrap()
            .as_list()
            .unwrap()
            .len(),
        PRIMITIVES.len()
    );
    assert_eq!(capabilities.get("maxDepth"), Some(&Json::Num(6.0)));
    assert_eq!(capabilities.get("maxNodes"), Some(&Json::Num(64.0)));
    assert!(capabilities.get("actions").is_some());
    let resources = described.get("resources").unwrap().as_list().unwrap();
    let uris: Vec<String> = resources
        .iter()
        .filter_map(|r| match r.get("uri") {
            Some(Json::Str(uri)) => Some(uri.clone()),
            _ => None,
        })
        .collect();
    assert!(uris.contains(&"components://registry".to_string()));
    assert!(uris.contains(&"capabilities://renderer".to_string()));

    let registry = dispatch(
        &mut store,
        "resources/read",
        obj(vec![("uri", s("components://registry"))]),
    );
    assert_eq!(
        registry
            .get("content")
            .unwrap()
            .get("components")
            .unwrap()
            .as_list()
            .unwrap()
            .len(),
        3
    );
    let renderer = dispatch(
        &mut store,
        "resources/read",
        obj(vec![("uri", s("capabilities://renderer"))]),
    );
    let content = renderer.get("content").unwrap();
    assert_eq!(
        content.get("primitives").unwrap().as_list().unwrap().len(),
        PRIMITIVES.len()
    );
    let approved_names = content
        .get("approvedComponentNames")
        .unwrap()
        .as_list()
        .unwrap();
    assert!(approved_names.contains(&s("x-rustyfeed:PriceCard")));

    // The build_feed prompt contract mentions component composition.
    let prompt = dispatch(
        &mut store,
        "prompts/get",
        obj(vec![("name", s("build_feed"))]),
    );
    let text = json::stringify(&prompt);
    assert!(text.contains("feed.propose_component"), "{text}");
    assert!(text.contains("component-fallback") || text.contains("fallback text"));
}
