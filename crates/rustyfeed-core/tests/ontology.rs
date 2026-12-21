//! Ontology feed spec v1 core tests. Example items are embedded
//! verbatim from docs/spec/examples/.

use rustyfeed_core::date::parse_date;
use rustyfeed_core::json::{self, Json};
use rustyfeed_core::model::Category;
use rustyfeed_core::ontology::{
    iso_from_ms, parse_item, source_item_to_typed, AgentStore, Guideline, Outcome, CATALOG_ID,
    ITEM_TYPES, SCHEMA_VERSION,
};
use rustyfeed_core::FeedItem;

const DIGEST: &str = r##"{
  "$type": "rf:Digest",
  "id": "urn:rf:item:digest-2026-12-21-12",
  "schemaVersion": 1,
  "catalogId": "rustyfeed:catalog/v1",
  "headline": "Poranny digest: technologie",
  "abstract": "Trzy wątki z ostatnich 6 godzin…",
  "language": "pl",
  "publishedAt": "2026-12-21T12:00:00+01:00",
  "generatedAt": "2026-12-21T12:00:00+01:00",
  "expiresAt": "2026-12-22T12:00:00+01:00",
  "concepts": [
    {
      "label": "technologia",
      "scheme": "followed"
    }
  ],
  "evidence": [
    {
      "url": "https://example.org/source",
      "title": "Źródło",
      "publisher": "example.org",
      "retrievedAt": "2026-12-21T11:55:00+01:00",
      "relation": "supports",
      "primary": true
    }
  ],
  "confidence": "medium",
  "provenance": {
    "kind": "agent-generated",
    "agentId": "agent:adam-main",
    "guideline": {
      "id": "guideline:adam-main",
      "version": 3,
      "hash": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    },
    "derivedFrom": [
      {
        "id": "urn:rf:item:wykop-entry-123",
        "url": "https://wykop.pl/wpis/123"
      }
    ],
    "signatureStatus": "unsigned"
  },
  "ranking": {
    "category": "agent",
    "reasons": [
      "guideline digest slot"
    ]
  },
  "actions": [
    "save",
    "dismiss",
    "whyShown",
    "report"
  ]
}"##;
const CLAIM: &str = r##"{
  "$type": "rf:Claim",
  "id": "urn:rf:item:claim-1",
  "schemaVersion": 1,
  "catalogId": "rustyfeed:catalog/v1",
  "headline": "Twierdzenie do zweryfikowania",
  "language": "pl",
  "publishedAt": "2026-12-21T11:00:00+01:00",
  "expiresAt": "2026-12-28T11:00:00+01:00",
  "evidence": [
    {
      "url": "https://example.org/primary",
      "retrievedAt": "2026-12-21T11:30:00+01:00",
      "quote": "cytat",
      "relation": "contradicts",
      "primary": true
    }
  ],
  "confidence": "low",
  "provenance": {
    "kind": "agent-transformed",
    "agentId": "agent:adam-main",
    "guideline": {
      "id": "guideline:adam-main",
      "version": 3,
      "hash": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
    },
    "derivedFrom": [
      {
        "id": "urn:rf:item:source-1"
      }
    ],
    "signatureStatus": "unsigned"
  },
  "actions": [
    "openSource",
    "dismiss",
    "whyShown",
    "report"
  ]
}"##;
const POST: &str = r##"{
  "$type": "rf:Post",
  "id": "urn:rf:item:wykop-entry-123",
  "schemaVersion": 1,
  "catalogId": "rustyfeed:catalog/v1",
  "headline": "Krótki wpis z mikrobloga",
  "text": "Treść wpisu…",
  "language": "pl",
  "url": "https://wykop.pl/wpis/123",
  "attributedTo": {
    "$type": "rf:Account",
    "name": "user",
    "service": "wykop"
  },
  "container": {
    "$type": "rf:Container",
    "name": "#technologia",
    "service": "wykop"
  },
  "publishedAt": "2026-12-21T10:00:00+01:00",
  "fetchedAt": "2026-12-21T10:05:00+01:00",
  "concepts": [
    {
      "label": "technologia",
      "scheme": "followed"
    }
  ],
  "provenance": {
    "kind": "source",
    "signatureStatus": "unsigned"
  },
  "ranking": {
    "category": "mikroblog",
    "matchedConcepts": [
      "technologia"
    ],
    "reasons": [
      "followed tag",
      "mikroblog before news"
    ]
  },
  "actions": [
    "openSource",
    "save",
    "dismiss",
    "muteTopic",
    "whyShown"
  ]
}"##;
const GUIDELINE: &str = r##"{
  "$type": "rf:Guideline",
  "id": "guideline:adam-main",
  "version": 3,
  "hash": "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
  "owner": "user",
  "scope": {
    "topics": [
      "technologia"
    ],
    "includeSources": [],
    "excludeSources": []
  },
  "catalogId": "rustyfeed:catalog/v1",
  "itemTypes": [
    "rf:Post",
    "rf:Article",
    "rf:Digest",
    "rf:Claim"
  ],
  "evidence": {
    "minCitations": 1,
    "primarySourcePreferred": true,
    "singleSourceLabel": true
  },
  "freshness": {
    "maxAgeHours": 24,
    "defaultTtlHours": 72
  },
  "quotas": {
    "perHour": 5,
    "perDay": 30,
    "maxSharePerSource": 0.3
  },
  "safety": {
    "sensitiveTopics": "quarantine",
    "advice": "label"
  },
  "approval": {
    "mode": "auto",
    "thresholds": {}
  },
  "ranking": {
    "mikroblogOverNews": true,
    "followedTagsFirst": true
  },
  "instructions": "Prefer mikroblog over news; followed tags over popular; cite primary sources; label single-source items."
}"##;
const SKELETON: &str = r##"{
  "$type": "rf:FeedWindow",
  "id": "window:6h",
  "filter": {
    "types": [
      "rf:Post",
      "rf:Article",
      "rf:Digest"
    ],
    "since": "2026-12-21T06:00:00+01:00",
    "until": "2026-12-21T12:00:00+01:00",
    "limit": 50
  },
  "entries": [
    {
      "item": "urn:rf:item:wykop-entry-123",
      "score": 0.91,
      "reasons": [
        "followed tag: technologia",
        "mikroblog before news",
        "age 2h"
      ]
    },
    {
      "item": "urn:rf:item:digest-2026-12-21-12",
      "score": 0.85,
      "reasons": [
        "agent digest under guideline v3"
      ]
    }
  ]
}"##;

