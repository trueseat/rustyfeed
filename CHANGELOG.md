# Changelog

Release history before 0.5.1 is documented per version in
[docs/FEED.md](docs/FEED.md).

## 0.5.1 — feed not accessible in rustyhome (candidate fix)

- **Package visibility:** the manifest `<queries>` only declared a
  browser VIEW intent, so under Android 11+ package visibility
  `dev.rustyhome` could be invisible to rustyfeed and
  `FeedOverlayService.onBind`'s PackageManager verification threw
  `NameNotFoundException`, returning a null binder — the launcher
  then had no feed panel, silently. `<queries>` now also declares
  `dev.rustyhome` by name and any MAIN/HOME launcher by intent
  (still no `QUERY_ALL_PACKAGES`).
- **Bind verification stays strict** (the named package must own
  the claimed uid), with a second strict fallback via the
  uid → packages mapping when `getApplicationInfo` cannot see the
  package; it fails closed otherwise. The last bind outcome is
  recorded on-device only (no logging) and shown in Settings as
  "Overlay bind status".
- **Panel open ordering:** `openOverlay` before `windowAttached`
  snapped progress with no view, and the subsequent attach reset
  progress to closed, stranding an invisible "open". An open
  requested before attach (or after a failed attach) is now owed
  and performed on the next successful attach; re-attach preserves
  progress; the panel view is VISIBLE whenever open/opening so
  the GPUI surface is created in panel mode.
- **Access instructions:** the standalone app and Settings now
  state how to reach the feed in rustyhome (swipe right on the
  first home screen; rustyhome Settings → Feed).
- Not device-verified yet: needs Adam's check that the panel
  opens from rustyhome (swipe right on the first screen).
