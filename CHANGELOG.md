# Changelog

Release history before 0.5.1 is documented per version in
[docs/FEED.md](docs/FEED.md).

## 0.5.3 — JNI entry points crashed the process (emulator-reproduced)

- **Root cause (reproduced on emulator, logcat):** every
  `FeedBridge` JNI entry point declared its first argument as
  `env: jni::Env`. `Env` is a multi-field struct, not FFI-safe;
  the JVM passes a raw `JNIEnv*`, so every argument shifted and
  the process SIGSEGV'd in `nativeInit` (fault addr 0x724) —
  standalone crashed on launch and the overlay service died in
  `onCreate` before `onBind` could return its binder, which
  rustyhome reported as `connect_timeout`. This was present
  since the 0.3.0 Rust+GPUI port; the 0.5.2 `android_main` fix
  was real but this crash sat behind it.
- **Fix:** all nine entry points take `EnvUnowned` (the
  repr(transparent) FFI wrapper) and upgrade via `with_env`
  (also catch_unwind, so panics cannot cross FFI).
- **Bind hardening:** the overlay service no longer inits
  native/GPUI in `onCreate`; bind connects first, native init
  is lazy on attach and failures become a recorded diagnostic
  instead of a dead bind.
- **Emulator CI:** new workflow builds x86_64, launches the
  standalone app and a debug bind harness that binds/attaches/
  opens the panel exactly like rustyhome, asserting
  CONNECTED + PANEL_OPEN with logcat/screenshot evidence.
  Verified green before this release; not yet verified on
  Adam's tablet.

## 0.5.2 — native library failed to load (root-cause fix)

- **Root cause (verified in the shipped `.so`):** since the
  0.3.0 Rust+GPUI port, `librustyfeed.so` contained an
  *undefined* `android_main` (`U android_main` in `nm -D`).
  Vendored gpui-mobile links the `android-activity`
  native-activity glue, whose `ANativeActivity_onCreate`
  references `android_main`, but rustyfeed is host-driven
  (`System.loadLibrary` + JNI surface handoff, no
  `NativeActivity` in the manifest) and defined none. With
  `BIND_NOW`/`FLAGS_1 NOW` the linker resolves eagerly, so
  `System.loadLibrary("rustyfeed")` threw
  `UnsatisfiedLinkError` and the overlay service/activities
  crashed before `onBind` — the feed could never appear. This,
  not (only) the 0.5.1 package-visibility issue, is why the
  panel was inaccessible.
- **Fix:** define an `android_main` stub with the same
  signature rustyhome uses
  (`fn android_main(app: android_activity::AndroidApp)`); the
  host-driven path never calls it, and the stub is a no-op if
  it ever were routed to. Removing the native-activity glue
  instead would mean surgery across vendored gpui-mobile's
  `jni.rs`; the stub is the minimal, safe change.
- **CI gate:** `scripts/check-native-symbols.sh` runs in both
  the Android and Release workflows on the built `.so` and on
  the packaged APK, failing if `android_main` is undefined or
  not a defined text symbol. It fails on the 0.5.1 `.so` and
  passes on 0.5.2.
- **Attach diagnostics:** `attachPanel` no longer fails
  silently — a null window token and `BadTokenException` now
  record the bind/attach diagnostic shown in Settings
  ("Overlay bind status"), as does a successful attach
  ("ok: bound, panel attached").
- **Stale unbind:** `onUnbind` captures a bind generation
  counter (incremented on every successful bind); its posted
  teardown is skipped if a fresher bind superseded it, so a
  stale unbind cannot detach/mute a new binding.
- **Surface mode:** `nativeSurfaceDestroyed(mode)` now only
  destroys the GPUI host surface when the mode matches the
  current surface mode; stale destroys from panel/main/settings
  no longer tear down the live surface.
- Not device-verified yet: needs Adam's check that the panel
  opens from rustyhome (swipe right on the first screen) and
  Settings shows "Overlay bind status: ok: bound, panel
  attached".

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