const TZ: i32 = 60; // Europe/Warsaw winter offset, minutes east of UTC.

fn now() -> i64 {
    parse_date("2026-12-21T12:00:00+01:00", TZ)
}

fn new_store() -> AgentStore {
    AgentStore::new(Guideline::default_guideline(
        vec!["technologia".to_string()],
    ))
}

fn codes(outcome: &Outcome) -> Vec<String> {
    match outcome {
        Outcome::Reject { errors } => errors.iter().map(|e| e.code.clone()).collect(),
        _ => Vec::new(),
    }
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

fn post_json(id: &str, headline: &str, url: &str, container: &str) -> Json {
    json::parse(&format!(
        r#"{{"$type":"rf:Post","id":"{id}","schemaVersion":1,
            "catalogId":"rustyfeed:catalog/v1","headline":"{headline}",
            "url":"{url}",
            "container":{{"$type":"rf:Container","name":"{container}","service":"wykop"}},
            "publishedAt":"2026-12-21T11:30:00+01:00",
            "provenance":{{"kind":"source"}},
            "ranking":{{"category":"mikroblog"}},
            "actions":["openSource","save","whyShown"]}}"#
    ))
}

#[test]
fn examples_parse() {
    let digest = parse_item(&json::parse(DIGEST), TZ).unwrap();
    assert_eq!(digest.item_type, "rf:Digest");
    assert_eq!(digest.id, "urn:rf:item:digest-2026-12-21-12");
    assert_eq!(digest.evidence_count, 1);
    assert_eq!(digest.primary_evidence_count, 1);
    assert_eq!(digest.agent_id, "agent:adam-main");
    assert_eq!(digest.guideline_version, 3);
    assert_eq!(digest.source_label, "agent:adam-main");
    assert_eq!(
        digest.concepts,
        vec![("technologia".into(), "followed".into())]
    );
    assert!(digest.expires_ms > digest.published_ms);
    assert!(digest.generated_ms > 0);

    let claim = parse_item(&json::parse(CLAIM), TZ).unwrap();
    assert_eq!(claim.item_type, "rf:Claim");
    assert_eq!(claim.confidence, "low");

    let post = parse_item(&json::parse(POST), TZ).unwrap();
    assert_eq!(post.item_type, "rf:Post");
    assert_eq!(post.author, "user");
    assert_eq!(post.container, "#technologia");
    assert_eq!(post.source_label, "#technologia");
    assert_eq!(post.category, "mikroblog");

    let guideline = Guideline::from_json(&json::parse(GUIDELINE)).unwrap();
    assert_eq!(guideline.id, "guideline:adam-main");
    assert_eq!(guideline.version, 3);
    assert_eq!(guideline.topics, vec!["technologia".to_string()]);
    assert_eq!(guideline.item_types.len(), 4);
    assert_eq!(guideline.min_citations, 1);
    assert_eq!(guideline.max_age_hours, 24);
    assert_eq!(guideline.default_ttl_hours, 72);
    assert_eq!(guideline.per_hour, 5);
    assert_eq!(guideline.per_day, 30);
    assert_eq!(guideline.max_share_per_source, 0.3);
    assert_eq!(guideline.approval_mode, "auto");
    assert!(guideline.mikroblog_over_news);
    assert!(guideline.followed_tags_first);
    // Round-trip through to_json keeps the same fields.
    let again = Guideline::from_json(&guideline.to_json()).unwrap();
    assert_eq!(again, guideline);
    // Canonical string excludes the hash, is stable, and is JSON.
    let canonical = guideline.canonical_string();
    assert!(!canonical.contains(&guideline.hash));
    assert_eq!(canonical, guideline.canonical_string());
    assert!(json::parse(&canonical).as_map().is_some());
}

