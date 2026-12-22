//! Extension endpoint client core tests (FEED-SPEC §24 static
//! profile): URL/privacy rules, TTL/backoff, envelope validation,
//! gate import with auto+quarantine, tombstones, snapshot
//! retraction, component proposals.

use rustyfeed_core::date::parse_date;
use rustyfeed_core::endpoint::{
    authorization_header, backoff_ms, content_type_ok, effective_ttl_seconds, http_error_state,
    import_document, parse_document, parse_endpoint_url, privacy_disclosure, redact_url,
    retract_endpoint_items, Subscription, CONTEXT_URL,
};
use rustyfeed_core::ontology::{AgentStore, Guideline};

fn now() -> i64 {
    parse_date("2026-12-22T09:00:00+01:00", 60)
}

fn document(graph: &str, guideline_version: i32, guideline_hash: &str) -> String {
    format!(
        r##"{{
  "@context": "{CONTEXT_URL}",
  "$type": "rf:FeedDocument",
  "id": "https://feed.example.com/adam/main.jsonld",
  "schemaVersion": 1,
  "catalogId": "rustyfeed:catalog/v1",
  "title": "Adam — technologia",
  "generatedAt": "2026-12-22T08:00:00+01:00",
  "expiresAt": "2026-12-22T20:00:00+01:00",
  "ttlSeconds": 1800,
  "publisher": {{"$type": "rf:Actor", "id": "agent:home-1", "label": "home agent"}},
  "guideline": {{"id": "guideline:adam-main", "version": {guideline_version},
                 "hash": "{guideline_hash}"}},
  "windows": [{{"$type": "rf:FeedWindow", "id": "window:6h", "entries": [
      {{"item": "urn:rf:item:post-1", "score": 0.9, "reasons": ["followed tag"]}},
      {{"item": "urn:rf:item:missing", "score": 0.1, "reasons": []}}
  ]}}],
  "@graph": [{graph}]
}}"##
    )
}

const POST: &str = r##"{
  "$type": "rf:Post", "id": "urn:rf:item:post-1", "schemaVersion": 1,
  "catalogId": "rustyfeed:catalog/v1", "headline": "Mikroblog post",
  "text": "Plain text.", "url": "https://example.com/post/1",
  "publishedAt": "2026-12-22T08:30:00+01:00",
  "fetchedAt": "2026-12-22T08:35:00+01:00",
  "expiresAt": "2026-12-24T08:30:00+01:00",
  "concepts": [{"label": "technologia", "scheme": "followed"}],
  "provenance": {"kind": "source", "signatureStatus": "unsigned"}
}"##;

const DIGEST: &str = r##"{
  "$type": "rf:Digest", "id": "urn:rf:item:digest-1", "schemaVersion": 1,
  "catalogId": "rustyfeed:catalog/v1", "headline": "Morning digest",
  "text": "Agent summary.", "publishedAt": "2026-12-22T08:00:00+01:00",
  "generatedAt": "2026-12-22T08:00:00+01:00",
  "expiresAt": "2026-12-22T20:00:00+01:00",
  "evidence": [{"url": "https://example.com/post/1", "title": "Post",
                "publisher": "example.com",
                "retrievedAt": "2026-12-22T07:55:00+01:00",
                "relation": "supports", "primary": true}],
  "provenance": {"kind": "agent-generated", "agentId": "agent:home-1",
    "guideline": {"id": "guideline:adam-main", "version": 1,
                  "hash": "sha256:0000000000000000000000000000000000000000000000000000000000000000"},
    "derivedFrom": [{"id": "urn:rf:item:post-1"}],
    "signatureStatus": "unsigned"}
}"##;

fn store() -> AgentStore {
    // Default guideline: id guideline:adam-main, version 1,
    // hash sha256:000… — matching document() defaults below.
    AgentStore::new(Guideline::default_guideline(vec!["technologia".into()]))
}

fn zero_hash() -> String {
    format!("sha256:{}", "0".repeat(64))
}

#[test]
fn url_rules_https_local_and_redaction() {
    assert!(parse_endpoint_url("https://feed.example.com/main.jsonld", false).is_ok());
    assert!(parse_endpoint_url("http://feed.example.com/main.jsonld", false).is_err());
    assert!(parse_endpoint_url("http://192.168.1.10:8080/feed.jsonld", false).is_err());
    let local = parse_endpoint_url("http://192.168.1.10:8080/feed.jsonld", true).unwrap();
    assert!(local.is_local_host);
    assert!(parse_endpoint_url("http://localhost/feed.jsonld", true).is_ok());
    assert!(parse_endpoint_url("https://user:pass@feed.example.com/", false).is_err());
    let token =
        parse_endpoint_url("https://feed.example.com/f.jsonld?token=sekret&x=1", false).unwrap();
    assert!(token.has_token_query);
    assert_eq!(
        token.redacted,
        "https://feed.example.com/f.jsonld?token=•••&x=1"
    );
    assert_eq!(
        redact_url("https://u:p@h.example/f?api_key=abc"),
        "https://•••@h.example/f?api_key=•••"
    );
    let disclosure = privacy_disclosure(&token, "bearer");
    assert!(disclosure.contains("IP address"));
    assert!(disclosure.contains("WARNING"));
    assert!(!disclosure.contains("sekret"));
}

