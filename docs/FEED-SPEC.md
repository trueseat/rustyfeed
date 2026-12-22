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

Update 2026-12-21 (declarative component composition, §23):
new UI components are buildable from existing primitives as
ontology data, with no renderer code change. §23 is
**implemented in rustyfeed 0.4.0** (propose/approve lifecycle,
gate slot validation, primitive renderer, seeded built-ins
`x-rustyfeed:PriceCard` / `x-rustyfeed:MatchResult`), except
its design-only parts (§23.14: signing of definitions,
community registry, promotion to core).

Update 2026-12-21 (extension endpoint protocol, §24): design
for a shared JSON-LD feed document maintained by an extension
endpoint and read/gate-validated/rendered by the client —
document shape, discovery, fetch/auth/signing, trust and
quarantine, privacy disclosure, action companion endpoint,
static hosting profile. **Design only**, owner decision:
spec first, no implementation yet.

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
strict core only; native extension components remain design
(§15), while declarative composite components — new
components composed from closed primitives as ontology data,
carried on a core item type — are implemented in 0.4.0 (§23).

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
  `feed.publish_skeleton`, `feed.propose_component`,
  `feed.list_components` (composite definitions, §23 — proposal
  only; approval is the user's, never the agent's). One narrow
  publish tool; no generic
  write/run/fetch-anything. JSON Schema in/out, `structuredContent`,
  structured errors. Annotations (`readOnlyHint` etc.) are hints,
  not security proof.
- **Resources** (app/user): `guideline://{id}/{version}`,
  `schema://feed-item/v1`, `catalog://feed/v1`,
  `components://registry`, `capabilities://renderer` (§23.9),
  user preferences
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
- **HTTP extension endpoint**: a producer maintains a shared
  JSON-LD feed document (skeleton+items+component definitions+
  guideline reference); the client fetches, gate-validates and
  renders it — designed in §24 (discovery, conditional GET,
  auth, signing, action companion endpoint, static hosting
  profile; static-profile client implemented in 0.5.0).
  rustyhome itself
  stays offline; only rustyfeed (the companion) has `INTERNET`.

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
  extension component with fallback, composite component
  definitions (PriceCard, MatchResult) and an item using one
  (§23), extension-endpoint document, well-known listing and
  action request (§24).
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
- The authorable form of an extension is the declarative
  composite (§23, implemented in 0.4.0): instead of a schema +
  fallback mapping for renderer-native code, the definition
  carries typed slots and template/fallback node trees over
  closed primitives, so no renderer code change is needed.
  It is proposed by an agent and approved by the user (§23.8);
  until approved it renders via the item fallback (§23.7).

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
- Composite components extend the advertisement with
  primitives, composition limits and approved definition
  name+version pairs (`capabilities://renderer`, §23.9).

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
`quarantined-released`, `corrected`, `retracted`,
`component-fallback` (gate-issued when an item's composite
definition is unknown/unapproved and its item fallback is
rendered instead, §23.6). Each label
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
  declared fallback and examples (§15.2); for composites,
  proposing definitions and using approved ones per §23.13.

**Renderer** (presents a feed):
- **R1 — Core renderer**: renders the core catalog, fallback
  ladder (§15.3), mandatory labels + why-shown (§20), core
  actions (§18), accessibility roles.
- **R2 — Negotiating renderer**: R1 + capability advertisement
  (§16), user presentation preferences outranking hints
  (§17), maintained-state diffs/staleness (§19).
- **R3 — Extension renderer**: R2 + named extension
  components, still degrading unknown ones per §15.3; for
  composites, the closed primitive catalog and §23.7 ladder
  per §23.13.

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
  chosen, §24). First claim wins; prefixes are never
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
  implement (licence choice itself is §24.7); conformance
  claims (§21) are the only gate on using the name.


## 23. Declarative component composition — new components as ontology data

Status: **implemented in rustyfeed 0.4.0** (definition
validation, proposal/approval lifecycle, gate slot validation,
primitive renderer, seeded built-ins, registry/capability
resources), except the design-only parts listed in §23.14
(signing of definitions, community registry, promotion to
core). This section is the concrete form of the
extension mechanism sketched in §15.2/§22: §15.1 describes a
renderer-implemented component in a catalog; this section
defines an **authorable** component that any agent can propose
as pure ontology data.

### 23.1 Rationale

The owner requirement (2026-12-21): *new UI components must be
buildable from existing components as ontology information,
without renderer code changes.* A price card, a match result,
a departure board — the agent should not need a new app
release, and the renderer should not need to trust agent code.

So a composite component is **data**: a named, versioned
definition whose template is a bounded tree of closed,
renderer-implemented primitives (§23.2), bound to typed slots
(§23.4). The renderer already knows how to draw every
primitive; a new component is only a new arrangement of them,
plus a mandatory fallback arrangement. This keeps the §17
split intact — the definition says what the element *means*
and how its parts group; the renderer still owns pixels,
theme, typography and platform idioms, and may reflow the
arrangement (a `row` wraps or stacks on a narrow screen, a
`stack` degrades to a `column`) without violating the spec.

Composites are not new item types. An item using one keeps a
core `$type` (typically `rf:Card`) and all core fields —
provenance, evidence, labels, expiry, actions (§23.6) — so
trust machinery (§20) applies unchanged, and a renderer that
knows nothing about composites still shows the item's
declared fallback (§23.7).

### 23.2 Primitives (closed catalog)

The primitive set is closed and renderer-implemented. A
definition cannot invent a primitive, and an unknown `kind`
is rejected at proposal time, never best-effort rendered.
Every node is `{"kind": …}` plus only the fields listed for
that kind; unknown fields are rejected (§23.5).

