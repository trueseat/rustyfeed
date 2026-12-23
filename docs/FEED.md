# Feed companion: protocol, endpoints, limits

## Overlay protocol (provider side)

The -1 panel is a bound service, not a launcher view. The
launcher binds an intent with action
`com.android.launcher3.WINDOW_OVERLAY` and data
`app://<launcher-package>:<launcher-uid>` (clients may append
`?v=<client-version>&cv=<...>`), after reading the
`service.api.version` meta-data on the service. This companion
declares version **4** and implements every method, so clients
gating on 3 (`windowAttached2`), 4 (`setActivityState`) or 7
(`redraw`) all work.

Verification: `onBind` requires the `app://` scheme, a package
that exists, and a uid that package actually owns; every binder
call afterwards must come from that uid (or our own process).
Anything else gets no binder / ignored calls. The PackageManager
check needs the launcher visible under Android 11+ package
visibility: the manifest declares `<queries>` for `dev.rustyhome`
and for MAIN/HOME launchers (0.5.1 — before that only a browser
query was declared, so the check could throw
`NameNotFoundException` for an installed launcher and `onBind`
returned null, leaving rustyhome with no feed). A strict fallback
via `getPackagesForUid` covers builds where `getApplicationInfo`
still cannot see the package; ownership must be confirmed either
way, and the last bind outcome is kept on-device (no logging) and
shown in Settings as "Overlay bind status".
`Binder.getCallingUid()` is not usable in `onBind` (dispatched by
the system, so it reports the system uid, not the launcher's).

Window: `windowAttached(LayoutParams, callback, flags)` or
`windowAttached2(Bundle, callback)` (params under the
`"layout_params"` bundle key) hands over the launcher window's
`LayoutParams`. The panel is added as our own
`TYPE_APPLICATION` window with that token (the token is the
launcher activity's app token; a sub-window type such as
`TYPE_APPLICATION_PANEL` sits behind the launcher window for
input — visible through the transparent home screen but never
receiving touches, which was the 0.2.0 "feed does not scroll"
bug), full display
width, translated from `x = -width` (progress 0) to `x = 0`
(progress 1) as `onScroll` reports. `endScroll` snaps to the
nearest end; `openOverlay`/`closeOverlay` animate; progress is
reported back via `overlayScrollChanged` on every change, plus
`overlayStatusChanged(1)` at fully open and `(0)` at fully
closed. At rest (progress 0) the panel window carries
`FLAG_NOT_TOUCHABLE` so it can never swallow home touches; it
becomes touchable as soon as it starts opening, so the list,
chips and buttons receive touches (vertical list scroll, chip
rows, swipe-left on the panel closes it). `onPause`/`setActivityState(0)` settles a half-open
panel closed; a fully open panel stays open (the system hides
the sub-window with its parent). `windowDetached` removes the
panel window. Voice detection and search are declined
(`false`/`null`).

**AIDL method order is the wire protocol.** Transaction codes
are assigned by position in
`ILauncherOverlay.aidl`/`ILauncherOverlayCallback.aidl`; the
order matches the established interface (1 `startScroll` …
17 `startSearch`, 18 `redraw` appended). Never reorder or insert
in the middle.

## Feed endpoints

Public, no login, no API keys:

| Source | URL | Format |
| --- | --- | --- |
| Reddit | `https://www.reddit.com/r/<sub>/.rss` | Atom (despite the suffix) |
| Wykop main | `https://wykop.pl/rss/` | RSS 2.0 |
| Wykop tag | `https://wykop.pl/tag/<tag>/rss/` | RSS 2.0 (historical) |

Notes from verification on 2026-12-20:

- Wykop main RSS is live and current.
- The Wykop per-tag form returned **HTTP 404**. Tag sources are
  still attempted (the URL is the documented historical shape and
  may return); a failing tag shows as a per-source error while
  the main feed keeps working.
- Reddit unauthenticated RSS is aggressively rate limited
  (2026 reports: roughly one request per minute per address,
  then HTTP 429; some reports claim the feeds were wound down in
  late 2026). Mitigations here: all configured subreddits are
  combined into **one** multireddit request
  (`/r/a+b+c/.rss`, per-item source from the Atom category term),
  a 60 s local rate floor per source even on manual refresh,
  conditional GET, and offline cache fallback. If Reddit returns
  429/404, that surfaces as a per-source error, not a crash or an
  empty panel when a cache exists.

## Fetch, cache, refresh

- `HttpURLConnection`, HTTPS only, descriptive User-Agent with no
  device/user identifiers, 10 s connect / 15 s read timeouts,
  2 MB body cap.
- On-disk cache per source URL (`filesDir/feed-cache/`, body +
  meta with ETag/Last-Modified/fetched-at/last-attempt). Within
  the TTL (default 30 min; selectable 15 min–6 h or manual-only)
  the cache is served with no network. After the TTL a
  conditional GET revalidates; 304 refreshes the timestamp.
- Offline/error: any cached copy, however old, is served marked
  stale with the error shown in the panel status line.
- Sources fetch sequentially with a pause between network
  requests. Refresh triggers: panel reaches fully open, app
  resume, Settings save, Refresh button (bypasses TTL, not the
  rate floor). No background polling, alarms or workers.
- Parser: purpose-written XML pull tokenizer (Rust since 0.3.0,
  host-tested in rustyfeed-core; XXE-safe by construction — DTDs skipped,
  only predefined + numeric entities expanded). Handles RSS 2.0
  and Atom, CDATA, RFC 822 and ISO 8601 dates. A document with
  no feed/channel element (e.g. an HTML error page) is an error,
  not an empty feed.
- Merge: dedupe by normalized link (tracking params stripped),
  newest first, undated last, max 100 items. Caps: 10
  subreddits, 5 Wykop tags, 200 items per feed.

## Privacy

Exactly one permission: `INTERNET`, in this companion only. The
launcher app declares no `INTERNET` and this repo must never be
merged into it. No accounts, no tracking, no ads, Rust dependencies pinned in Cargo.lock,
no Java dependencies. Feed XML and settings stay on-device
(`allowBackup=false`). Tapping an item opens the link in the
user's browser. CI enforces the permission allow-list and greps
for tracking/ads markers.

## Known limits (0.1.0)

- Not yet device-verified against a real launcher binding; the
  rustyhome client side is a separate track. Panel geometry
  assumes a left-edge (LTR) panel; RTL mirroring is not done.
- No images/thumbnails at all (deliberate: old-device light).
- Wykop tag feeds currently 404 upstream (see above).
- Reddit may 429 or refuse unauthenticated RSS depending on
  network; cache + error states cover it, there is no login
  fallback by design.
- `setActivityState` flag bits vary by client revision; only
  zero (stopped) vs non-zero (coming forward) is interpreted.
- Feed XML is decoded as UTF-8 regardless of the declared
  encoding (both sources serve UTF-8).

## 0.2.0: generalized feed

- Timeline chips 1/2/6/12/24 h and source chips All / Mikroblog /
  News / Reddit / Custom / Saved in the panel, persisted, instant
  re-rank from cache (no refetch on switch).
- Ranking: recency decay in window, mikroblog preferred over
  news, followed Wykop tags boosted above popular topics, vote
  score, saved boost, read penalty, mute words, per-category
  weights (Low/Normal/High) in Settings.
- Wykop mikroblog + tag streams via official API v3
  (`GET /entries?sort=hot`, `GET /tags/{tag}/stream?type=entry`)
  with the user's own developer-panel app key/secret entered in
  Settings (no bundled secret; no mikroblog/tag RSS exists —
  verified 404 2026-12-21). News stays keyless RSS.
- Generic RSS/Atom/JSON Feed URLs, OPML import/export (SAF).
- Local read/saved state (long-press saves), pull-to-refresh,
  optional images (off by default, small memory cache).


## 0.2.1: panel touch/scroll fix

The -1 panel could not be scrolled on device: it was added as a
`TYPE_APPLICATION_PANEL` sub-window on the launcher's app token,
so it rendered (through the transparent home screen) but input
went to the launcher window on top of it. The panel is now a
`TYPE_APPLICATION` window, untouchable only while fully closed,
with swipe-left-to-close on the panel (chip rows excluded).

## 0.3.0: Rust+GPUI port + ontology feed spec v1

- UI/engine rewritten in Rust+GPUI reusing rustyhome's vendored
  gpui-mobile stack. The panel is a SurfaceView inside the same
  `TYPE_APPLICATION` overlay window (scroll fix preserved);
  gpui-mobile's host-driven render thread takes the surface
  from the overlay window or the companion activities
  interchangeably. Java is a thin bridge: overlay protocol,
  HttpURLConnection (system TLS), SharedPreferences dump/apply
  (same files/keys as 0.2.x — settings, Wykop credentials,
  read/saved survive the update), intents, SAF, image decode.
- Cache files/meta format unchanged; feed behaviour (sources,
  ranking, chips, quotas, errors) ported faithfully and
  host-tested. arm64-v8a only; APK ~14 MB.
- Ontology spec v1 implemented (docs/FEED-SPEC.md): typed
  items, guideline object, publish gate (schema + semantic:
  evidence, dedupe, expiry, quotas, provenance), approval
  auto+quarantine by default, quarantine Review UI, why-shown,
  MCP-shaped agent IPC (`AgentService`) + `.rf.json` bundles,
  audit log, pause kill switch. Agent store persists in
  `filesDir/agent-feed.json`. Tier 0 local unsigned only
  (labelled); no HTTP transport, no Bluesky/Mastodon/Nostr yet.
- Not device-verified yet: GPUI surface in the overlay window
  (scroll/chips/swipe-close), settings IME, surface swap
  panel<->settings, agent IPC from another app.

## 0.4.0: declarative composite components

New UI components no longer need an app update: a component
is ontology data (docs/FEED-SPEC.md §23). A definition
(`rf:ComponentDefinition`, e.g. `x-acme:PriceCard` v1)
declares typed slots and a template tree over closed,
renderer-implemented primitives (text, heading, badge,
divider, keyValue, progress, checklist, image, action,
chartLite, row, column, stack), plus a mandatory fallback
tree and sample data for the Review preview. No scripts, code or expressions; depth/
node/children/slot/string/series/checklist bounds are
enforced, unknown fields are rejected, images are https
only, actions come from the closed action catalog.

- An agent proposes a definition via `feed.propose_component`
  or an `.rf.json` bundle entry; it lands in Review as
  proposed/quarantine and is **never auto-approved** — the
  user approves the exact name+version (definitions are
  immutable per name+version; a change is a new version).
  The user can also reject a proposal or disable an
  approved definition. Importing a shared definition is
  proposing it on this device, not approving it.
- Built in and seeded approved: `x-rustyfeed:PriceCard` and
  `x-rustyfeed:MatchResult` (both v1).
- An item uses a component via a top-level `component`
  object (`definition`, `version`, `data`, `fallback`
  headline/text) on an otherwise ordinary core item.
  Approved definition: the gate validates `data` against
  the slots and the template renders (definition fallback
  tree if the template cannot resolve). Unknown or
  unapproved definition: the item renders its fallback
  text, labelled `component-fallback`, and is rejected if
  it carries no fallback text. Labels, provenance and
  why-shown are preserved on every rendering path.
- Agents discover state via `feed.list_components`,
  `components://registry` and `capabilities://renderer`
  (primitives, limits, approved components).
- Design-only for now: signing of definitions, a community
  registry, promotion to core (FEED-SPEC §23.14).

## 0.5.0: extension endpoint client (static profile)

Subscribe in Settings to a shared JSON-LD `rf:FeedDocument`
(FEED-SPEC §24): review shows the privacy disclosure (host,
auth, what fetching reveals) and requires explicit confirmation
before first fetch. HTTPS only, except a loopback/LAN HTTP
endpoint the user explicitly marks insecure-local. Bearer/Basic
credentials are stored on-device in `filesDir/endpoints.json`
(never in audit/UI; token-like URL query values are redacted
and warned about). Fetch on panel open / manual refresh only,
conditional GET with ETag/Last-Modified, TTL = min(Cache-Control,
document ttl) with 5-minute rate floor and 24-hour ceiling,
exponential backoff honouring Retry-After, manual redirect
handling (max 5, no HTTPS downgrade, Authorization stripped on
host change, host-change redirects surfaced not adopted),
8 MiB decoded / 500-element limits, distinct labelled error
states (unreachable, stale, expired, auth-needed,
invalid-document, too-large, unsupported-version, rate-limited,
origin-mismatch, redirect-host-change).

Every element passes the same publish gate as IPC/bundle input
(auto+quarantine) with client labels `remote`, `unsigned` and
the endpoint host; a foreign guideline reference quarantines
agent items; component definitions arrive as Review proposals,
never auto-approved; tombstones only retract items the same
endpoint published; items absent from a new document snapshot
are retracted; expired documents withdraw their items. The
skeleton for the selected timeline window renders first, in
order, with why-shown reasons. Per-endpoint pause, refresh,
unsubscribe (deletes cache + credentials, retracts its items)
and audit log live in Settings. Document cache:
`filesDir/endpoint-cache/`.

Design-only still: DSSE signing/key pinning (§24.6, documents
are labelled `unsigned`), the action companion endpoint
(§24.9), well-known/deep-link discovery (direct URL only),
scheduled fetch. The corrected `endpoint-document.jsonld`
example passes `feed-item.schema.json`, and the new
`feed-document.schema.json` / `tombstone.schema.json` validate
the envelope and tombstones. Not device-verified yet.

## 0.5.1: feed not accessible in rustyhome (candidate fix)

Adam reported the feed not accessible in rustyhome. Candidate
root cause: package visibility. The manifest `<queries>` declared
only a browser VIEW intent, so `dev.rustyhome` could be invisible
to rustyfeed under Android 11+ rules and `onBind`'s
`getApplicationInfo(callerPackage)` verification threw
`NameNotFoundException`, returning a null binder — no panel,
silently. Fixes: `<queries>` now declares `dev.rustyhome` and
MAIN/HOME launchers; verification stays strict with a
`getPackagesForUid` fallback and fails closed; the last bind
outcome is recorded on-device (no logging) and shown in Settings
("Overlay bind status"). Also fixed panel open ordering:
`openOverlay` before `windowAttached` snapped progress with no
view and the later attach reset it closed — an owed open is now
performed on the next successful attach, re-attach preserves
progress, and the panel is VISIBLE whenever open/opening so the
GPUI surface is created in panel mode. The standalone app and
Settings now state the access path (swipe right on the first
rustyhome home screen; rustyhome Settings → Feed). Candidate
only until device-verified: swipe right on the first screen
should open the panel, and Settings should show
"Overlay bind status: ok: bound by dev.rustyhome".

## 0.5.2: native library failed to load (root cause)

Verified root cause of "feed not accessible in rustyhome",
present since the 0.3.0 Rust+GPUI port: the shipped
`librustyfeed.so` had `U android_main` (undefined) in its
dynamic symbols. Vendored gpui-mobile depends on
`android-activity` with the `native-activity` feature, so the
glue's `ANativeActivity_onCreate` (defined, `T`) references
`android_main`; rustyfeed is host-driven — Java loads the
library, calls `nativeInit`, hands in SurfaceViews — declares
no `NativeActivity`, and defined no `android_main`. The `.so`
is linked `BIND_NOW` (`FLAGS BIND_NOW`, `FLAGS_1 NOW`), so the
dynamic linker resolves `android_main` eagerly at load:
`System.loadLibrary("rustyfeed")` in `FeedBridge`'s static
initializer threw `UnsatisfiedLinkError`, crashing
`FeedOverlayService`/`MainActivity` before `onBind` could run.
No bind, no panel, and (until 0.5.1) no diagnostic; the 0.5.1
package-visibility fix was real but could not help while the
library itself would not load.

Fix: define `android_main` in `crates/rustyfeed/src/lib.rs`
with rustyhome's signature
(`#[no_mangle] fn android_main(app: android_activity::AndroidApp)`)
as a no-op stub — the host-driven path never calls it, and it
must not break if a future manifest change ever routes a
NativeActivity at it. The alternative, stripping the
native-activity glue from vendored gpui-mobile, touches its
whole `jni.rs` event loop for no runtime benefit. CI now gates
both workflows (`scripts/check-native-symbols.sh`, run on the
built `.so` and the packaged APK): `android_main` undefined or
missing fails the build. The gate fails on the 0.5.1 `.so` and
passes on 0.5.2 (`T android_main`).

Secondary audit fixes in the same release: `attachPanel`
records the Settings bind/attach diagnostic on a null window
token and on `BadTokenException` (previously silent), and on
successful attach ("ok: bound, panel attached"); `onUnbind`
captures a bind generation counter incremented per successful
bind, so a stale unbind teardown cannot detach or de-verify a
fresher binding; `nativeSurfaceDestroyed(mode)` only destroys
the shared GPUI host surface when `mode` matches the current
surface mode, so a stale panel/main/settings destroy cannot
tear down the live surface. Candidate until device-verified:
swipe right on the first rustyhome screen should open the
panel, and Settings should show "Overlay bind status: ok:
bound, panel attached".
