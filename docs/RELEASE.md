# Release procedure

Mirrors the rustyhome pattern, with this companion's own signing
key (never the launcher's key, never committed to the repo).

## Versioning

Literal `versionName`/`versionCode` in
`android/app/build.gradle.kts` (F-Droid checkupdates reads them
without running Gradle). Scheme: `versionCode = major*10000 +
minor*100 + patch` (0.1.0 → 100), monotonic. The release
workflow fails if the tag is not `v<versionName>`.

## Signing

Gradle reads the key from environment only:

- `FEED_KEYSTORE_PATH` — path to the keystore file
- `FEED_KEYSTORE_PASSWORD` — store password
- `FEED_KEY_ALIAS` — key alias (default `rustyfeed`)
- `FEED_KEY_PASSWORD` — key password (defaults to the store
  password)

Without `FEED_KEYSTORE_PATH` the release build is **unsigned**
(never debug-signed), so F-Droid-style reproducible builds can
sign afterwards.

CI secrets for `.github/workflows/release.yml`:
`FEED_KEYSTORE_BASE64` (base64 of the keystore),
`FEED_KEYSTORE_PASSWORD`, `FEED_KEY_ALIAS`.

Key custody: the keystore exists only where the owner keeps it
(password manager backup) and as the write-only CI secret.
Losing it ends in-place updates for `dev.rustyhome.feed`.

## 0.3.0 notes (Rust+GPUI)

Since 0.3.0 the APK contains the Rust/GPUI native library
(arm64-v8a only, ~14 MB like rustyhome; the Java builds were
~0.7 MB universal). Same package and same signing key, so it
updates in place over 0.2.x on arm64 devices; settings
(SharedPreferences files/keys) and the feed cache format are
unchanged. CI builds the cdylib with cargo-ndk (NDK r27)
before Gradle; host tests are `cargo test -p rustyfeed-core`.

## Cutting a release

1. Bump `versionName`/`versionCode`, commit, push.
2. Tag `v<versionName>` and push the tag (or dispatch the
   Release workflow with an existing tag).
3. The workflow re-runs the privacy gates and host tests, builds
   the signed arm64-v8a APK (Rust+GPUI cdylib via cargo-ndk), verifies
   it declares exactly `android.permission.INTERNET` and is
   signed, and publishes `rustyfeed-<version>.apk` +
   `SHA256SUMS.txt` to the GitHub release.

After the first signed release, pin the signer certificate
SHA-256 fingerprint here and in the workflow (as rustyhome does)
so a wrong-key build fails instead of publishing. No key exists
yet at 0.1.0 scaffolding time, so the workflow currently prints
the fingerprint without pinning it.