| Kind | Fields (besides `kind`) | Meaning |
| --- | --- | --- |
| `text` | `bind` xor `value`, `prefix`?, `suffix`?, `style`? | a line of plain text |
| `heading` | `bind` xor `value`, `prefix`?, `suffix`? | prominent title text |
| `badge` | `bind` xor `value`, `prefix`?, `suffix`? | short status chip (e.g. `-19%`, `78'`) |
| `divider` | — | horizontal separator |
| `keyValue` | `label`, `bind` xor `value` | labelled fact row (`label` is a required literal string) |
| `progress` | `label`?, `bind` xor `value`, `max`? | proportion bar: `value`/`max`, clamped to 0–1 (`max` defaults to 1 when value ≤1, else 100) |
| `checklist` | `bind` | checklist rows from a `checklist` slot (≤20 entries) |
| `image` | `bind` xor `value`, `alt`? xor `altBind`? | image from an **https** URL only, with alt text; subject to the user's images setting (§16/§17) |
| `action` | `label`, `action` | a typed action offer (§18) with a literal `label` |
| `chartLite` | `label`?, `bind` | small chart over a `series` slot (≤32 points) |
| `row` | `children` | children side by side (renderer may wrap/stack) |
| `column` | `children` | children top to bottom |
| `stack` | `children` | children layered, later over earlier (renderer may degrade to `column`) |

Leaf rules, all kinds:

- Where a kind takes `bind`/`value`, exactly one of them:
  `bind` is a binding (§23.4), `value` a literal of the
  kind's expected type — never both, never neither.
  `checklist` and `chartLite` are bind-only (their data
  always comes from a slot); `divider` takes neither;
  containers take a nonempty `children` array.
- `style` exists only on `text`, from the closed set
  `normal|muted|accent|error` (default `normal`).
  `prefix`/`suffix` exist only on `text`/`heading`/`badge`,
  as literal strings shown around the bound/literal text
  (suppressed when the bound value is absent/empty). There
  is no field for colour, font, size, spacing or
  coordinates (§17).
- An `action` node's `action` comes from the closed action
  catalog (§10/§18: `openSource`, `save`, `dismiss`,
  `muteSource`, `muteTopic`, `whyShown`, `report`) and its
  `label` is a literal string — a definition cannot invent
  an action, a URL or a callback. `source-write` actions
  (`vote`, `rsvp`) are not available to composites.
- An `image` URL must be `https:`; any other scheme is
  rejected. `alt` (literal) or `altBind` (binding) gives
  the accessible text. Images remain optional/off by user
  setting — the node degrades to its alt text, the rest of
  the component still renders.

### 23.3 Component definition shape

A composite definition is one ontology object:

```jsonc
{
  "$type": "rf:ComponentDefinition",
  "id": "urn:rf:component:x-rustyfeed:PriceCard:1",
  "name": "x-rustyfeed:PriceCard",   // x-<vendor>:<Name>, §22 namespaces
  "version": 1,                       // immutable per name+version, §23.10
  "title": "Price card",
  "description": "A product/offer price with optional discount, …",
  "slots": [                          // typed inputs, §23.4 (≤24)
    {"name": "product", "type": "string", "required": true},
    {"name": "price", "type": "string", "required": true},
    {"name": "history", "type": "series", "required": false}
  ],
  "template": { /* node tree, §23.2 */ },
  "fallback": { /* node tree, REQUIRED, §23.7 */ },
  "labels": ["price"],
  "sample": { /* slot values, validated like item data */ },
  "provenance": {}
}
```

- `name` matches `(rf|x-<vendor>):<Name>` with a
  capitalised local name. Agent-proposed composites use
  their vendor namespace `x-<vendor>:` (§15.2/§22); `rf:`
  is reserved for core/promoted components. Even the
  built-ins are `x-rustyfeed:PriceCard` and
  `x-rustyfeed:MatchResult` (§23.8). `version` is an
  integer 1–999; `id` is a nonempty, whitespace-free
  identifier (a `urn:…` by convention).
- Required fields: `$type`, `id`, `name`, `version`,
  `title`, `template`, `fallback`. `description`, `slots`
  (default none), `labels`, `sample` and `provenance` are
  optional; unknown fields are rejected, except
  underscore-prefixed extensions, which are preserved and
  ignored (§13).
- `title`/`description` are human-facing: they are what the
  user reads in Review before approving (§23.8), so they
  must describe what the component shows, in plain words.
- `fallback` is a second, simpler node tree and is
  **required**: a definition without one is rejected at
  proposal. No fallback, no component (§15.3).
- `sample`, when present, is slot data validated exactly
  as item data (§23.6) — required slots present, types
  checked. It exists so Review can preview the component,
  and so other implementers have a test vector, without a
  real item. Proposals should always carry one.
- `labels` is an array of plain-text strings (≤16, e.g.
  `["price"]`, `["sport"]`) shown in Review and the
  registry listing; `provenance` is an object recording
  who proposed the definition (agent id, signature status
  where known — the §5 shape family). Both travel with the
  definition (§23.11); script/code-shaped keys inside
  `provenance` are rejected like anywhere else (§23.5).
- A composite definition is distinguished from a §15.1
  catalog entry by carrying `name`+`version`+`template`
  instead of `component`+`registry`+`schema`. Once approved,
  a composite is listed in the registry alongside core
  components (§23.9); it does not become a core component.

Full examples:
[`component-definition-price-card.json`](spec/examples/component-definition-price-card.json),
[`component-definition-match-result.json`](spec/examples/component-definition-match-result.json).

### 23.4 Slots and bindings

Slots are the component's typed inputs. Each slot is
`{"name", "type", "required"}` with `type` from the closed
set `string|number|boolean|series|checklist|url`:

| Slot type | Data value | May bind to |
| --- | --- | --- |
| `string` | plain-text string ≤1000 chars | `text`, `heading`, `badge`, `keyValue`, `image`/`altBind` |
| `number` | finite JSON number | `progress`; also text-like kinds, rendered as text (e.g. a score) |
| `boolean` | `true`/`false` | text-like kinds, rendered as text |
| `series` | array of ≤32 finite numbers | `chartLite` |
| `checklist` | array of ≤20 entries, each a string ≤500 chars or `{"label", "done"?}` | `checklist` |
| `url` | https URL string ≤2048 chars | `image`; also text-like kinds, rendered as text |

