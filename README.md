# rustyfeed — rustyhome Feed companion

The -1 panel (the screen left of the first home page) for the
[rustyhome](https://github.com/trueseat/rustyhome) launcher, as a
separate companion app: `dev.rustyhome.feed`, label
**rustyhome Feed**.

Why separate: rustyhome itself never gets the `INTERNET`
permission. This companion is the only rustyhome app that has it,
and it uses the network solely to fetch the public RSS feeds the
user configured — Reddit subreddits and Wykop — with no login, no
API keys, no accounts, no tracking, no ads, and no third-party
code (plain Java, framework APIs only, no AndroidX).

## What it does

- Implements the `ILauncherOverlay` provider protocol
  (`com.android.launcher3.WINDOW_OVERLAY` bind, caller
  package/uid verification, panel as its own window on the
  launcher's token, scroll progress in/out). See
  [docs/FEED.md](docs/FEED.md) for the protocol notes, endpoints
  and known limits.
- Feed engine: public Reddit RSS (Atom) and Wykop RSS over
  `HttpURLConnection`, conditional GET, on-disk offline cache,
  TTL + local rate floor, dedupe/sort, per-source error states.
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
  android/tools/FeedParserTest.java
java -cp /tmp/rh-feed-test dev.rustyhome.feed.FeedParserTest
```

Release signing uses its own key via `FEED_*` environment
variables; see [docs/RELEASE.md](docs/RELEASE.md).

## Status

0.1.0 scaffolding: provider, engine, settings and panel are
implemented and host-tested; the overlay behaviour still needs
device verification against a launcher that binds it (rustyhome's
client side is a separate track). Known limits are listed in
[docs/FEED.md](docs/FEED.md).