#[test]
fn default_guideline_shape() {
    let g = Guideline::default_guideline(vec!["technologia".to_string()]);
    assert_eq!(g.id, "guideline:adam-main");
    assert_eq!(g.version, 1);
    assert_eq!(g.hash.len(), 71);
    assert!(g.hash.starts_with("sha256:"));
    assert_eq!(g.item_types.len(), 13);
    assert_eq!(g.item_types.len(), ITEM_TYPES.len());
    assert_eq!(g.min_citations, 1);
    assert_eq!(g.max_age_hours, 24);
    assert_eq!(g.default_ttl_hours, 72);
    assert_eq!(g.per_hour, 20);
    assert_eq!(g.per_day, 100);
    assert_eq!(g.max_share_per_source, 0.3);
    assert_eq!(g.approval_mode, "auto");
    assert!(g.instructions.contains("mikroblog"));
    assert!(g.instructions.contains("primary"));
    assert!(g.instructions.contains("single-source"));
    assert_eq!(CATALOG_ID, "rustyfeed:catalog/v1");
    assert_eq!(SCHEMA_VERSION, 1);
}

#[test]
fn digest_publishes_with_labels() {
    let mut store = new_store();
    // Dry run first: publishes in preview, stores nothing.
    let preview = store.validate(&json::parse(DIGEST), now(), TZ, &[], &[]);
    assert_eq!(preview.status_str(), "published");
    assert!(store.items.is_empty());

    let (outcome, id) = store.publish(&json::parse(DIGEST), now(), TZ, "agent:adam-main", &[], &[]);
    assert_eq!(outcome.status_str(), "published");
    assert_eq!(id, "urn:rf:item:digest-2026-12-21-12");
    let labels = outcome.labels();
    assert!(labels.contains(&"single-source".to_string()), "{labels:?}");
    assert!(
        labels.contains(&"AI-generated, unsigned".to_string()),
        "{labels:?}"
    );
    assert_eq!(store.published_items(now()).len(), 1);
    assert_eq!(store.audit.len(), 1);
    assert!(store.audit[0].contains("feed.publish_item"));
    assert!(store.audit[0].contains("agent:adam-main"));
    // Outcome JSON is structured for the agent.
    let rendered = json::stringify(&outcome.to_json());
    assert!(rendered.contains("\"status\":\"published\""));
}

#[test]
fn claim_low_confidence_quarantines() {
    let mut store = new_store();
    let (outcome, id) = store.publish(&json::parse(CLAIM), now(), TZ, "agent:adam-main", &[], &[]);
    assert_eq!(outcome.status_str(), "quarantined");
    assert!(!id.is_empty());
    assert!(outcome
        .reasons()
        .iter()
        .any(|r| r.contains("low confidence")));
    assert_eq!(store.quarantined_items().len(), 1);
    assert!(store.published_items(now()).is_empty());
}

#[test]
fn missing_citation_rejects() {
    let mut store = new_store();
    let mut digest = json::parse(DIGEST);
    remove_field(&mut digest, "evidence");
    let (outcome, id) = store.publish(&digest, now(), TZ, "agent", &[], &[]);
    assert_eq!(outcome.status_str(), "rejected");
    assert!(id.is_empty());
    assert!(codes(&outcome).contains(&"missing_citation".to_string()));
    assert!(store.items.is_empty());
}