A leaf's `bind` is a **binding name only**, one of:

- `"slotName"` — a slot declared in this definition
  (identifier, ≤64 chars); or
- `"$item.<field>"` — a field of the item using the
  component, e.g. `"$item.headline"`, `"$item.abstract"`
  (dot-separated identifier path into the item object;
  core fields are the intended targets).

Nothing else is a binding: no indexing, no arithmetic, no
conditionals, no string templates, no other `$…` forms. A
binding to an undeclared slot, or a slot whose type the
kind cannot present (e.g. `chartLite` bound to a `string`
slot), is rejected at proposal time — the template is
fully checked against the slot declarations before a human
ever sees it in Review. `$item.…` binds resolve against
the item at render time; a missing field resolves empty.

Optional-slot semantics: if item data omits an optional
slot (or gives `null`, which counts as absent), nodes
bound to it resolve empty — empty text (prefix/suffix
suppressed), empty checklist/chart, progress 0, image alt
text. There is no conditional logic — presence is the
only switch, so templates should put optional content in
nodes that read fine when empty. Required slots must be
present in `sample` (when given) and in every item's
`data` for an approved definition (§23.6).

### 23.5 Bounds and safety — data, not code

A definition is inert data. It contains no scripts, code,
expressions, HTML/CSS or URLs to fetch (image URLs are
rendered under the images setting, never executed or
prefetched as code). The only iteration is the renderer
walking a bounded tree and bounded typed arrays
(`checklist`, `chartLite`); the only choice is
optional-slot presence (§23.4). Every limit is enforced by
the gate at proposal time and again for item data:

| Bound | Limit |
| --- | --- |
| Tree depth (root = 1), template and fallback each | ≤6 |
| Nodes, template + fallback combined | ≤64 |
| Children per container | ≤16 |
| Slots per definition | ≤24 |
| Definition strings (title, labels, literals, prefix/suffix, …) | ≤500 chars |
| Data `string` slot values | ≤1000 chars (checklist labels ≤500, `url` ≤2048) |
| `series` points | ≤32 |
| `checklist` entries | ≤20 |

All strings are plain text: HTML markup is rejected
wherever it appears. Rejection, not truncation: exceeding
a bound, an unknown `kind`/`style`/action/slot type, an
unknown field in the definition or node tree
(underscore-prefixed extensions excepted at definition top
level and in item `data`, §13), a non-https image/url, or
a binding that does not resolve (§23.4) makes the proposal
invalid with a structured, retryable error (§9) so the
proposing agent can fix it. Item `data` is size-bounded
even before its definition is known, so an unknown
component cannot smuggle an unbounded payload past the
gate on fallback text alone. A definition that passes is
safe to render on old hardware by construction: worst-case
work is known before approval, which is what makes
user approval (§23.8) a meaningful, reviewable decision
rather than a leap of faith.

### 23.6 Using a composite in an item; gate behaviour

An item opts into a composite with a top-level `component`
object; everything else about the item is unchanged core
ontology:

```jsonc
{
  "$type": "rf:Card",
  "id": "urn:rf:item:price-headphones-2026-12-21",
  "headline": "Example headphones — 1 299 zł",
  /* …core fields: provenance, evidence, expiry, actions… */
  "component": {
    "definition": "x-rustyfeed:PriceCard",
    "version": 1,
    "data": {"product": "Example headphones", "price": "1 299 zł",
             "discount": "-19%", "shop": "example.org"},
    "fallback": {"headline": "Example headphones — 1 299 zł",
                 "text": "Price dropped from 1 599 zł at example.org."}
  }
}
```

`component.fallback` (`headline`/`text`, at least one
nonempty) is what renders when the definition is unknown
or unapproved. Agents should include it on every item that
uses a component — the same item may reach a renderer or
device where the definition is not approved, and it must
still render truthfully there (§15.3) — and the gate
**requires** it in exactly that case (below). The JSON
Schema ([`feed-item.schema.json`](spec/feed-item.schema.json))
carries the optional `component` property with this shape
(`definition`+`version` required, `data`/`fallback` as
above); slot-level checking is stage-2 gate work, since
the schema cannot know a definition's slots.

Gate behaviour for an item with `component`:

- **Definition approved** (exact `name`+`version`): `data`
  is validated against the definition's slots — required
  slots present (non-`null`), every value of the declared
  type and within §23.5 bounds, no undeclared data keys
  (underscore-prefixed extensions excepted). Invalid data
  is rejected with a structured error (the agent can
  correct and republish); it is never silently rendered
  via fallback, which would hide agent bugs.
- **Definition unknown or unapproved** (never proposed,
  still in Review, or rejected/disabled): the item may
  still publish if it passes the ordinary gate, provided
  it carries fallback text; it renders that fallback and
  carries the gate-issued label `component-fallback`
  (§20). The item is not quarantined merely for
  referencing an unapproved definition, and referencing
  one never approves it.
- **Unknown/unapproved and no fallback text**: rejected.
  No fallback, no publication (§15.3) — an item whose
  component nobody here has approved must still say
  something truthful in plain text.

Example item:
[`item-with-component.json`](spec/examples/item-with-component.json).

### 23.7 Fallback ladder interaction

Composites slot into the §15.3 ladder; they do not replace
it. For an item with `component`, the renderer applies, in
order:

1. **Template** — definition approved locally and the
   renderer supports every primitive the template uses:
   render `template` bound to `data`.
2. **Definition fallback tree** — definition approved but
   its template cannot resolve/render here (structural
   mismatch, or a renderer lacking a primitive/capability
   the template needs; images off is *not* this case —
   that only degrades the image node to alt text): render
   the definition's `fallback` tree, bound to the same
   `data`.
3. **Item fallback** — definition unknown/unapproved on
   this device/renderer: render the item's
   `component.fallback` text as a generic card, labelled
   `component-fallback`.