#[test]
fn auth_headers() {
    assert_eq!(
        authorization_header("bearer", "tok123").as_deref(),
        Some("Bearer tok123")
    );
    assert_eq!(
        authorization_header("basic", "adam:pass").as_deref(),
        Some("Basic YWRhbTpwYXNz")
    );
    assert_eq!(authorization_header("none", "x"), None);
    assert_eq!(authorization_header("bearer", "  "), None);
}

#[test]
fn ttl_backoff_and_error_states() {
    assert_eq!(effective_ttl_seconds(None, Some(1800)), 1800);
    assert_eq!(effective_ttl_seconds(Some("max-age=600"), Some(1800)), 600);
    assert_eq!(effective_ttl_seconds(Some("max-age=10"), None), 300);
    assert_eq!(effective_ttl_seconds(Some("no-store"), Some(3600)), 300);
    assert_eq!(effective_ttl_seconds(None, Some(999_999)), 86_400);
    assert_eq!(backoff_ms(0, None), 300_000);
    assert_eq!(backoff_ms(2, None), 1_200_000);
    assert_eq!(backoff_ms(0, Some(3600)), 3_600_000);
    assert_eq!(http_error_state(401), "auth-needed");
    assert_eq!(http_error_state(429), "rate-limited");
    assert_eq!(http_error_state(500), "unreachable");
    assert!(content_type_ok(Some("application/ld+json; charset=utf-8")));
    assert!(content_type_ok(Some("application/json")));
    assert!(!content_type_ok(Some("text/html")));
}

#[test]
fn envelope_validation() {
    let doc = document(POST, 1, &zero_hash());
    let parsed = parse_document(
        doc.as_bytes(),
        "https://feed.example.com/adam/main.jsonld",
        60,
    )
    .unwrap();
    assert_eq!(parsed.title, "Adam — technologia");
    assert_eq!(parsed.graph.len(), 1);
    assert_eq!(parsed.windows[0].entries.len(), 2);

    let foreign = doc.replace(CONTEXT_URL, "https://evil.example/context.jsonld");
    let err = parse_document(foreign.as_bytes(), "https://x.example/f", 60).unwrap_err();
    assert_eq!(err.state, "invalid-document");

    let v2 = doc.replace("\"schemaVersion\": 1", "\"schemaVersion\": 2");
    let err = parse_document(v2.as_bytes(), "https://x.example/f", 60).unwrap_err();
    assert_eq!(err.state, "unsupported-version");

    let no_expiry = doc.replace("\"expiresAt\": \"2026-12-22T20:00:00+01:00\",", "");
    assert_eq!(
        parse_document(no_expiry.as_bytes(), "https://x.example/f", 60)
            .unwrap_err()
            .state,
        "invalid-document"
    );
    assert_eq!(
        parse_document(b"not json", "https://x.example/f", 60)
            .unwrap_err()
            .state,
        "invalid-document"
    );
}

#[test]
fn import_publishes_with_remote_labels_and_counts_dangling() {
    let mut store = store();
    let doc = parse_document(
        document(&format!("{POST},{DIGEST}"), 1, &zero_hash()).as_bytes(),
        "https://feed.example.com/adam/main.jsonld",
        60,
    )
    .unwrap();
    let summary = import_document(
        &mut store,
        &doc,
        "endpoint:feed.example.com",
        "feed.example.com",
        now(),
        60,
        &[],
        &[],
    );
    assert_eq!(summary.published, 2);
    assert_eq!(summary.quarantined, 0);
    assert_eq!(summary.dangling, 1);
    assert!(!summary.foreign_guideline);
    let published = store.published_items(now());
    assert_eq!(published.len(), 2);
    for item in &published {
        assert!(item.labels.contains(&"remote".to_string()));
        assert!(item.labels.contains(&"unsigned".to_string()));
        assert!(item
            .labels
            .contains(&"endpoint feed.example.com".to_string()));
        assert_eq!(item.caller, "endpoint:feed.example.com");
    }
    // Refetch of the same document updates in place, no duplicates.
    let summary = import_document(
        &mut store,
        &doc,
        "endpoint:feed.example.com",
        "feed.example.com",
        now() + 60_000,
        60,
        &[],
        &[],
    );
    assert_eq!(summary.published, 2);
    assert_eq!(store.published_items(now()).len(), 2);
}

#[test]
fn foreign_guideline_agent_items_quarantine_source_items_publish() {
    let mut store = store();
    let doc = parse_document(
        document(
            &format!("{POST},{DIGEST}"),
            3,
            &format!("sha256:{}", "a".repeat(64)),
        )
        .as_bytes(),
        "https://feed.example.com/adam/main.jsonld",
        60,
    )
    .unwrap();
    let summary = import_document(
        &mut store,
        &doc,
        "endpoint:feed.example.com",
        "feed.example.com",
        now(),
        60,
        &[],
        &[],
    );
    assert!(summary.foreign_guideline);
    assert_eq!(summary.published, 1, "source post publishes labelled");
    assert_eq!(summary.quarantined, 1, "agent digest quarantines");
    let quarantined = store.quarantined_items();
    assert!(quarantined[0]
        .labels
        .contains(&"foreign-guideline".to_string()));
}