#[test]
fn duplicate_id_and_url_reject() {
    let mut store = new_store();
    let (_, _) = store.publish(&json::parse(POST), now(), TZ, "agent", &[], &[]);
    // Same item again: duplicate id (and URL).
    let (outcome, _) = store.publish(&json::parse(POST), now(), TZ, "agent", &[], &[]);
    assert_eq!(outcome.status_str(), "rejected");
    assert!(codes(&outcome).contains(&"duplicate".to_string()));
    // Different id, same canonical URL (tracking params stripped).
    let other = post_json(
        "urn:rf:item:other",
        "Inny wpis",
        "https://wykop.pl/wpis/123?utm_source=x",
        "#inne",
    );
    let (outcome, _) = store.publish(&other, now(), TZ, "agent", &[], &[]);
    assert_eq!(outcome.status_str(), "rejected");
    assert!(codes(&outcome).contains(&"duplicate".to_string()));
    // Duplicate against the caller's existing source URLs.
    let fresh = post_json(
        "urn:rf:item:fresh",
        "Świeży wpis",
        "https://example.org/a",
        "#inne",
    );
    let existing = vec!["https://example.org/a/".to_string()];
    let outcome = store.validate(&fresh, now(), TZ, &[], &existing);
    assert_eq!(outcome.status_str(), "rejected");
    assert!(codes(&outcome).contains(&"duplicate".to_string()));
    assert_eq!(store.items.len(), 1);
}

#[test]
fn expired_and_agent_expiry_rules_reject() {
    let store = new_store();
    let mut digest = json::parse(DIGEST);
    set_field(
        &mut digest,
        "expiresAt",
        Json::Str("2026-12-21T11:00:00+01:00".to_string()),
    );
    let outcome = store.validate(&digest, now(), TZ, &[], &[]);
    assert_eq!(outcome.status_str(), "rejected");
    assert!(codes(&outcome).contains(&"expired".to_string()));

    let mut no_expiry = json::parse(DIGEST);
    remove_field(&mut no_expiry, "expiresAt");
    let outcome = store.validate(&no_expiry, now(), TZ, &[], &[]);
    assert!(codes(&outcome).contains(&"missing_expiry".to_string()));

    let mut no_generated = json::parse(DIGEST);
    remove_field(&mut no_generated, "generatedAt");
    let outcome = store.validate(&no_generated, now(), TZ, &[], &[]);
    assert!(codes(&outcome).contains(&"missing_generated_at".to_string()));
}

#[test]
fn quota_rejects_retryable() {
    let mut guideline = Guideline::default_guideline(Vec::new());
    guideline.per_hour = 2;
    let mut store = AgentStore::new(guideline);
    for i in 0..2 {
        let item = post_json(
            &format!("urn:rf:item:q{i}"),
            "Wpis",
            &format!("https://example.org/{i}"),
            "#a",
        );
        let (outcome, _) = store.publish(&item, now(), TZ, "agent", &[], &[]);
        assert_eq!(outcome.status_str(), "published");
    }
    let third = post_json("urn:rf:item:q2", "Wpis", "https://example.org/2", "#a");
    let (outcome, _) = store.publish(&third, now(), TZ, "agent", &[], &[]);
    assert_eq!(outcome.status_str(), "rejected");
    match &outcome {
        Outcome::Reject { errors } => {
            assert!(errors.iter().any(|e| e.code == "quota" && e.retryable));
        }
        _ => panic!("expected reject"),
    }
}

#[test]
fn sensitive_topic_quarantines() {
    let mut store = new_store();
    let item = post_json(
        "urn:rf:item:politics",
        "Wybory i polityka w mieście",
        "https://example.org/wybory",
        "#miasto",
    );
    let (outcome, _) = store.publish(&item, now(), TZ, "agent", &[], &[]);
    assert_eq!(outcome.status_str(), "quarantined");
    assert!(
        outcome.reasons().iter().any(|r| r.contains("sensitive")),
        "{:?}",
        outcome.reasons()
    );
    // "towar" must not trip the "war" keyword.
    let benign = post_json(
        "urn:rf:item:towar",
        "Nowy towar w sklepie",
        "https://example.org/towar",
        "#sklep",
    );
    let outcome = store.validate(&benign, now(), TZ, &[], &[]);
    assert_eq!(outcome.status_str(), "published");
}

#[test]
fn queue_mode_quarantines_everything() {
    let mut guideline = Guideline::default_guideline(Vec::new());
    guideline.approval_mode = "queue".to_string();
    let mut store = AgentStore::new(guideline);
    let (outcome, _) = store.publish(&json::parse(POST), now(), TZ, "agent", &[], &[]);
    assert_eq!(outcome.status_str(), "quarantined");
    assert!(outcome.reasons().iter().any(|r| r.contains("approval")));
}