4. **Generic card / text line** — §15.3 rungs 3–4 from core
   fields (headline, abstract/text, source, time, labels),
   if even the item fallback cannot render.

At every rung: trust labels, provenance/`whyShown`
affordance and expiry are preserved (§20, §23.11); actions
shrink to the intersection the rung supports; the item is
never silently dropped and never rendered as raw JSON.

### 23.8 Proposal, approval, lifecycle

Definitions enter the system only as **proposals**; approval
is always a human decision:

1. **Propose.** An agent proposes a definition via the
   `feed.propose_component` tool (§10), or a definition
   arrives as an `rf:ComponentDefinition` entry in an
   imported `.rf.json` bundle (§11). The gate validates
   shape, bounds, bindings and sample (§23.4/§23.5);
   invalid proposals are rejected with structured errors.
2. **Quarantine.** A valid proposal lands in
   proposed/quarantine state, visible in the Review queue
   with its title, description, labels, proposer and a
   preview rendered from `sample` (fallback tree if the
   template cannot resolve).
   **Definitions are never auto-approved** — the guideline
   approval mode (§8/§9, including auto+quarantine) governs
   items, not components. An agent cannot approve its own
   definition, and publishing items that use it does not
   approve it (§23.6).
3. **Approve or reject.** The user approves or rejects in
   Review. Approval is per exact `name`+`version` (§23.10)
   and takes effect for rendering and for the capability
   advertisement (§23.9). Rejected definitions behave as
   unknown for gate/rendering purposes (§23.6/§23.7).
   The user can also **disable an approved definition**
   (reject it after approval): its items drop to the
   item-fallback rung from then on, labelled
   `component-fallback`. Proposals and decisions are
   audited (§9).

The two built-ins, `x-rustyfeed:PriceCard` v1 and
`x-rustyfeed:MatchResult` v1, are seeded approved with the
app — the one exception to proposal-first, since they ship
as part of the renderer itself and are listed like any
approved definition. Seeding never resurrects a definition
the user rejected: a rejected built-in stays rejected.
Everything else, including definitions imported from a
bundle shared by someone else, starts as a proposal on
the receiving device: **importing is proposing, never
approving** (§23.10).

### 23.9 Capability negotiation

§16 negotiation extends to composites. The renderer
advertises, via the `capabilities://renderer` resource, the
primitives it implements, the limits it enforces, and the
definitions it has approved; the agent lists definitions
and their state via `feed.list_components` and the
`components://registry` resource:

```jsonc
{
  "primitives": ["text", "heading", "badge", "divider", "keyValue",
                 "progress", "checklist", "image", "action",
                 "chartLite", "row", "column", "stack"],
  "maxDepth": 6, "maxNodes": 64, "maxChildren": 16, "maxSlots": 24,
  "slotTypes": ["string", "number", "boolean", "series",
                "checklist", "url"],
  "actions": ["openSource", "save", "dismiss", "muteSource",
              "muteTopic", "whyShown", "report"],
  "approvedComponents": [
    {"name": "x-rustyfeed:PriceCard", "version": 1, "title": "Price card"},
    {"name": "x-rustyfeed:MatchResult", "version": 1, "title": "Match result"}
  ],
  "approvedComponentNames": ["x-rustyfeed:PriceCard",
                             "x-rustyfeed:MatchResult"]
}
```

`feed.list_components` / `components://registry` list
approved and proposed definitions with name, version,
title, description, status, labels, slots, sample and
proposer; approved entries also carry the full definition,
so an agent can reuse one exactly. (The §16
`rf:RendererCapabilities` advertisement remains the general
form; `capabilities://renderer` is the composition-focused
resource above.)

An agent building for this renderer should use approved
definitions (exact name+version) when it wants the rich
rendering, propose new definitions ahead of using them
(§23.8), and include the item fallback (§23.6) —
capabilities describe this renderer today, not every
renderer the stored feed may meet (§16). A definition whose
template uses a primitive the renderer does not advertise
is still proposable; it renders via its fallback tree
(§23.7 rung 2) until the renderer catches up.

### 23.10 Versioning, sharing, promotion to core

- **Immutable per name+version.** Once proposed, a
  `name`+`version` pair's content never changes:
  re-proposing a name+version that is already proposed or
  approved is rejected as a duplicate — change means
  `version`+1, proposed and approved afresh. (A previously
  *rejected* name+version may be re-proposed, replacing
  the rejected entry and going through Review again.)
  Items pin the exact version they were published
  against; approving v2 does not re-render v1 items
  through v2, and v1 stays renderable while approved
  (stored feeds must not rot, §22).
- **Sharing.** A definition is plain JSON and travels in
  `.rf.json` bundles (§11); an approved definition can be
  retrieved in full via `feed.list_components` (§23.9) to
  share it. On the
  receiving device it enters as a proposal (§23.8): the
  recipient's Review approval is what makes it render
  richly there, regardless of its state on the sender's
  device. Until then, items using it render their item
  fallback, labelled `component-fallback`.
- **Promotion to core** follows §22: a composite used by
  multiple independent agents/renderers, with a stable
  definition and test cases (its `sample` is the first),
  may be proposed for the next core catalog version, copied
  into `rf:` with a mapping from the `x-<vendor>:` name,
  which keeps working via alias/fallback. Promotion is a
  spec-governance process, design-only in 0.4.0 (§23.14) —
  no definition is promoted automatically by popularity,
  and approval on one device says nothing about core status.

### 23.11 Labels, provenance, meaning vs presentation

- **Labels survive composition.** Item labels (§20 —
  `ai-generated`, `single-source`, `sponsored`, …) are
  rendered with the composite exactly as with a core card,
  on the template rung and on every fallback rung; a
  template has no node kind that can hide, move or restyle
  them away, and gate-issued labels (including
  `component-fallback`) cannot be removed by agent or
  definition. The definition's own labels (§23.3) likewise
  stay attached to it in Review and in the registry
  listing.
