# RustyFeed Ontology Specification — design proposal

Status: **v1 implemented in rustyfeed 0.3.0** (2026-12-21, owner
decision: implement autonomously, approval default
auto+quarantine). Typed item model + stage-1 shape validation
mirroring the JSON Schema, stage-2 publish gate (evidence,
dedupe, expiry, quotas, provenance, sensitive-topic quarantine,
labelling), guideline object (versioned, hashed; approval mode
editable in Settings), MCP-shaped local IPC (`AgentService`
bound service, JSON-RPC) + `.rf.json` file bundles, quarantine
Review UI, why-shown on every row, audit log + pause kill
switch. Not yet: Tier 1/2 signing (Tier 0 local unsigned only,
labelled), HTTP transport, Bluesky/Mastodon/Nostr adapters,
concept taxonomy UI. Original draft text below.

## 1. Idea

rustyfeed's −1 feed is built by an **agent working under a guideline**:
the agent selects, clusters, summarises and ranks material from sources
(Wykop mikroblog/news/tags, Reddit, RSS/Atom/JSON Feed, later
Bluesky/Mastodon/Nostr, the user's own notes/tasks), and rustyfeed
renders the result in 1/2/6/12/24 h windows, mikroblog before news,
followed tags before popular topics.

For that to be trustworthy, the agent must not emit free-form text or
HTML. It emits **typed, ontology-based items** that rustyfeed validates
against a machine contract and a deterministic publish gate. The
guideline is therefore three coupled layers, not only a prompt:

1. **Machine contract** — versioned item schema + card/action catalog.
2. **Deterministic policy** — validator/gate enforcing evidence,
   dedupe, expiry, safety, quotas and user controls.
3. **Prose instructions** — editorial intent given to the agent.

The agent proposes; rustyfeed decides whether an item may publish.
Prompt instructions improve compliance; only the gate constrains.

## 2. Prior art — what we borrow, what we reject

| Spec | Borrow | Reject |
| --- | --- | --- |
| ActivityStreams 2.0 / ActivityPub | actor–verb–object grammar; `actor` ≠ `attributedTo` (agent-as-curator vs original author); `Application` actor for the agent; `Tombstone`; typed tags; poll=`Question`, `Event`, `Article`, `Note` | JSON-LD processing, inbox/outbox federation, HTTP Signatures, server-bound URL identity |
| AT Protocol lexicons | `$type` namespaced types; per-type schema with immutable published constraints (additive optional fields only, breaking = new type); open `knownValues` vocabularies; `{id, hash}` strong refs; **skeleton vs hydration** (agent emits ordered refs + reasons, client renders source); **labels as separate signed assertions** about an item, never edits to it | DID/PDS/firehose/DAG-CBOR, public-by-default repos |
| Nostr kinds | lifecycle classes (regular / replaceable / addressable / ephemeral); indexed tag tuples; filter shape `{types, authors, tags, since, until, limit}` ≈ our time windows; content-hash IDs | opaque numeric kinds, opaque string content, keypair-as-identity, no schema validation, deletion-as-request |
| RSS / Atom / JSON Feed | Atom `source`/`via` provenance for aggregated items; `category {term, scheme, label}`; `published` ≠ `updated` ≠ `fetched`; author ≠ contributor ≠ generator; JSON Feed ignore-unknown-extensions; export adapters | syndication as internal model (no actors/actions/annotations/ranking reasons), HTML as canonical content, polling as local transport |
| schema.org | item vocabulary: `Article`, `SocialMediaPosting`, `Claim`/`ClaimReview`, `Event`, `headline`, `abstract`, `citation`, `isBasedOn`, `license`, `sharedContent` | unrestricted schema.org as internal model (hundreds of types, ambiguous duplicates) |
| Dublin Core (dcterms) | `source`, `replaces/isReplacedBy`, `isPartOf/hasPart`, `conformsTo` (= guideline version), `rightsHolder`, `accessRights` | legacy `dc:`, free-text provenance/rights |
| FOAF / SIOC | person ≠ online account ≠ site/community/container; account = name + service; thread/container/reply structure | FOAF/SIOC as wire vocabulary, privacy-sensitive profile fields, inferring same person from same name |
| SKOS | tags as entities with stable IDs, pref/alt labels (PL/EN), `broader/narrower/related`, `exactMatch/closeMatch` mapping source taxonomies, `scopeNote` as agent classification guidance | full thesaurus machinery in v1, auto-merging concepts by identical label |
| PROV-O | **core provenance**: `Entity` (source/item/claim), `Activity` (fetch/summarise/rank), `Agent`/`SoftwareAgent`, `Plan` (= guideline version), `used`, `wasGeneratedBy`, `wasDerivedFrom`, `wasQuotedFrom`, `hadPrimarySource`, `actedOnBehalfOf`, invalidation | qualified relations, OWL inference, recording huge prompt traces |
| ODRL | rule shape assignee+action+target+constraint+duty; permission/prohibition/duty split; policy identity/version | full ODRL evaluator on Android; treating machine-readable policy as legal authority; conflating legal rights with editorial guideline |
| W3C Web Annotation | `body + target + motivation + creator`; `TextQuoteSelector {exact, prefix, suffix}` for evidence spans; motivations assessing/classifying/tagging/moderating | selector zoo, assuming a quote proves the source still says it (keep source hash + fetch time) |
| RDF / JSON-LD | stable IRIs, language-tagged text, `@graph` export bundles, one fixed embedded versioned `@context` | RDF/OWL/SPARQL/triplestore on device, remote `@context` fetching, blank nodes for persistent entities |
| SHACL | shape-per-entity, cardinality/type/pattern constraints, `Violation/Warning/Info` severities, repair messages | runtime SHACL engine; compile shapes to JSON Schema + native validators |
| Nanopublications | atomic claim packaging: assertion + provenance + publication info; immutable versions, supersede/retract; content-addressed ID | TriG/trusty-URI infrastructure; making every item a nanopublication |
| A2UI / agent UI catalogs | catalog as trust boundary: renderer publishes allowed components/actions + schemas + agent instructions; agent emits declarative JSON, no HTML/JS; unknown component = invalid | arbitrary layout/scripts/forms/payments/agent-invented buttons |
| MCP | tools (model) `validate/publish/update/retract/search_existing`; resources (app) guideline/schema/catalog/preferences; prompts (user) `build_feed`; structured retryable errors | generic `write_feed`/`run`/`fetch_any_url_and_publish` tools |
| OpenAPI / JSON Schema | JSON Schema 2020-12 as single contract; OpenAPI 3.1 aligns, so MCP schema, HTTP schema, validator and types generate from one source | schema-valid ≠ true; shape validation is stage 1 only |
| Trust: VC / DSSE / C2PA | tiered trust (below); DSSE-style signed envelope over item digest; VC for capability (“agent X may publish topic Y under guideline Z until T”); C2PA only for media provenance | mandatory heavyweight credentials for a local personal feed; claiming provenance proves truth |

**Overall shape:** ATProto discipline + ActivityStreams grammar + Nostr
lifecycle/filter + Atom provenance + PROV-O/SKOS/schema.org vocabulary,
in plain typed JSON, local-first, stored in SQLite. No RDF, OWL
reasoning, SPARQL or triplestore in rustyfeed — old devices must not
pay for graph processing. JSON-LD is an interchange profile with one
fixed embedded context, treated as plain JSON on-device.

None of the prior specs model the actual rustyfeed problem — *an agent
asserting, under a versioned guideline, that these source items, in
this order, belong in this time window* — so that layer is first-class
here, not an extension.

## 3. Three layers, never merged

1. **SourceItem** — as fetched, immutable, hash-pinned. Original
   author (`attributedTo`), `publishedAt`/`updatedAt`/`fetchedAt`,
   `source`/`via`, original tags with scheme. The agent never edits it.
2. **Assertion** — agent statements *about* items: label, score, tag,
   cluster membership, summary, claim assessment. Each carries agent
   actor, guideline id+version+hash, timestamp, confidence, evidence
   refs. Displayed in agent voice, never author voice.
3. **FeedSkeleton** — per window: ordered entry refs + inclusion
   reason + rank signals. Client hydrates source items and assertions
   and renders natively. Selection/order is separated from content
   (ATProto feed-generator split).

User feedback (read/save/dismiss/mute) is a fourth, local-only stream
of `Action` records; it is ranking input, never published.

## 4. Ontology

Namespace: `https://trueseat.github.io/rustyfeed/ns/v1#`, prefix `rf:`.
Types are readable namespaced strings (`rf:Article`, `rf:Claim`), not
opaque numbers. Vocabulary fields use open `knownValues` sets where
extension is expected (tags, motivations), closed enums where safety
depends on it (item type, action, evidence level).

### 4.1 Entities

| Entity | Meaning | Lifecycle |
| --- | --- | --- |
| `rf:Item` | typed feed item (subtypes below) | regular |
| `rf:Actor` | person / organization / group / service / software agent | replaceable |
| `rf:Account` | actor's account on one service (name + service) | replaceable |
| `rf:Container` | site, forum, thread, subreddit, tag stream, community | replaceable |
| `rf:Source` | feed/site/tag-stream the agent may draw from, trust tier | replaceable |
| `rf:Concept` | SKOS-like tag/topic with labels and relations | addressable |
| `rf:Cluster` | same-event grouping, updated in place (`d` key) | addressable |
| `rf:Assertion` | agent label/score/tag/summary/assessment about an item | regular |
| `rf:Claim` | atomic assertion + provenance + publication info (nanopub-lite) | regular, immutable |
| `rf:Annotation` | body+target+motivation, quote selector for evidence | regular |
| `rf:Activity` | PROV activity: fetch/extract/summarise/translate/classify/rank/fact-check | regular |
| `rf:Guideline` | PROV `Plan` + ODRL-lite rules + prose; versioned, immutable per version | replaceable |
| `rf:FeedWindow` | filter + skeleton for one time window | addressable |
| `rf:Action` | user/agent action record (read/save/dismiss/mute/…) | regular, local |
| `rf:Tombstone` | retraction/deletion marker, `formerType`, reason | regular |

Lifecycle classes (Nostr): **regular** = store all; **replaceable** =
latest per id wins (guideline, followed tags, source list, profile);
**addressable** = latest per id+`d` key (cluster, saved search, feed
window); **ephemeral** = agent working state, never persisted to the
−1 screen store.

### 4.2 Item types (v1 catalog)

`rf:Post` (mikroblog/note), `rf:Article`, `rf:Claim`, `rf:Poll`,
`rf:Event`, `rf:Video`, `rf:Audio`, `rf:Image`, `rf:Task`,
`rf:Alert`, `rf:Digest` (agent-written multi-source summary),
`rf:Recommendation`, `rf:Card` (generic catalog card: heading/text/
key-value/progress/checklist — the rustyhome agent-card shape).
Unknown type = invalid, not best-effort rendered.

### 4.3 Item fields (core)

```jsonc
{
  "$type": "rf:Article",          // catalog type, closed enum
  "id": "urn:rf:item:<hash>",     // content-addressed or source-stable
  "schemaVersion": 1,
  "catalogId": "rustyfeed:catalog/v1",
  "headline": "…", "abstract": "…", "text": "…",   // plain text, no HTML
  "language": "pl",
  "url": "https://…",             // canonical source URL
  "attributedTo": {"$type":"rf:Account","name":"…","service":"wykop"},
  "container": {"$type":"rf:Container","name":"#tag","service":"wykop"},
  "publishedAt": "…", "updatedAt": "…", "fetchedAt": "…", "expiresAt": "…",
  "concepts": [{"id":"rf:concept:…","label":"…","scheme":"followed|source|inferred"}],
  "evidence": [ /* claim→evidence edges, §6 */ ],
  "provenance": { /* §5 */ },
  "rights": {"license":"…","attribution":"…","excerptLimitChars":280},
  "ranking": { /* signals, §7 — assertions, not author claims */ },
  "actions": ["openSource","save","dismiss","muteSource","muteTopic","whyShown"]
}
```

Three timestamps are distinct and mandatory where known:
`publishedAt` (author), `updatedAt` (author edit), `fetchedAt`
(rustyfeed). Time windows filter on `publishedAt` (fallback
`fetchedAt`, labelled). Agent-generated items also carry
`generatedAt` and `expiresAt`; expiry is mandatory for agent items.

### 4.4 Concepts (tags)

Tags are entities, not bare strings: stable id, `prefLabel`/`altLabel`
per language, `broader/narrower/related`, `scopeNote` (agent
classification guidance), mapping to source taxonomies
(`exactMatch/closeMatch`, original source tag retained). Followed-tag
matching precomputes ancestor closure; no graph inference at scroll
time. Agent-inferred tags are assertions with `scheme:"inferred"` and
never silently become followed tags. Concepts are never auto-merged
by identical label.

## 5. Provenance (PROV-O core, mandatory for agent content)

Every agent-generated or agent-transformed item records:

- `wasDerivedFrom` / `wasQuotedFrom` / `hadPrimarySource` — source refs
  as strong refs `{id, hash, url}`.
- `wasGeneratedBy` — `rf:Activity` {kind, startedAt, endedAt,
  `used`: [source refs], `wasAssociatedWith`: agent actor,
  `plan`: guideline {id, version, hash}}.
- `wasAttributedTo` — agent actor; `actedOnBehalfOf` — the user.
- Model/tool identity and version where available; identifiers,
  versions, hashes, timestamps — not prompt/tool traces by default.
- Corrections are new versions with `replaces`/`wasRevisionOf`;
  retractions are `rf:Tombstone` with reason. Never silent edits.

Source author, summarizing agent, model/tool and commissioning user
are four distinct roles and are never collapsed.

## 6. Evidence and claims

Factual claims need **claim→evidence edges**, not a bibliography:
each evidence entry is {canonical URL, title, publisher,
`publishedAt`, `retrievedAt`, quote snippet + hash or quote selector
{exact, prefix, suffix}, relation `supports|contradicts|context`,
primary/secondary}. `rf:Claim` separates claim, assessment
(`rf:Assertion` with verdict/confidence) and citations, following
schema.org `Claim`/`ClaimReview`.

- No citation → reject for news/claims; allowed only typed as
  opinion/recommendation and labelled.
- Prefer primary source over aggregator/search-results page.
- `confidence: low|medium|high` is separate from corroboration;
  corroboration counts *independent* sources (syndication ≠
  corroboration). Single-source items are labelled/demoted.
- Uncertainty note and “what would change this” for contested claims.

## 7. Ranking signals and why-shown

Ranking is data, not agent prose. Each skeleton entry records:
`matchedConcepts` (with scheme followed/source/inferred), source
category (mikroblog/news/reddit/custom), recency decay input, vote/
engagement score as reported by source, cluster size, saved/read
state, mute hits, guideline weights applied, final score. The
`whyShown` action renders exactly this record: guideline rule +
sources + ranking factors. Mikroblog-over-news and
followed-tags-over-popular are guideline weights, visible and
user-editable, not hidden agent preference.

Query/window definition is a filter:
`{types, sources, authors, concepts, since, until, limit}` — the
1/2/6/12/24 h chips are `since` presets over the same skeleton.

## 8. Guideline object

Immutable once versioned; edits create a new version; items stamp the
exact guideline id+version+hash they were published under.

```jsonc
{
  "$type": "rf:Guideline", "id": "guideline:adam-main", "version": 3,
  "hash": "sha256:…", "owner": "user",
  "scope": {"topics": [], "includeSources": [], "excludeSources": []},
  "catalogId": "rustyfeed:catalog/v1",
  "itemTypes": ["rf:Post","rf:Article","rf:Digest","rf:Claim"],
  "evidence": {"minCitations": 1, "primarySourcePreferred": true,
               "singleSourceLabel": true},
  "freshness": {"maxAgeHours": 24, "defaultTtlHours": 72},
  "quotas": {"perHour": 5, "perDay": 30, "maxSharePerSource": 0.3},
  "safety": {"sensitiveTopics": "quarantine", "advice": "label"},
  "approval": {"mode": "auto|queue|manual", "thresholds": {}},
  "ranking": {"mikroblogOverNews": true, "followedTagsFirst": true,
              "weights": {}},
  "instructions": "Markdown editorial intent for the agent…"
}
```

Guideline = PROV `Plan` (identity/version) + ODRL-lite rules
(permission/prohibition/duty: may summarise/link/translate excerpt;
must attribute, disclose AI generation, delete after TTL; must not
reproduce full text, remove attribution, use commercially) +
SHACL-like shapes compiled to the validator. Legal/license policy
stays separate from editorial guideline.

## 9. Publish gate

Two-stage validation; structured, retryable errors
`{code, path, message, retryable}` so the agent can self-correct a
bounded number of times:

1. **Shape** — JSON Schema 2020-12 (`docs/spec/feed-item.schema.json`):
   `additionalProperties:false`, closed enums, length/count bounds,
   URI/date-time formats with format assertion enabled, mandatory
   version fields. Strict output guarantees shape, not truth.
2. **Semantics/policy** — timestamps coherent, `expiresAt >
   publishedAt`, citations present/resolvable, quote hash matches
   retrieved source, source not muted/denied, dedupe, quota, safety
   classification, approval state.

| Outcome | When |
| --- | --- |
| Reject | schema invalid, missing required citation, duplicate, expired, quota exceeded, denied source, unsafe |
| Quarantine / review | sensitive topic, low evidence, conflicting sources, defamation/advice risk |
| Publish labelled/demoted | single source, stale but useful, opinion/recommendation, unsigned remote agent |
| Publish | passes schema + policy + quota + approval mode |

**Dedupe:** canonical URL normalization (tracking params stripped),
content hash, near-duplicate cluster id for same event, idempotency
key `guideline + canonicalUrl/cluster + window`. Updates supersede,
never duplicate. Agent must `search_existing` or the gate checks
server-side.

**Safety:** fetched web/feed content is untrusted data, never
instructions — indirect prompt injection must not make the agent
publish, exfiltrate private data or call other tools. Least-privilege
tools, scoped short-lived credentials, human approval for
high-impact actions. Also PII, defamation, medical/financial/legal
advice labelling, copyright snippet limits, sponsored/affiliate
disclosure, astroturf signals.

**User control:** dry-run/preview, approval queue, pause/kill switch
per agent/guideline, mute source/topic/agent, undo/retract, audit log
with why-shown, guideline diff before activation.

**Rate limits** are enforced deterministically by the gate, not the
prompt: items/hour/day per guideline+agent+source+topic, burst limit,
per-source diversity cap, fetch/token/cost budget, backoff on
upstream 429, circuit breaker after repeated invalid publishes.

## 10. Agent interface

MCP-shaped, mirroring rustyhome's agent API:

- **Tools** (model): `feed.validate_item`, `feed.publish_item`,
  `feed.update_item`, `feed.retract_item`, `feed.search_existing`,
  `feed.publish_skeleton`. One narrow publish tool; no generic
  write/run/fetch-anything. JSON Schema in/out, `structuredContent`,
  structured errors. Annotations (`readOnlyHint` etc.) are hints,
  not security proof.
- **Resources** (app/user): `guideline://{id}/{version}`,
  `schema://feed-item/v1`, `catalog://feed/v1`, user preferences
  (followed concepts, mutes, weights), recent-item index for dedupe.
- **Prompts** (user): `build_feed`, `refresh_topic`,
  `explain_guideline`.

Capability grants (`observe`/`present`/`publish`) with first-use
prompt, revocation and audit, as in rustyhome `docs/AGENT.md`.
Agents cannot change the guideline, quotas or mutes; only the user
can. Actions available on items are the allowlisted catalog actions
only: `openSource, save, dismiss, muteSource, muteTopic, whyShown,
report` (plus type-specific `vote`/`rsvp` only where the source
supports it and the user has an account — never agent-initiated).

## 11. Transport

Local-first; import adapters normalize *into* the ontology, export
adapters (JSON Feed/Atom) out. No federation, relays or inbox.

- **File**: `.rf.json` bundle (`@graph` of items+assertions+skeleton)
  via SAF/share — simplest agent handoff, works offline.
- **IPC**: Android bound service / rustyhome agent API for on-device
  agents; caller identity from Binder uid, never from body.
- **HTTP**: optional, for a user-run home agent; OpenAPI 3.1 generated
  from the same JSON Schema; scoped token; HTTPS or loopback/LAN per
  user choice. rustyhome itself stays offline; only rustyfeed (the
  companion) has `INTERNET`.

Import adapters: RSS/Atom/JSON Feed/OPML (done), Wykop API, Reddit;
later Bluesky custom-feed/author (keyless), Mastodon hashtag
timelines (dedupe by canonical ActivityPub `uri`), Nostr relay+tag
(experimental, verify signatures locally). Each adapter emits
`rf:SourceItem`-shaped items with full provenance; agent assertions
and ranking stay separate layers.

## 12. Trust tiers

- **Tier 0 — local unsigned (default):** agent on-device/for the
  user; identity = local agent id + audit log.
- **Tier 1 — signed statement:** DSSE-style envelope over canonical
  item digest: subject = item digest, predicate = {agentId,
  model/tool, guideline id+version+hash, generatedAt, source
  digests}. Recommended for shared/remote agents.
- **Tier 2 — capability credential:** VC-style attestation “agent X
  may publish topic Y under guideline Z until T”, checked against
  local policy incl. revocation. VC proves who issued claims, not
  that content is true. C2PA only for media provenance.

Every item retains/displays: publisher/agent, AI-generated label,
guideline version, generated time, sources, signature status
(`unsigned|signed|verified|revoked|expired`). Revocation and key
rotation must exist before remote publishing is enabled.

## 13. Versioning and evolution

- `schemaVersion` (integer), `catalogId`, guideline version+hash are
  mandatory on every item.
- Published schema constraints are immutable; only optional fields
  may be added within a version; breaking change = new
  `schemaVersion`/type name (ATProto lexicon discipline).
- Unknown extension fields (`_name`, JSON Feed rule) are preserved
  and ignored, never executed; unknown item types/actions are
  rejected.
- Context is versioned and embedded (`docs/spec/context.jsonld`);
  remote `@context` is never fetched.
- Size/depth/string/count limits on all imported data; plain text
  only, no HTML as canonical content, images optional/off by default.

## 14. Examples and validator sketch

- [`docs/spec/context.jsonld`](spec/context.jsonld) — fixed JSON-LD
  context mapping `rf:` terms to schema.org/PROV/SKOS/dcterms.
- [`docs/spec/feed-item.schema.json`](spec/feed-item.schema.json) —
  JSON Schema 2020-12 for `rf:Item` (stage-1 shape validation).
- [`docs/spec/examples/`](spec/examples/) — mikroblog post, agent
  digest with evidence, claim with assessment, guideline, skeleton.
- Validator sketch: stage 1 = any JSON Schema 2020-12 validator over
  the schema; stage 2 = the policy checks in §9 implemented natively
  (SHACL severities: violation=reject, warning=label/demote,
  info=lint). No SHACL/ODRL/RDF engine on device.

## 15. Open decisions for Adam

1. **Name/namespace**: `rf:` + `trueseat.github.io/rustyfeed/ns/v1#`,
   or a standalone spec name/repo (e.g. “OpenFeed Ontology”) so other
   launchers/agents can adopt it?
2. **Agent location v1**: on-device agent via IPC, home/server agent
   via HTTP, or file bundles first?
3. **Approval default**: auto-publish under guideline, queue for
   review, or auto with quarantine thresholds (recommended)?
4. **Digest items**: may the agent write its own multi-source
   `rf:Digest` summaries in v1, or only select/rank source items
   first?
5. **Trust tier v1**: Tier 0 local unsigned only, or Tier 1 signing
   from the start?
6. **Concept governance**: user-only tag taxonomy edits, agent may
   propose concepts/aliases for approval (recommended), or agent may
   create inferred concepts freely?
7. **Licence** for the spec itself (CC-BY / Apache-2.0?) — also still
   open for rustyfeed/rustyhome code.