#[test]
fn paused_muted_and_excluded_reject() {
    let mut store = new_store();
    store.paused = true;
    let outcome = store.validate(&json::parse(POST), now(), TZ, &[], &[]);
    assert!(codes(&outcome).contains(&"paused".to_string()));
    store.paused = false;

    let mutes = vec!["technologia".to_string()];
    let outcome = store.validate(&json::parse(POST), now(), TZ, &mutes, &[]);
    assert!(codes(&outcome).contains(&"muted".to_string()));

    store.guideline.exclude_sources = vec!["wykop.pl".to_string()];
    let outcome = store.validate(&json::parse(POST), now(), TZ, &[], &[]);
    assert!(codes(&outcome).contains(&"excluded_source".to_string()));
}

#[test]
fn bundle_import_counts() {
    let mut store = new_store();
    let bundle = json::parse(&format!(
        r#"{{"@graph":[{DIGEST},{CLAIM},{SKELETON},{GUIDELINE}]}}"#
    ));
    let summary = store.import_bundle(&bundle, now(), TZ, "agent:adam-main", &[], &[]);
    assert_eq!(summary.get("published").unwrap().as_int(), 1);
    assert_eq!(summary.get("quarantined").unwrap().as_int(), 1);
    assert_eq!(summary.get("rejected").unwrap().as_int(), 0);
    assert_eq!(summary.get("skeleton").unwrap().as_int(), 2);
    assert_eq!(summary.get("guidelineIgnored"), Some(&Json::Bool(true)));
    assert_eq!(store.skeleton.len(), 2);
    assert_eq!(store.skeleton[0].0, "urn:rf:item:wykop-entry-123");
    // The bundled guideline (v3, perHour 5) was not applied.
    assert_eq!(store.guideline.version, 1);
    assert_eq!(store.guideline.per_hour, 20);
    let results = summary.get("results").unwrap().as_list().unwrap();
    assert_eq!(results.len(), 4);

    // Bare array and single-object bundles work too.
    let mut store2 = new_store();
    let summary = store2.import_bundle(
        &json::parse(&format!("[{POST}]")),
        now(),
        TZ,
        "agent",
        &[],
        &[],
    );
    assert_eq!(summary.get("published").unwrap().as_int(), 1);
    let mut store3 = new_store();
    let summary = store3.import_bundle(&json::parse(POST), now(), TZ, "agent", &[], &[]);
    assert_eq!(summary.get("published").unwrap().as_int(), 1);
}

