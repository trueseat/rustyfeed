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
no ads, and no third-party
code (plain Java, framework APIs only, no AndroidX).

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
  readable theme, text-only rows (no images fetched at all, so
  old devices stay fast).

Refresh happens only when the panel opens, the app resumes, or
the user taps Refresh. Nothing polls in the background.

## Build

```
cd android
./gradlew assembleDebug
```

Requires JDK 21 and Android SDK platform 35 / build-tools 35.
minSdk 26 (matches rustyhome), targetSdk 35.

Host tests for the pure-Java feed core (parser, sources, merge):

```
javac -d /tmp/rh-feed-test \
  android/app/src/main/java/dev/rustyhome/feed/FeedItem.java \
  android/app/src/main/java/dev/rustyhome/feed/FeedSource.java \
  android/app/src/main/java/dev/rustyhome/feed/FeedParser.java \
  android/app/src/main/java/dev/rustyhome/feed/JsonMini.java \
  android/app/src/main/java/dev/rustyhome/feed/FeedRanker.java \
  android/app/src/main/java/dev/rustyhome/feed/Opml.java \
  android/app/src/main/java/dev/rustyhome/feed/WykopApi.java \
  android/tools/FeedParserTest.java
java -cp /tmp/rh-feed-test dev.rustyhome.feed.FeedParserTest
```

Release signing uses its own key via `FEED_*` environment
variables; see [docs/RELEASE.md](docs/RELEASE.md).

## Status

0.2.0: generalized ready product (see above), host-tested.
Mikroblog needs the user's own Wykop API credentials in
Settings; news/Reddit/custom feeds work keyless. Device
verification of panel + API on real hardware is the remaining
gate. Known limits: [docs/FEED.md](docs/FEED.md).
## Feed specification (draft)

Ontology-based specification for an agent-built feed under a guideline: [docs/FEED-SPEC.md](docs/FEED-SPEC.md), with JSON Schema, JSON-LD context and examples in [docs/spec/](docs/spec/).