- **Provenance survives composition.** The item's
  provenance (§5) and `whyShown` record are reachable from
  a composite-rendered item in one interaction, as from any
  element (§20); the definition's own provenance (who
  proposed it) is shown in Review/registry. A composite
  never makes agent content look like source-author content
  (§3/§17): agent voice stays distinct at every rung.
- **Meaning vs presentation (§17) applies inside the
  template.** Slots and grouping carry meaning; `style` is
  the only presentation hint and only from
  `normal|muted|accent|error`. No colours, fonts, sizes,
  coordinates, animation or HTML — the schema/gate rejects
  them because there is no field to put them in. Renderer
  layout, theme and user preferences (density, images,
  motion, text size) outrank the template's arrangement.

### 23.12 Worked example: PriceCard

`x-rustyfeed:PriceCard` v1 (full definition:
[`component-definition-price-card.json`](spec/examples/component-definition-price-card.json) —
the seeded built-in, verbatim) declares slots `product`/
`price` (required strings), `oldPrice`/`discount`/`shop`
(optional strings) and `history` (optional series). Its
template is a `column`: heading bound to `product`, a `row`
of discount `badge`, accent `price` text and muted
parenthesised `oldPrice`, a `chartLite` labelled “Price
history” over `history`, a `keyValue` “Shop” row, and an
`openSource` action labelled “Open source”. Its fallback
tree is simpler and leans on the item itself: heading bound
to `$item.headline`, `price` with a “Price: ” prefix, muted
`$item.abstract`.

The item in
[`item-with-component.json`](spec/examples/item-with-component.json)
uses it with data `{product: "Example headphones", price:
"1 299 zł", oldPrice: "1 599 zł", discount: "-19%",
history: [1599, 1499, 1399, 1299], shop: "example.org"}`
and item fallback headline/text. On a device where
PriceCard v1 is approved (it is seeded approved), the gate
validates the data against the slots and the renderer
draws the template; omit `history` and the chart resolves
empty (§23.4). On a device where the definition is
unknown, the same item renders “Price dropped from
1 599 zł at example.org.” labelled `component-fallback`,
with its evidence, provenance, `whyShown` and actions
intact. No renderer release was needed to add this
component — only the definition, and the user's approval
of it.

`x-rustyfeed:MatchResult` v1
([`component-definition-match-result.json`](spec/examples/component-definition-match-result.json),
also verbatim built-in) shows the numeric side: required
`homeTeam`/`awayTeam` strings, `homeScore`/`awayScore`
numbers bound into headings, optional `minute` badge,
optional `possession` number driving `progress` with
`max: 100`, optional `scorers` checklist of
`{label, done}` entries.

### 23.13 Conformance additions

Extending §21; claiming a level with composites means
passing the corresponding cases in the public test suite
(definition validation, bounds, binding checks, gate slot
validation, fallback rungs, label preservation):

- **Agent A3** (§21 extension producer): proposes
  definitions only via `feed.propose_component`/bundle,
  with fallback tree and valid `sample`; uses approved
  name+version pairs from capability negotiation (§23.9);
  includes `component.fallback` text (required whenever
  the definition is not approved on the target); treats
  unknown/unapproved rendering (fallback + label) as a
  normal outcome, not an error to retry around.
- **Renderer R3** (§21 extension renderer): implements the
  closed primitive catalog within §23.5 bounds, renders
  approved composites from their templates, degrades per
  §23.7, advertises primitives/limits/approved components
  (§23.9), and preserves labels/provenance/`whyShown` at
  every rung. A renderer below R3 still renders composite
  items via the item fallback — that is R1 behaviour, not
  a failure.
- **Gate/host** (composite duties, on top of G1):
  validates definitions (shape, bounds, bindings, sample)
  and item data against slots; never
  auto-approves a definition; keeps proposed/approved/
  rejected state per name+version; serves
  `feed.list_components`, `components://registry` and
  `capabilities://renderer`; audits proposals, approvals,
  rejections and disabling.

rustyfeed 0.4.0 implements the R3 renderer and gate
behaviour above for composites on top of its §21 position;
the agent side is
the same MCP-shaped local interface (§10).

### 23.14 Implemented vs design-only

| Piece | State |
| --- | --- |
| Definition shape, primitives, slots/bindings, bounds (§23.2–§23.5) | implemented in 0.4.0 |
| Item `component` use, gate slot validation, fallback + `component-fallback` label (§23.6–§23.7) | implemented in 0.4.0 |
| `feed.propose_component`, Review approval (never auto), reject/disable, bundle import of definitions (§23.8) | implemented in 0.4.0 |
| Seeded approved `x-rustyfeed:PriceCard` / `x-rustyfeed:MatchResult` v1 | implemented in 0.4.0 |
| `feed.list_components`, `components://registry`, `capabilities://renderer` (§23.9) | implemented in 0.4.0 |
| Signing of definitions (Tier 1/2, §12, applied to definition digests) | design only — definitions are unsigned (Tier 0), provenance-labelled |
| Community/public registry, vendor-prefix claiming (§22) | design only — registry is local to the device |
| Promotion of a composite to core `rf:` (§23.10) | design only — governance process, no tooling |
| Nested composites (a composite node inside a template), conditional visibility beyond optional-slot presence | design only — primitive catalog is closed in 0.4.0 |
| Cross-device sync of approvals | design only — approval is per device |

## 24. Extension endpoint protocol — shared JSON-LD feed document

Static-profile client implemented in rustyfeed 0.5.0
(owner decision 2026-12-22; signing §24.6 and the action
companion endpoint §24.9 remain design-only). This section specifies the remote/shared
transport anticipated in §11: an **extension endpoint** — the
agent service, a home server, or any static host — prepares and
maintains one **JSON-LD feed document**; the client (rustyfeed
first, any conforming renderer) fetches it, runs every element
through the same publish gate as local IPC/bundle input (§9),
and renders from the ontology. The endpoint never sends HTML,
layout or pixels (§17); the document is the contract.

