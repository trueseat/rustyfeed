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

## Cutting a release

1. Bump `versionName`/`versionCode`, commit, push.
2. Tag `v<versionName>` and push the tag (or dispatch the
   Release workflow with an existing tag).
3. The workflow re-runs the privacy gates and host tests, builds
   the signed universal APK (pure Java, no native code), verifies
   it declares exactly `android.permission.INTERNET` and is
   signed, and publishes `rustyfeed-<version>.apk` +
   `SHA256SUMS.txt` to the GitHub release.

After the first signed release, pin the signer certificate
SHA-256 fingerprint here and in the workflow (as rustyhome does)
so a wrong-key build fails instead of publishing. No key exists
yet at 0.1.0 scaffolding time, so the workflow currently prints
the fingerprint without pinning it.