#[test]
fn dispatch_publish_search_describe_resources() {
    let mut store = new_store();
    let existing = vec![(
        "urn:rf:item:src-1".to_string(),
        "https://example.org/src".to_string(),
        "Źródłowy wpis o technologii".to_string(),
    )];

    let describe = store.dispatch(
        &json::parse(r#"{"jsonrpc":"2.0","id":1,"method":"agent.describe","params":{}}"#),
        now(),
        TZ,
        "agent:adam-main",
        &[],
        &[],
        &existing,
    );
    let tools = describe
        .get("result")
        .and_then(|r| r.get("structuredContent"))
        .and_then(|c| c.get("tools"))
        .and_then(|t| t.as_list())
        .unwrap()
        .clone();
    assert!(tools
        .iter()
        .any(|t| t.get("name").map(|n| n.as_string()) == Some("feed.publish_item".into())));
    assert_eq!(describe.get("id").unwrap().as_int(), 1);

    let publish_req = json::parse(&format!(
        r#"{{"jsonrpc":"2.0","id":"p1","method":"feed.publish_item","params":{{"item":{DIGEST}}}}}"#
    ));
    let response = store.dispatch(
        &publish_req,
        now(),
        TZ,
        "agent:adam-main",
        &[],
        &[],
        &existing,
    );
    let content = response
        .get("result")
        .and_then(|r| r.get("structuredContent"))
        .unwrap()
        .clone();
    assert_eq!(content.get("status").unwrap().as_string(), "published");
    assert_eq!(
        content.get("id").unwrap().as_string(),
        "urn:rf:item:digest-2026-12-21-12"
    );
    assert_eq!(
        response.get("result").and_then(|r| r.get("isError")),
        Some(&Json::Bool(false))
    );

    let search_req = json::parse(
        r#"{"jsonrpc":"2.0","id":2,"method":"feed.search_existing","params":{"query":"technolog"}}"#,
    );
    let response = store.dispatch(&search_req, now(), TZ, "agent", &[], &[], &existing);
    let results = response
        .get("result")
        .and_then(|r| r.get("structuredContent"))
        .and_then(|c| c.get("results"))
        .and_then(|r| r.as_list())
        .unwrap()
        .clone();
    assert!(results
        .iter()
        .any(|r| r.get("status").map(|s| s.as_string()) == Some("existing".into())));

    for uri in [
        "guideline://current",
        "schema://feed-item/v1",
        "catalog://feed/v1",
        "preferences://current",
    ] {
        let req = json::parse(&format!(
            r#"{{"jsonrpc":"2.0","id":3,"method":"resources/read","params":{{"uri":"{uri}"}}}}"#
        ));
        let response = store.dispatch(&req, now(), TZ, "agent", &[], &[], &existing);
        assert!(response.get("result").is_some(), "{uri}: {response:?}");
    }
    let guideline_res = store.dispatch(
        &json::parse(
            r#"{"jsonrpc":"2.0","id":3,"method":"resources/read","params":{"uri":"guideline://current"}}"#,
        ),
        now(),
        TZ,
        "agent",
        &[],
        &[],
        &existing,
    );
    let content = guideline_res
        .get("result")
        .and_then(|r| r.get("structuredContent"))
        .and_then(|c| c.get("content"))
        .unwrap()
        .clone();
    assert_eq!(
        content.get("id").unwrap().as_string(),
        "guideline:adam-main"
    );

    let prompt = store.dispatch(
        &json::parse(
            r#"{"jsonrpc":"2.0","id":4,"method":"prompts/get","params":{"name":"build_feed"}}"#,
        ),
        now(),
        TZ,
        "agent",
        &[],
        &[],
        &existing,
    );
    let text = prompt
        .get("result")
        .and_then(|r| r.get("structuredContent"))
        .and_then(|c| c.get("messages"))
        .and_then(|m| m.as_list())
        .and_then(|m| m.first())
        .and_then(|m| m.get("content"))
        .and_then(|c| c.get("text"))
        .map(|t| t.as_string())
        .unwrap();
    assert!(text.contains("mikroblog"));
    assert!(text.contains("feed.publish_item"));

    let unknown = store.dispatch(
        &json::parse(r#"{"jsonrpc":"2.0","id":5,"method":"feed.explode","params":{}}"#),
        now(),
        TZ,
        "agent",
        &[],
        &[],
        &existing,
    );
    assert!(unknown.get("error").is_some());
}

#[test]
fn persistence_round_trip() {
    let mut store = new_store();
    store.publish(&json::parse(DIGEST), now(), TZ, "agent:adam-main", &[], &[]);
    store.publish(&json::parse(CLAIM), now(), TZ, "agent:adam-main", &[], &[]);
    store.import_bundle(&json::parse(SKELETON), now(), TZ, "agent", &[], &[]);
    let text = json::stringify(&store.to_json());
    let restored = AgentStore::from_json(&json::parse(&text), TZ).unwrap();
    assert_eq!(restored.guideline.id, "guideline:adam-main");
    assert_eq!(restored.items.len(), 2);
    assert_eq!(restored.published_items(now()).len(), 1);
    assert_eq!(restored.quarantined_items().len(), 1);
    assert_eq!(restored.skeleton.len(), 2);
    assert_eq!(restored.audit.len(), store.audit.len());
    assert_eq!(
        restored.items[0].item.headline,
        store.items[0].item.headline
    );
    assert_eq!(restored.items[0].labels, store.items[0].labels);
}

#[test]
fn html_unknown_type_and_field_rejected() {
    let mut html = json::parse(POST);
    set_field(
        &mut html,
        "headline",
        Json::Str("<b>Krótki</b> wpis".to_string()),
    );
    let errors = parse_item(&html, TZ).unwrap_err();
    assert!(errors.iter().any(|e| e.code == "html_not_allowed"));

    let mut unknown_type = json::parse(POST);
    set_field(
        &mut unknown_type,
        "$type",
        Json::Str("rf:Widget".to_string()),
    );
    let errors = parse_item(&unknown_type, TZ).unwrap_err();
    assert!(errors.iter().any(|e| e.code == "unknown_type"));

    let mut unknown_field = json::parse(POST);
    set_field(&mut unknown_field, "surprise", Json::Num(1.0));
    let errors = parse_item(&unknown_field, TZ).unwrap_err();
    assert!(errors.iter().any(|e| e.code == "unknown_field"));

    // Underscore extensions are preserved and ignored.
    let mut extension = json::parse(POST);
    set_field(&mut extension, "_localNote", Json::Str("x".to_string()));
    let item = parse_item(&extension, TZ).unwrap();
    assert_eq!(
        item.raw.get("_localNote").map(|v| v.as_string()),
        Some("x".to_string())
    );

    // Non-https URL and unknown action are shape errors.
    let mut http = json::parse(POST);
    set_field(
        &mut http,
        "url",
        Json::Str("http://wykop.pl/wpis/123".to_string()),
    );
    let errors = parse_item(&http, TZ).unwrap_err();
    assert!(errors.iter().any(|e| e.code == "invalid_url"));

    let mut bad_action = json::parse(POST);
    set_field(
        &mut bad_action,
        "actions",
        Json::Arr(vec![Json::Str("launchMissiles".to_string())]),
    );
    let errors = parse_item(&bad_action, TZ).unwrap_err();
    assert!(errors.iter().any(|e| e.code == "unknown_action"));
}

#[test]
fn update_supersedes_and_unknown_id_rejects() {
    let mut store = new_store();
    store.publish(&json::parse(DIGEST), now(), TZ, "agent", &[], &[]);
    let mut updated = json::parse(DIGEST);
    set_field(
        &mut updated,
        "headline",
        Json::Str("Digest zaktualizowany".to_string()),
    );
    let (outcome, id) = store.update(
        "urn:rf:item:digest-2026-12-21-12",
        &updated,
        now(),
        TZ,
        "agent",
        &[],
        &[],
    );
    assert_eq!(outcome.status_str(), "published");
    assert_eq!(id, "urn:rf:item:digest-2026-12-21-12");
    assert_eq!(store.items.len(), 1);
    assert_eq!(store.items[0].item.headline, "Digest zaktualizowany");

    let (outcome, _) = store.update("urn:rf:item:nope", &updated, now(), TZ, "agent", &[], &[]);
    assert_eq!(outcome.status_str(), "rejected");
    assert!(codes(&outcome).contains(&"unknown_id".to_string()));
    assert_eq!(store.items.len(), 1);
}

#[test]
fn retract_and_approve_flow() {
    let mut store = new_store();
    let (_, claim_id) = store.publish(&json::parse(CLAIM), now(), TZ, "agent", &[], &[]);
    assert_eq!(store.quarantined_items().len(), 1);
    assert!(store.approve(&claim_id, now()));
    assert_eq!(store.published_items(now()).len(), 1);
    assert!(!store.approve(&claim_id, now())); // no longer quarantined
    assert!(store.retract(&claim_id, "user", now()));
    assert!(store.published_items(now()).is_empty());
    assert_eq!(store.items[0].status, "retracted");
    assert!(!store.retract("urn:rf:item:nope", "user", now()));

    // reject_quarantined removes the item entirely.
    let mut store2 = new_store();
    let (_, claim_id) = store2.publish(&json::parse(CLAIM), now(), TZ, "agent", &[], &[]);
    assert!(store2.reject_quarantined(&claim_id, now()));
    assert!(store2.items.is_empty());
    assert!(!store2.reject_quarantined(&claim_id, now()));
}

#[test]
fn why_shown_is_explanatory() {
    let mut store = new_store();
    let (_, id) = store.publish(&json::parse(DIGEST), now(), TZ, "agent", &[], &[]);
    let why = store.why_shown(&id);
    assert!(!why.is_empty());
    let joined = why.join("\n");
    assert!(joined.contains("guideline digest slot"), "{joined}");
    assert!(joined.contains("single-source"), "{joined}");
    assert!(joined.contains("agent:adam-main"), "{joined}");
    assert!(joined.contains("guideline v3"), "{joined}");
    assert!(joined.contains("evidence: 1"), "{joined}");
    assert!(joined.contains("status: published"), "{joined}");
    assert!(store.why_shown("urn:rf:item:nope").is_empty());
}

#[test]
fn labels_and_quarantine_triggers() {
    let store = new_store();
    // Stale + advice labels on an old recommendation.
    let mut rec = post_json(
        "urn:rf:item:rec",
        "Porada: kup lepszy rower",
        "https://example.org/rower",
        "#rower",
    );
    set_field(
        &mut rec,
        "$type",
        Json::Str("rf:Recommendation".to_string()),
    );
    set_field(
        &mut rec,
        "publishedAt",
        Json::Str("2026-12-19T12:00:00+01:00".to_string()),
    );
    let outcome = store.validate(&rec, now(), TZ, &[], &[]);
    assert_eq!(outcome.status_str(), "published");
    assert!(outcome.labels().contains(&"stale".to_string()));
    assert!(outcome
        .labels()
        .contains(&"opinion/recommendation".to_string()));
    assert!(outcome.labels().contains(&"advice — verify".to_string()));

    // Conflicting evidence quarantines.
    let mut claim = json::parse(CLAIM);
    set_field(&mut claim, "confidence", Json::Str("high".to_string()));
    set_field(
        &mut claim,
        "evidence",
        Json::Arr(vec![
            json::parse(
                r#"{"url":"https://example.org/a","relation":"supports","retrievedAt":"2026-12-21T11:30:00+01:00"}"#,
            ),
            json::parse(
                r#"{"url":"https://example.org/b","relation":"contradicts","retrievedAt":"2026-12-21T11:30:00+01:00"}"#,
            ),
        ]),
    );
    let outcome = store.validate(&claim, now(), TZ, &[], &[]);
    assert_eq!(outcome.status_str(), "quarantined");
    assert!(outcome.reasons().iter().any(|r| r.contains("conflicting")));

    // Published far in the future quarantines.
    let future = post_json(
        "urn:rf:item:future",
        "Wpis z przyszłości",
        "https://example.org/future",
        "#a",
    );
    let mut future = future;
    set_field(
        &mut future,
        "publishedAt",
        Json::Str("2026-12-21T13:00:00+01:00".to_string()),
    );
    let outcome = store.validate(&future, now(), TZ, &[], &[]);
    assert_eq!(outcome.status_str(), "quarantined");
    assert!(outcome.reasons().iter().any(|r| r.contains("future")));
}

#[test]
fn source_diversity_cap_quarantines() {
    let mut store = new_store();
    for i in 0..10 {
        let item = post_json(
            &format!("urn:rf:item:d{i}"),
            "Wpis",
            &format!("https://example.org/d{i}"),
            "#same",
        );
        let (outcome, _) = store.publish(&item, now(), TZ, "agent", &[], &[]);
        assert_eq!(outcome.status_str(), "published", "item {i}");
    }
    let eleventh = post_json(
        "urn:rf:item:d10",
        "Wpis",
        "https://example.org/d10",
        "#same",
    );
    let (outcome, _) = store.publish(&eleventh, now(), TZ, "agent", &[], &[]);
    assert_eq!(outcome.status_str(), "quarantined");
    assert!(outcome.reasons().iter().any(|r| r.contains("diversity")));
}

#[test]
fn source_adapter_and_iso() {
    assert_eq!(iso_from_ms(0), "1970-01-01T00:00:00Z");
    let ms = parse_date("2026-12-21T11:00:00+01:00", TZ);
    assert_eq!(iso_from_ms(ms), "2026-12-21T10:00:00Z");
    assert_eq!(parse_date(&iso_from_ms(ms + 123), 0), ms + 123);

    let fetched = now();
    let mikroblog = FeedItem {
        id: "wykop-123".to_string(),
        title: "Krótki wpis".to_string(),
        link: "https://wykop.pl/wpis/123".to_string(),
        source: "Wykop #technologia".to_string(),
        summary: "Treść <b>wpisu</b>".to_string(),
        published_millis: ms,
        category: Category::Mikroblog,
        author: "user".to_string(),
        tags: vec!["technologia".to_string()],
        score: 7,
        image_url: String::new(),
    };
    let typed = source_item_to_typed(&mikroblog, fetched);
    let parsed = parse_item(&typed, TZ).unwrap();
    assert_eq!(parsed.item_type, "rf:Post");
    assert_eq!(parsed.category, "mikroblog");
    assert_eq!(parsed.provenance_kind, "source");
    assert_eq!(parsed.concepts[0].1, "source");
    assert_eq!(parsed.published_ms, ms);

    let news = FeedItem {
        title: "Wiadomość".to_string(),
        link: "https://example.org/news".to_string(),
        source: "example.org".to_string(),
        published_millis: ms,
        category: Category::News,
        ..Default::default()
    };
    let parsed = parse_item(&source_item_to_typed(&news, fetched), TZ).unwrap();
    assert_eq!(parsed.item_type, "rf:Article");
    assert_eq!(parsed.category, "news");
    assert_eq!(parsed.source_label, "example.org");
    assert!(!parsed.id.is_empty());

    // And it publishes through the gate.
    let mut store = new_store();
    let (outcome, _) = store.publish(
        &source_item_to_typed(&mikroblog, fetched),
        fetched,
        TZ,
        "shell",
        &[],
        &[],
    );
    assert_eq!(outcome.status_str(), "published");
}