Three roles, deliberately decoupled:

- **Producer** (agent/endpoint): builds and maintains the
  document under a guideline (§8), pulling the most important
  information for its audience; updates, supersedes and retracts
  elements over time (§19).
- **Document**: a single self-contained JSON-LD resource —
  skeleton(s), items, assertions, component definitions,
  tombstones, guideline reference, capabilities. Shareable by
  URL; subscribing is adding a URL.
- **Client/renderer**: fetches, gate-validates, caches, renders;
  owns layout, labels display (§20) and user control. A stored
  document outlives any one renderer (§16).

Local IPC and `.rf.json` bundles (§10–§11) remain the on-device
paths. The endpoint is the remote/shared path into the *same*
gate and renderer — no second validation or rendering semantics.

### 24.1 Document shape

One JSON object, media type `application/ld+json`. Plain-JSON
consumers that ignore `@context` must still work; `@context` is
the fixed embedded context identifier from §13 and is **never
fetched** — a document naming a different/remote context is
rejected at the gate (context-substitution is an injection
vector).

```json
{
  "@context": "https://trueseat.github.io/rustyfeed/ns/v1/context.jsonld",
  "$type": "rf:FeedDocument",
  "id": "https://feed.example.com/adam/main.jsonld",
  "schemaVersion": 1,
  "catalogId": "rustyfeed:catalog/v1",
  "title": "Adam — technologia",
  "generatedAt": "2026-12-21T20:00:00+01:00",
  "expiresAt": "2026-12-22T08:00:00+01:00",
  "ttlSeconds": 1800,
  "publisher": { "$type": "rf:Actor", "id": "agent:home-1",
                 "label": "home agent" },
  "guideline": { "id": "guideline:adam-main", "version": 3,
                 "hash": "sha256:…",
                 "href": "https://feed.example.com/adam/guideline.json" },
  "capabilities": { "actionEndpoint": "https://feed.example.com/adam/actions",
                    "auth": ["bearer"], "signing": "dsse" },
  "windows": [ { "$type": "rf:FeedWindow", "id": "window:6h",
                 "entries": [ { "item": "urn:rf:item:…",
                                "score": 0.91,
                                "reasons": ["followed tag: technologia"] } ] } ],
  "@graph": [ "…items, assertions, component definitions, tombstones…" ],
  "signature": { "…optional DSSE envelope, §24.6…" }
}
```

Rules:

- `id` is the canonical document URL; if it differs from the
  fetched URL (redirect target excepted, §24.4) the client
  labels the document `origin-mismatch` and does not silently
  re-point the subscription.
- `windows` are skeletons (§19): ordered item references with
  score + why-shown reasons as data. Every referenced item must
  be present in `@graph` or already in the client's store;
  dangling references are dropped and counted, never fetched
  individually (no per-item request fan-out).
- `@graph` carries the elements themselves: `rf:Item` subtypes
  (§4.2), assertions, `rf:ComponentDefinition` (§23.3) and
  tombstones (§19). Each element keeps its own provenance,
  labels, expiry and guideline version — the envelope adds
  transport facts, it does not launder element trust.
- `guideline` is a **reference** (id + version + hash), not an
  instruction: the client's own guideline and policy govern
  (§24.7). `href` lets the user inspect the producer's
  guideline; fetching it is user-initiated only.
- `generatedAt`/`expiresAt`/`ttlSeconds` drive freshness
  (§24.4). `expiresAt` is mandatory for agent-produced
  documents, mirroring mandatory item expiry (§9).
- Unknown `_`-prefixed fields are preserved/ignored (§13);
  unknown core `$type` values in `@graph` are gate-rejected
  per element, not per document (§24.10).

### 24.2 Discovery and subscription

Subscribing is explicit user action; clients never auto-discover
or auto-subscribe endpoints.

- **Direct URL** (primary): user pastes/scans (QR) an HTTPS URL.
  A `rustyfeed://subscribe?url=<percent-encoded https URL>` deep
  link may carry it; the client shows host + privacy disclosure
  (§24.8) and requires confirmation before first fetch.
- **HTML link**: a page may advertise
  `<link rel="alternate" type="application/ld+json"
  href="…/feed.jsonld" title="…">`; browsers/extensions may
  offer it, the client still confirms with the user.
- **HTTP `Link` header** on any response:
  `Link: <…/feed.jsonld>; rel="https://trueseat.github.io/rustyfeed/ns/v1#feed"`.
- **Well-known**: `GET /.well-known/rustyfeed.json` on a host
  lists its public documents
  (`{ "documents": [ { "id", "title", "href", "auth" } ] }`),
  for "add example.com" flows. Listing is not endorsement;
  each document still needs user confirmation.
- No registry, no federation, no inbox (§11): discovery ends
  at a URL the user approved.

### 24.3 Content negotiation and capability advertisement

- Client sends `Accept: application/ld+json` (a
  `profile="https://trueseat.github.io/rustyfeed/ns/v1"` parameter
  may be added). Server responds `Content-Type:
  application/ld+json`; `application/json` with a valid
  `rf:FeedDocument` body is accepted for static hosts that
  cannot set types. Anything else is an error state (§24.10).
- The document advertises endpoint **capabilities** (§24.1):
  action endpoint (§24.9), supported auth schemes, signing,
  supported `schemaVersion` range. Absent capabilities =
  read-only static document.
- The renderer may advertise coarse capabilities (§16,
  §23.9) via an opt-in `Rf-Capabilities` header (catalog
  version, primitive set id, max document size) so a producer
  can tailor fallbacks. It is off by default, contains no
  device/user identifier, and a conforming producer must serve
  a valid document without it — capability tailoring is an
  optimisation, never a requirement, and the stored document
  stays renderer-independent.

### 24.4 Fetch semantics

