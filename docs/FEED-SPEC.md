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

Update 2026-12-21 (owner's clarified vision, §1, §15–§22):
the specification/ontology is the source of the elements a UI
renders; an agent builds and maintains a custom scrollable feed
from them; the agent service comes later — for now this is an
open specification others can implement, with an extendable
component registry and rendering framework. §15–§22 are
**design** (component registry, capability negotiation,
conformance levels); rustyfeed 0.3.0 implements the strict v1
core catalog only, as noted where behaviour differs.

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

**The wider idea (owner, 2026-12-21).** This specification is the
contract between three parties:

- the **agent**, which builds and *maintains* a custom feed for one
  user — continuously pulling in the most important information for
  that user, selecting, clustering, summarising, ranking, updating
  and retracting, under a guideline;
- the **ontology** (this document), which defines what elements
  exist, what they mean, and what must travel with them
  (provenance, evidence, labels, expiry, actions);
- the **renderer**, which turns those elements into a scrollable UI
  the user moves through. rustyfeed's −1 panel is the first
  renderer, not the only possible one.

The agent never sends HTML, layout or pixels. It sends typed,
meaningful elements; any conforming renderer can present them.
The service that runs the agent (on-device, home server, hosted)
is deliberately **later**: what exists now is the open
specification and ontology, published so other people can build
agents, renderers or sources against it if they like it. That is
why extensibility is a first-class requirement (§15, §22):
new components must be addable without breaking existing agents,
renderers or stored feeds, and the core must stay small enough
that a third party can implement it on old hardware.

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

Unknown **core** type = invalid at the publish gate, not
best-effort rendered. Extension components (`x-<vendor>:` types,
§15) are the controlled exception: they are publishable only with
a declared fallback rendering, and a renderer that does not know
one degrades to that fallback — never to a blank, a crash, or
silently dropped trust labels. rustyfeed 0.3.0 implements the
strict core only; extension components are design (§15).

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
  and ignored, never executed; unknown core item types/actions are
  rejected at the gate; extension components follow §15/§22
  (declared fallback or reject).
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
  digest with evidence, claim with assessment, guideline, skeleton,
  component-registry entry, renderer capability advertisement,
  extension component with fallback.
- Validator sketch: stage 1 = any JSON Schema 2020-12 validator over
  the schema; stage 2 = the policy checks in §9 implemented natively
  (SHACL severities: violation=reject, warning=label/demote,
  info=lint). No SHACL/ODRL/RDF engine on device.

## 15. Component registry and rendering framework

The ontology says what an element *means*; the **component
registry** says how an element type is *presented and interacted
with*, without fixing pixels. A component is the renderable form
of an item type (or of a sub-element, e.g. an evidence block or a
key-value row inside `rf:Card`). The registry is data, versioned
and published with the spec, so agents and renderers that have
never met can still agree.

```
agent ──typed elements + skeleton──▶ publish gate ──▶ feed store
                                                          │
renderer ◀──capabilities (§16)──── elements + fallback ───┘
   │
   └── typed actions (§18) ──▶ gate / local state / agent
```

### 15.1 Registry entry

Every component, core or extension, is described by one registry
entry:

```jsonc
{
  "$type": "rf:ComponentDefinition",
  "component": "rf:Poll",              // namespaced type name
  "registry": "rustyfeed:catalog/v1",  // catalog id + version
  "status": "stable",                  // experimental|stable|deprecated
  "schema": "schema://feed-item/v1#rf:Poll",  // shape of the data
  "slots": ["headline", "options", "closesAt", "evidence"],
  "actions": ["vote", "openSource", "save", "dismiss", "whyShown"],
  "fallback": {                        // mandatory, see §15.3
    "component": "rf:Card",
    "mapping": {"heading": "headline", "text": "abstract"}
  },
  "accessibility": {"role": "group", "labelFrom": "headline"},
  "since": "1.0", "deprecatedIn": null, "replacedBy": null
}
```

- `schema` — the data contract (JSON Schema fragment). Rendering
  never invents fields the schema does not define.
- `slots` — the named content regions a renderer must be able to
  present (headline, body, media, evidence, footer…). Slot
  *order and styling* are the renderer's; slot *presence and
  meaning* are the spec's.
- `actions` — the closed set of typed actions (§18) this
  component may offer. An agent cannot attach an action the
  registry entry does not declare.
- `fallback` — how to degrade (§15.3). No fallback, no
  publication: this is what makes extension safe.
- `accessibility` — semantic role and label source, so every
  renderer (including text-only and screen-reader-first ones)
  presents the same meaning.

### 15.2 Core catalog and extensions

- **Core** components live in the `rf:` namespace and in a
  versioned catalog (`rustyfeed:catalog/v1`, then `/v2`, …). The
  v1 core is the §4.2 item catalog plus its sub-elements
  (evidence block, concept chip, label set, why-shown panel).
  Core changes follow §13/§22: additive within a version,
  breaking change = new catalog version.
- **Extension** components live in a vendor namespace:
  `x-<vendor>:<Name>` (e.g. `x-acme:StockChart`). The vendor
  prefix is claimed in the public registry (§22); names are
  never reused with different meaning.
- An extension definition must include: schema, slots, actions
  (core actions only, or extension actions namespaced the same
  way), fallback to a core component, accessibility role, and
  at least one example element. Extension data travels inside
  the element under its namespaced type; core fields
  (provenance, labels, expiry, evidence) are still mandatory —
  an extension cannot opt out of trust (§20).
- Renderers may implement any subset of extensions. Agents may
  emit extensions only when the target renderer advertises them
  (§16) **or** the element carries its fallback inline, so an
  older renderer still shows something truthful.

### 15.3 Fallback rendering — degrade, never break

Fallback is a ladder, applied by the renderer, in order:

1. Native component (renderer knows the type).
2. Declared fallback component with the registry `mapping`
   (e.g. `x-acme:StockChart` → `rf:Card` with heading + summary
   text + `openSource` action).
3. Generic `rf:Card` built from core fields every element has:
   headline, abstract/text, source, time, labels.
4. Text line: headline + source + time, if even the card
   cannot render (very old device, text-only client).

Rules at every rung: trust labels, provenance affordance
(`whyShown`) and expiry are preserved; actions shrink to the
intersection the fallback supports; the element is never
silently dropped because its type is unknown, and never
rendered as raw JSON/HTML. The publish gate rejects extension
elements whose fallback mapping references missing core fields.

## 16. Capability negotiation

Before an agent builds a feed for a renderer, the renderer
advertises what it can present; the agent builds within that, or
supplies fallbacks. Negotiation is declarative data, exchanged
over the same transports as §11 (IPC resource, bundle header,
HTTP), never inferred from a user-agent string.

```jsonc
{
  "$type": "rf:RendererCapabilities",
  "renderer": {"id": "rustyfeed-android", "version": "0.3.0"},
  "schemaVersions": [1],
  "catalogs": ["rustyfeed:catalog/v1"],
  "components": ["rf:Post", "rf:Article", "rf:Digest", "rf:Card"],
  "actions": ["openSource", "save", "dismiss", "muteTopic", "whyShown"],
  "media": {"images": "optional-off", "video": "poster-only"},
  "limits": {"maxElementsPerWindow": 100, "maxTextChars": 4000},
  "accessibility": {"screenReader": true, "reducedMotion": true}
}
```

- The agent answers with elements using only advertised
  components/actions, or extension elements with inline
  fallback (§15.2). Emitting an unadvertised component without
  fallback is a gate-rejectable error, retryable with the
  capability set attached.
- Capabilities also bound cost: element/text/media limits let
  old devices refuse work they cannot present, instead of
  janking at scroll time.
- Negotiation is per renderer *and* per user setting (images
  off, reduced motion, larger text): the advertised set is the
  intersection of what the software can do and what the user
  allows.
- A stored feed outlives any one renderer: elements keep their
  full typed form in the store; capability filtering happens
  at presentation/skeleton time, so upgrading a renderer
  unlocks richer rendering of the same feed.

## 17. Meaning vs presentation

The ontology carries **semantics**; the renderer owns
**presentation**. This split is what lets one agent-built feed
render in a launcher panel, a desktop app, a watch glance or a
screen reader without the agent knowing any of them.

- The agent states what an element *is* and how much it
  *matters*: type, concepts, evidence, ranking signals, and
  bounded **emphasis hints** — `emphasis: low|normal|high`,
  `density: compact|full`, `mediaRole: none|thumbnail|hero`.
  Hints are advisory; a renderer may ignore them (small
  screen, accessibility setting, user preference) without
  violating the spec.
- The agent never states pixels, colours, fonts, absolute
  sizes, layout coordinates, animation, or HTML/CSS. There is
  no field for them; the schema rejects them. This is a trust
  boundary as much as a design choice: presentation control is
  how feeds become dark-pattern surfaces.
- The renderer owns layout, theme, typography, spacing,
  motion, and platform idioms (chips vs tabs, swipe vs
  buttons), subject to two spec constraints: trust labels and
  why-shown must be present and reachable (§20), and slot
  meaning must not be misrepresented (a claim's assessment is
  never styled to look like the source author's words; agent
  voice ≠ author voice, §3).
- User presentation preferences (theme, density, images,
  motion) always outrank agent hints.

## 18. Actions as typed data

Interaction is data, not callbacks or URLs the agent invents.
Every action an element offers is a typed record with declared
effect, so any renderer can implement it, the gate can police
it, and the audit log can explain it.

```jsonc
{
  "$type": "rf:ActionOffer",
  "action": "muteTopic",
  "target": {"item": "urn:rf:item:…", "concept": "rf:concept:…"},
  "effect": "local-preference",   // see table
  "confirmation": "none",          // none|confirm|strong-confirm
  "reversible": true
}
```

| Effect class | Meaning | Examples |
| --- | --- | --- |
| `navigate` | leave the feed to a declared destination | `openSource` |
| `local-state` | change only this device's feed state | `save`, `dismiss`, `snooze` |
| `local-preference` | change future ranking/selection | `muteSource`, `muteTopic`, `followTopic` |
| `explain` | show provenance/why-shown/evidence | `whyShown` |
| `report` | send a complaint to gate/operator | `report` |
| `source-write` | act on the origin service, user's account | `vote`, `rsvp` |
| `agent-request` | ask the agent for more (bounded) | `moreLikeThis`, `summariseThread` |

Rules: actions come only from the component's registry entry
(§15.1); `source-write` requires the user's own account on
that service, explicit tap, and is never agent-initiated;
`agent-request` is rate-limited by the gate and cannot change
the guideline, quotas or mutes (§10); every executed action is
recorded as an `rf:Action` (§4.1) — local feedback is ranking
input, never published. Extension actions are namespaced
(`x-<vendor>:<name>`), must declare effect class and
confirmation level, and degrade to *absent* (not to a guess)
on renderers that do not know them.

## 19. The feed as maintained state

A feed under this spec is not a stream of posts; it is a
**maintained document** the agent curates over time. RSS asks
"what is new?"; this spec asks "what should this user see
now, in this window, and why?".

- **Lifecycle operations**, all through the gate (§9, §10):
  `publish` (new element), `update` (new version of an
  addressable element, `replaces` the old), `supersede`
  (correction that must be visible as a correction),
  `retract` (`rf:Tombstone` with reason — the element leaves
  skeletons, the tombstone remains auditable), `expire`
  (mandatory `expiresAt` on agent elements; expiry is
  automatic, not agent-remembered).
- **Skeleton per window** (§3, §7): for each time window the
  agent (or the local ranker) publishes an ordered list of
  element refs with inclusion reasons and ranking signals.
  Why-shown is therefore data the renderer displays, not an
  explanation invented after the fact. Windows are views over
  one maintained store, not separate feeds.
- **Diffs, not re-dumps**: updates travel as element versions
  + skeleton changes with idempotency keys (§9), so a
  renderer can animate/announce "2 new, 1 corrected, 1
  retracted" instead of silently reshuffling what the user
  already read. Read state survives updates of the same
  element; a superseded element the user already read shows
  its correction state.
- **Staleness is explicit**: every skeleton carries
  `generatedAt` and the guideline version; a renderer shows
  feed age and must not present an expired skeleton as fresh.
  If the agent stops maintaining the feed, elements expire
  and the feed visibly empties rather than fossilising.

## 20. Trust and labels are ontology, not decoration

Provenance (§5), evidence (§6) and labels are part of the
element data model. A conforming renderer **must** surface
them; they are not optional UI polish an implementation may
skip to look cleaner.

Mandatory label vocabulary (closed set, extensible only via
§22): `ai-generated`, `ai-summarised`, `single-source`,
`stale`, `opinion`, `advice`, `sponsored`, `unsigned`,
`quarantined-released`, `corrected`, `retracted`. Each label
is an assertion with issuer (gate, agent, source) and reason,
in the ATProto sense (§2): labels are statements *about* an
element, never edits to it, and a renderer must not let an
agent remove a gate-issued label.

Renderer obligations: labels visible without opening the
element (at least the safety-relevant subset: ai-generated,
single-source, sponsored, advice, corrected); `whyShown`
reachable in one interaction from every element; agent voice
visually distinct from author voice; signature status (§12)
shown for agent elements. Fallback rendering (§15.3)
preserves all of this — degrading presentation must never
degrade trust information.

## 21. Conformance levels

So "supports the spec" means something checkable, conformance
is claimed per role and level. A public test suite (schema
validation, gate cases, fallback cases, label cases) is part
of the spec deliverable; claiming a level means passing it.

**Agent** (builds/maintains a feed):
- **A1 — Publisher**: emits schema-valid core elements with
  provenance, evidence where required, expiry; handles gate
  errors and dedupe.
- **A2 — Maintainer**: A1 + updates/supersede/retract,
  skeletons with why-shown reasons, capability-aware output
  (§16), quota/rate-limit compliance without gate rejection
  as the normal path.
- **A3 — Extension producer**: A2 + extension components with
  declared fallback and examples (§15.2).

**Renderer** (presents a feed):
- **R1 — Core renderer**: renders the core catalog, fallback
  ladder (§15.3), mandatory labels + why-shown (§20), core
  actions (§18), accessibility roles.
- **R2 — Negotiating renderer**: R1 + capability advertisement
  (§16), user presentation preferences outranking hints
  (§17), maintained-state diffs/staleness (§19).
- **R3 — Extension renderer**: R2 + named extension
  components, still degrading unknown ones per §15.3.

**Gate/host** (stores, validates, serves a feed):
- **G1 — Validating host**: stage-1+2 gate (§9), quarantine,
  audit log, pause/kill switch, tombstone/expiry enforcement.
- **G2 — Multi-renderer host**: G1 + capability-filtered
  skeletons per renderer, trust tiers (§12), export adapters
  (§11).

rustyfeed 0.3.0 is approximately R1/G1 for the core catalog
with an A1/A2-shaped local interface; the levels exist so
other implementations can state precisely what they do.

## 22. Extension governance and versioning

Openness needs a process, or extensions become fragmentation.

- **Namespaces**: `rf:` is reserved for the core. Vendors
  claim `x-<vendor>:` by registering the prefix, a contact,
  and their component definitions in the public registry
  (a directory in the spec repo until a standalone home is
  chosen, §23). First claim wins; prefixes are never
  reassigned.
- **Stability**: a published component definition is
  immutable in meaning. Additive optional fields may be added
  under the same name; any breaking change (removed/renamed
  field, changed semantics, narrower action set) requires a
  new component name or a new catalog version (§13).
  Deprecation marks `status: deprecated` + `replacedBy`;
  deprecated components remain renderable via fallback
  forever — stored feeds must not rot.
- **Promotion to core**: an extension used by multiple
  independent agents/renderers, with a stable definition and
  test cases, may be proposed for the next core catalog
  version. Promotion copies the definition into `rf:` with a
  mapping from the extension name; the extension name keeps
  working via fallback/alias.
- **Spec versioning**: the ontology, core catalog, schema and
  context version together (`schemaVersion`, `catalogId`,
  §13). Editorial clarifications that change no validation
  outcome are patch-level; new optional core fields/components
  are minor; anything that makes a previously valid element
  invalid is major and needs a new `schemaVersion`.
- **Licence intent**: the specification text, ontology,
  schemas and examples are meant to be open for anyone to
  implement (licence choice itself is §23.7); conformance
  claims (§21) are the only gate on using the name.


## 23. Open decisions for Adam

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