#[test]
fn tombstone_and_snapshot_retraction_only_own_items() {
    let mut store = store();
    let caller = "endpoint:feed.example.com";
    let doc = parse_document(
        document(POST, 1, &zero_hash()).as_bytes(),
        "https://feed.example.com/adam/main.jsonld",
        60,
    )
    .unwrap();
    import_document(
        &mut store,
        &doc,
        caller,
        "feed.example.com",
        now(),
        60,
        &[],
        &[],
    );
    assert_eq!(store.published_items(now()).len(), 1);

    // Another endpoint cannot tombstone our item.
    let tomb = format!(
        r##"{{"$type":"rf:Tombstone","id":"urn:rf:item:post-1","retractedAt":"2026-12-22T08:40:00+01:00","reason":"gone"}}"##
    );
    let doc2 = parse_document(
        document(&tomb, 1, &zero_hash()).as_bytes(),
        "https://other.example/f.jsonld",
        60,
    )
    .unwrap();
    let summary = import_document(
        &mut store,
        &doc2,
        "endpoint:other.example",
        "other.example",
        now(),
        60,
        &[],
        &[],
    );
    assert_eq!(summary.retracted, 0);
    assert_eq!(store.published_items(now()).len(), 1);

    // Own tombstone retracts; absent-from-snapshot also retracts.
    let summary = import_document(
        &mut store,
        &doc2,
        caller,
        "feed.example.com",
        now(),
        60,
        &[],
        &[],
    );
    assert_eq!(summary.retracted, 1);
    assert_eq!(store.published_items(now()).len(), 0);

    // Unsubscribe path.
    import_document(
        &mut store,
        &doc,
        caller,
        "feed.example.com",
        now(),
        60,
        &[],
        &[],
    );
    assert_eq!(retract_endpoint_items(&mut store, caller, now()), 1);
    assert_eq!(store.published_items(now()).len(), 0);
}

#[test]
fn component_definitions_proposed_never_auto_approved() {
    let mut store = store();
    let definition = r##"{
      "$type": "rf:ComponentDefinition", "id": "urn:rf:component:x-acme:WeatherCard:1", "name": "x-acme:WeatherCard", "version": 1,
      "title": "Weather card", "description": "City and temperature.",
      "slots": [{"name": "city", "type": "string", "required": true},
                {"name": "temp", "type": "number", "required": true}],
      "template": {"kind": "column", "children": [
        {"kind": "heading", "bind": "city"},
        {"kind": "text", "bind": "temp", "suffix": " °C"}]},
      "fallback": {"kind": "column", "children": [
        {"kind": "heading", "bind": "$item.headline"}]},
      "labels": ["weather"], "sample": {"city": "Warszawa", "temp": 3}
    }"##;
    let doc = parse_document(
        document(definition, 1, &zero_hash()).as_bytes(),
        "https://feed.example.com/adam/main.jsonld",
        60,
    )
    .unwrap();
    let summary = import_document(
        &mut store,
        &doc,
        "endpoint:feed.example.com",
        "feed.example.com",
        now(),
        60,
        &[],
        &[],
    );
    assert_eq!(summary.components_proposed, 1);
    assert!(store.approved_definition("x-acme:WeatherCard", 1).is_none());
    assert_eq!(store.proposed_components().len(), 1);
    assert_eq!(
        store.proposed_components()[0].caller,
        "endpoint:feed.example.com"
    );
}

#[test]
fn subscription_freshness_due_and_roundtrip() {
    let parsed =
        parse_endpoint_url("https://feed.example.com/main.jsonld?token=sekret", false).unwrap();
    let mut sub = Subscription::new("ep1".into(), &parsed, "bearer", "tok", false);
    assert_eq!(sub.display_state(now()), "never-fetched");
    assert!(sub.due(now(), false));
    sub.last_attempt_ms = now();
    sub.last_success_ms = now();
    sub.ttl_seconds = 1800;
    sub.expires_ms = now() + 12 * 3600 * 1000;
    sub.state = "fresh".into();
    assert_eq!(sub.display_state(now()), "fresh");
    assert!(!sub.due(now() + 60_000, false), "TTL not elapsed");
    assert!(!sub.due(now() + 60_000, true), "5-minute rate floor");
    assert!(sub.due(now() + 31 * 60_000, false));
    assert_eq!(sub.display_state(now() + 31 * 60_000), "stale");
    assert_eq!(sub.display_state(now() + 13 * 3600 * 1000), "expired");
    sub.paused = true;
    assert_eq!(sub.display_state(now()), "paused");
    assert!(!sub.due(now() + 3600 * 1000, true));
    sub.audit(now(), "endpoint.fetch", "ok");
    assert!(!sub.audit[0].contains("sekret"));
    let round = Subscription::from_json(&sub.to_json()).unwrap();
    assert_eq!(round, sub);
}