- **HTTPS only.** Plain HTTP is refused, except loopback/LAN
  endpoints the user explicitly marks as local (home agent),
  labelled `insecure-local` in UI. Redirects: at most 5,
  HTTPS→HTTPS only (no downgrade); a permanent redirect to a
  new host is surfaced for user confirmation, not silently
  adopted as the subscription URL.
- **Conditional GET**: client stores `ETag`/`Last-Modified`
  and revalidates with `If-None-Match`/`If-Modified-Since`;
  `304` refreshes freshness without re-parsing. Producers
  should send a strong `ETag` (content hash) — static hosts
  usually do this for free.
- **Freshness**: effective TTL = min(`Cache-Control: max-age`,
  document `ttlSeconds`), default 30 min, floor 5 min (rate
  floor: a client never refetches one endpoint more often,
  however the document asks), ceiling 24 h. Fetch triggers:
  panel open, manual refresh, or a user-set schedule — no
  silent background polling by default; scheduled fetch is
  opt-in per endpoint with jitter.
- **Stale labelling**: past TTL but before `expiresAt`, the
  cached document renders with a visible `stale` label and age
  ("updated 3 h ago"); stale-while-revalidate is allowed.
  Past `expiresAt` the document's agent items expire per §19 —
  the feed visibly empties rather than pretending to be live.
  Source items with their own later expiry follow item rules.
- **Limits** (client-enforced, advertised in capabilities):
  document ≤ 2 MiB compressed / 8 MiB decoded, ≤ 500 graph
  elements, per-element limits as §13; gzip/br accepted.
  Oversize = error state, previous cache kept and labelled.
- **Timeouts/retries**: 10 s connect/read budget on metered
  links; exponential backoff with jitter on 5xx/network
  failure, honouring `Retry-After` on 429/503; failures never
  clear the cache or the user's read/saved state.

### 24.5 Authentication

Three profiles, advertised in capabilities; credentials are
per-endpoint, stored in the client's credential store, never
in the document or subscription export:

- **Public**: no auth. Anyone with the URL can read; suitable
  for shared/public feeds.
- **Bearer token**: `Authorization: Bearer <token>`, scoped to
  one document (read) or read+actions. Tokens in the URL query
  are discouraged (they leak into logs/history); if a user
  pastes such a URL the client redacts it in UI/logs and warns.
- **HTTP Basic**: for simple home-server setups, HTTPS only.

`401`/`403` is a distinct error state ("sign-in needed"),
never a silent empty feed; the client prompts for credentials
once and does not retry-loop. Mutual TLS and OAuth are out of
scope for v1; a producer needing them fronts the document
with a token-issuing gateway.

### 24.6 Signing and origin trust

Transport (HTTPS) proves which host served the bytes; signing
proves which agent produced them (Tier 1, §12) — needed when
the document is mirrored, statically hosted by a third party,
or shared beyond its origin.

- Optional embedded `signature`: DSSE-style envelope over the
  canonical digest of the document **excluding** the signature
  field: subject = document digest, predicate = {publisher,
  guideline id+version+hash, generatedAt}. A detached
  `<document-url>.sig` sibling is allowed for static hosts.
- Keys are discovered at `/.well-known/rustyfeed-keys.json`
  (key id, algorithm, public key, validity) and **pinned on
  first use** with user confirmation showing the fingerprint;
  rotation = new key signed by old, or re-confirmation;
  revocation via the well-known document plus local unpin.
- Verification outcomes are labels, not vibes: `verified`,
  `unsigned`, `signature-invalid` (document rejected),
  `key-changed` (quarantine whole document pending user
  decision). Unsigned public documents are allowed and
  labelled `unsigned` + `remote` (§20) — the gate (§24.7)
  still applies in full.

### 24.7 Trust, gate and quarantine

Endpoint content is **untrusted input**, identical in standing
to a bundle from a stranger:

- Every element passes the two-stage publish gate (§9):
  shape validation, then semantic policy (citations, dedupe,
  expiry, quotas, diversity, mutes). Quotas apply per endpoint
  as per agent; one endpoint cannot flood the feed.
- Approval default auto+quarantine applies unchanged:
  sensitive-topic, low-confidence claim/digest, conflicting
  evidence and future-dated items quarantine (§9), with the
  endpoint shown as the proposer in Review.
- **Component definitions are never auto-approved** from an
  endpoint (§23.8): they arrive as proposals; items using an
  unapproved definition render their mandatory fallback with
  the `component-fallback` label until the user approves.
- **Guideline mismatch**: if the document's guideline
  id/version/hash differs from the user's guideline, agent
  items are labelled `foreign-guideline` and, by user policy,
  quarantined or demoted. The endpoint cannot change the
  user's guideline, quotas, mutes or approval mode — a
  guideline object inside a document is data to inspect,
  never configuration to apply (same rule as bundles, §10).
- Labels from the producer (`ai-generated`, `single-source`,
  `sponsored`, … §20) are preserved; the client adds its own
  (`remote`, `unsigned`/`verified`, `stale`, endpoint host).
  A producer cannot remove client labels, and fetched content
  is data, never instructions (prompt-injection rule, §9) —
  including text inside the document addressed to the client
  or its agent.
- Pause/kill switch per endpoint, audit log of fetches and
  gate outcomes, one-tap unsubscribe deleting cache and
  credentials (read/saved state for items is the user's and
  survives unless they delete it).

### 24.8 Privacy disclosure

Fetching reveals to the endpoint: client IP, fetch timing,
and a minimal `User-Agent` (client name + spec version, no
device model, no user id). No cookies are sent or stored, no
`Referer`, no capability header unless opted in (§24.3).

On subscribe, before first fetch, the client shows: host,
auth profile, signing status if known, fetch schedule, and
exactly this disclosure in plain language. Third-party
endpoints are labelled as such; the user's own home endpoint
is still disclosed, just without the third-party warning.
Action POSTs (§24.9) disclose additionally what the action
sends, at confirmation time.

### 24.9 Action companion endpoint

