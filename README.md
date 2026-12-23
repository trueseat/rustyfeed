# rustyfeed — rustyhome Feed companion

The -1 panel (the screen left of the first home page) for the
[rustyhome](https://github.com/trueseat/rustyhome) launcher, as a
separate companion app: `dev.rustyhome.feed`, label
**rustyhome Feed**.

Why separate: rustyhome itself never gets the `INTERNET`
permission. This companion is the only rustyhome app that has it,
and it uses the network solely to fetch the public RSS feeds the
user configured — Wykop mikroblog/news/tags, Reddit subreddits,
any RSS/Atom/JSON Feed — with no login, no accounts, no tracking,
no ads. Since 0.3.0 it is built with **Rust + GPUI, like
rustyhome** (vendored gpui-mobile stack, arm64-v8a only); Java
remains only as a thin bridge (overlay window, HTTP, prefs,
intents, agent IPC). Settings, cache and signing key carry over
from the Java 0.2.x builds, so it updates in place.

## What it does

- Implements the `ILauncherOverlay` provider protocol
  (`com.android.launcher3.WINDOW_OVERLAY` bind, caller
  package/uid verification, panel as its own window on the
  launcher's token, scroll progress in/out). See
  [docs/FEED.md](docs/FEED.md) for the protocol notes, endpoints
  and known limits.
- Generalized feed engine: Wykop mikroblog/tags (official API
  v3 with the user's own app key/secret; no mikroblog RSS
  exists), Wykop news RSS, Reddit RSS, generic RSS/Atom/JSON
  Feed URLs + OPML import/export. Conditional GET, offline
  cache, TTL + rate floor, dedupe, per-source errors.
- Timeline 1/2/6/12/24 h + source chips (All/Mikroblog/News/
  Reddit/Custom/Saved), ranking that prefers mikroblog over
  news and followed tags over popular topics, mute words,
  source weights, local read/saved state, pull-to-refresh,
  optional images (off by default for old devices).
- Settings activity (also the app's launcher entry shows the same
  panel full-screen): subreddit list, Wykop on/off + tags,
  refresh interval/manual, per-source toggles.
- Panel list: title / source / time / summary, tap opens the
  browser, refresh button, empty/error/offline states, dark
  readable theme, virtualized rows so old devices stay fast.
- **Agent-built feed (ontology spec v1, [docs/FEED-SPEC.md](docs/FEED-SPEC.md))**:
  an agent publishes typed items (`rf:Post`, `rf:Digest`,
  `rf:Claim`, …) under a versioned guideline object, via the
  MCP-shaped local agent service
  (`dev.rustyhome.feed.action.AGENT_SERVICE`, JSON-RPC:
  `feed.validate_item/publish_item/update_item/retract_item/
  search_existing/publish_skeleton`, `resources/read`,
  `prompts/get`) or an `.rf.json` file bundle (Settings import
  or share-as-text). Every item passes the deterministic
  publish gate — schema validation, evidence/citation rules,
  dedupe, expiry, quotas, provenance — with approval default
  **auto+quarantine**: clean items publish labelled
  (single-source, stale, AI-generated/unsigned…), sensitive or
  low-evidence items wait in the panel's Review queue for
  approve/reject. Every row has a **Why shown** record. Kill
  switch, approval mode and audit log live in Settings.
- **Composite components (0.4.0, [FEED-SPEC §23](docs/FEED-SPEC.md))**:
  new UI components are ontology data, not app code — an
  agent proposes a definition (typed slots + a bounded
  template of closed primitives like text/badge/chartLite/
  row/column, plus a mandatory fallback tree) via
  `feed.propose_component` or a bundle, and it renders
  richly only after **you approve it in Review** (never
  auto-approved; immutable per name+version). Built in and
  seeded approved: `x-rustyfeed:PriceCard` and
  `x-rustyfeed:MatchResult`. Items using an unknown or
  unapproved component still show their declared fallback,
  labelled `component-fallback`, with provenance, labels
  and why-shown intact.

- **Extension endpoint client (0.5.0, [FEED-SPEC §24](docs/FEED-SPEC.md))**:
  subscribe by URL (with privacy disclosure + confirmation) to a
  shared JSON-LD `rf:FeedDocument` maintained by an agent service
  or static HTTPS host. Conditional GET (ETag/Last-Modified),
  TTL/stale/expired labelling, bearer/Basic auth stored on-device,
  size/redirect limits, every element through the publish gate
  (auto+quarantine, `remote`/`unsigned`/host labels, foreign
  guideline quarantines agent items), component definitions
  proposed never auto-approved, skeleton rendered in order with
  why-shown reasons, per-endpoint pause/unsubscribe/audit.
  Signing and the action companion endpoint are design-only.

Refresh happens only when the panel opens, the app resumes, or
the user taps Refresh. Nothing polls in the background.

## Build

```
cargo test -p rustyfeed-core          # host tests: parser, ranking, ontology gate
cargo ndk -t arm64-v8a --platform 26 -o android/app/src/main/jniLibs \
  build --release --locked -p rustyfeed
cd android && ./gradlew assembleDebug
```

Requires JDK 21, Android SDK platform 35 / build-tools 35, NDK
r27, Rust stable with the `aarch64-linux-android` target and
cargo-ndk. minSdk 26 (matches rustyhome), targetSdk 35,
arm64-v8a only (GPUI native library, same as rustyhome).

Release signing uses its own key via `FEED_*` environment
variables; see [docs/RELEASE.md](docs/RELEASE.md).

## Status

0.5.2: root-cause fix for the feed not being accessible in
rustyhome — the shipped native library had an undefined
`android_main` (android-activity glue linked by vendored
gpui-mobile, never defined by this host-driven app), so with
`BIND_NOW` `System.loadLibrary` crashed the service before
`onBind` since 0.3.0. Now defined as a no-op stub (same
signature as rustyhome) and gated in CI on the built `.so`/APK
(`scripts/check-native-symbols.sh`); plus attach-failure
diagnostics in Settings, a bind-generation guard against stale
`onUnbind`, and mode-checked `nativeSurfaceDestroyed`. On top
of 0.5.1 (package-visibility `<queries>`, strict bind
verification, panel open-before-attach ordering), 0.5.0
extension endpoint client (static
profile), 0.4.0 composite components and the 0.3.0 Rust+GPUI port +
ontology feed spec v1. Mikroblog needs the user's own
Wykop API credentials in Settings; news/Reddit/custom feeds
work keyless. Host-tested; GPUI surface in the overlay window,
settings IME and agent IPC still need a real-device check.
Known limits: [docs/FEED.md](docs/FEED.md).

## Feed specification

Ontology-based specification for an agent-built feed under a
guideline: [docs/FEED-SPEC.md](docs/FEED-SPEC.md) (including
§23 composite components and §24 extension endpoints), with JSON Schema,
JSON-LD context and examples in [docs/spec/](docs/spec/).