Read-only documents cannot receive feedback; an endpoint may
advertise `capabilities.actionEndpoint` for typed actions
(§18). Static documents simply omit it and actions degrade to
local-only (save/dismiss/why-shown still work on-device).

- `POST <actionEndpoint>`, `Content-Type: application/ld+json`,
  same auth profile as the document (§24.5):

```json
{
  "@context": "https://trueseat.github.io/rustyfeed/ns/v1/context.jsonld",
  "$type": "rf:ActionRequest",
  "id": "urn:uuid:…",
  "action": "vote",
  "item": "urn:rf:item:…",
  "value": 1,
  "idempotencyKey": "…",
  "requestedAt": "2026-12-21T20:05:00+01:00"
}
```

- Only action offers declared on the item (§18) may be sent,
  with their effect class: `local-state`/`local-preference`
  actions need not leave the device at all; `source-write`
  (vote, rsvp, reply) and `agent-request` (ask-agent,
  refresh-topic) go to the endpoint **only after the
  confirmation level the offer declares** — the client shows
  what will be sent, to which host, before sending.
  Source-write is never agent- or endpoint-initiated (§18):
  a document cannot cause a POST by being fetched.
- Responses: `200`/`201` with an `rf:ActionResult`
  (`accepted`, optional updated item/assertion elements,
  which re-enter through the gate); `409` idempotency replay
  returns the original result; `401`/`403`/`422` structured
  errors (`{code, message, retryable}`, §9 error shape).
  Retries reuse the idempotency key; offline queueing is
  allowed for `agent-request` only, never silently for
  `source-write` — a queued vote the user forgot is a
  surprise, a queued question is not.
- Rate limits: client-side per endpoint, honour `429` +
  `Retry-After`; action history in the audit log.

### 24.10 Versioning and error states

- `schemaVersion` + `catalogId` in the document (§13 rules
  apply: additive within a version, breaking = new version).
  A client that cannot handle the document's version shows
  `unsupported-version` with both versions, keeps any previous
  cache labelled stale, and does not partially render.
  Producers may serve version variants via content negotiation
  on the `profile` parameter (§24.3).
- **Partial acceptance**: element-level gate failures
  quarantine/reject those elements; the rest of the document
  publishes. Document-level failures reject the whole fetch:
  invalid JSON/context, signature-invalid, oversize,
  unsupported version, origin-mismatch under strict policy.
- Error states are distinct, labelled UI states — never a
  silent empty feed: `unreachable`, `stale` (with age),
  `expired`, `auth-needed`, `invalid-document`,
  `too-large`, `signature-invalid`, `key-changed`,
  `unsupported-version`, `rate-limited` (with retry time).
  Each shows last-good time and offers retry / inspect /
  unsubscribe.

### 24.11 Static hosting profile

The minimum viable endpoint is one file on any HTTPS host,
regenerated by cron/CI/agent run:

1. Write `feed.jsonld` (document per §24.1, `expiresAt` set,
   items with provenance/labels/expiry, fallbacks on
   composite items).
2. Serve with `Content-Type: application/ld+json` if possible
   (`application/json` accepted, §24.3); strong `ETag` and
   `Cache-Control: max-age=<ttl>` if the host allows.
3. Optional: `feed.jsonld.sig` detached signature (§24.6),
   `/.well-known/rustyfeed.json` listing (§24.2), HTML
   `<link rel="alternate">` advertisement.
4. No action endpoint, no auth (or host-level Basic), no
   server code. Regeneration cadence ≥ TTL; if generation
   stops, `expiresAt` makes the feed age out honestly (§19).

This profile is the recommended first implementation target:
it proves document, gate and rendering with zero server
surface, and the same document later moves behind a dynamic
endpoint (auth, actions, per-user windows) unchanged.

### 24.12 Conformance additions

Extending §21/§23.13:

- **Endpoint E1** (static producer): valid document (§24.1),
  HTTPS, `expiresAt`/TTL honesty, ETag or Last-Modified,
  labels/provenance on agent items, fallbacks on composites.
- **Endpoint E2** (dynamic): E1 + auth profile, signing
  (§24.6), action endpoint (§24.9) with idempotency and
  structured errors, capability advertisement.
- **Client R2+** (endpoint consumer): conditional GET, TTL/
  stale/expired labelling, size/redirect limits, gate +
  quarantine for remote elements, no auto-approved component
  definitions, privacy disclosure before first fetch,
  per-endpoint pause/unsubscribe/audit.
- rustyfeed 0.5.0 implements the static-profile client
  (subscribe + privacy disclosure, conditional GET, TTL/
  stale/expired, bearer/Basic auth, gate + quarantine,
  component proposals, pause/unsubscribe/audit); signing and
  the action endpoint remain design-only.

### 24.13 Implemented vs design-only

| Piece | State |
| --- | --- |
| Document shape, direct-URL subscription, fetch/auth rules (§24.1–§24.5, §24.7–§24.8) | implemented in rustyfeed 0.5.0 (static profile) |
| Signing and origin trust (§24.6) | design only; documents labelled `unsigned` |
| Action companion endpoint (§24.9) | design only |
| Static hosting profile (§24.11) | client implemented in 0.5.0; producer is any static HTTPS host |
| Gate/quarantine/labels the endpoint feeds into (§9, §20, §23) | implemented; endpoint input joins IPC/bundle in 0.5.0 |
| Examples `endpoint-document.jsonld`, `well-known-rustyfeed.json`, `action-request.json` | endpoint example corrected 2026-12-22 to pass the item schema; envelope/tombstone schemas added and example validated against them |


## 25. Open decisions for Adam

1. **Name/namespace**: `rf:` + `trueseat.github.io/rustyfeed/ns/v1#`,
   or a standalone spec name/repo (e.g. “OpenFeed Ontology”) so other
   launchers/agents can adopt it?
2. **Agent location v1**: on-device agent via IPC, home/server agent
   via the §24 extension endpoint (static profile first?), or file
   bundles first?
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
