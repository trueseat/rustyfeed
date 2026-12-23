#!/usr/bin/env bash
# Native-symbol gate for librustyfeed.so (0.5.2).
#
# Regression being gated: 0.3.0-0.5.1 shipped a cdylib with an
# UNDEFINED android_main. Vendored gpui-mobile links the
# android-activity native-activity glue (ANativeActivity_onCreate
# references android_main), but rustyfeed is host-driven
# (System.loadLibrary + JNI surface handoff) and defined no
# android_main. With BIND_NOW / FLAGS_1 NOW the dynamic linker
# resolves eagerly, so System.loadLibrary("rustyfeed") threw
# UnsatisfiedLinkError and the overlay service / activities
# crashed before onBind -- the feed could never appear, and no
# host test or Java-side check could see it.
#
# This gate fails if android_main is undefined in, or missing
# from, the built .so (or the .so inside a built APK). Undefined
# symbols that legitimately come from system libraries
# (libc/libm/libdl/liblog/libandroid/...) are not allow-listed
# here -- that list is large and NDK-version-dependent; the
# specific symbol that must be defined by this crate is checked
# exactly, which is the failure that shipped.
#
# Usage: scripts/check-native-symbols.sh <librustyfeed.so|app.apk>
# NM may be set to override the nm binary; otherwise the NDK's
# llvm-nm is preferred (GNU nm may not read aarch64 objects).
set -euo pipefail

if [ "$#" -ne 1 ]; then
  echo "usage: $0 <librustyfeed.so|app.apk>" >&2
  exit 2
fi
INPUT="$1"
if [ ! -f "$INPUT" ]; then
  echo "FAIL: $INPUT not found" >&2
  exit 1
fi

NM_BIN="${NM:-}"
if [ -z "$NM_BIN" ]; then
  for candidate in \
      "${ANDROID_NDK_HOME:-}/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-nm" \
      "${NDK_HOME:-}/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-nm" \
      "$(command -v llvm-nm || true)" \
      "$(command -v nm || true)"; do
    if [ -n "$candidate" ] && [ -x "$candidate" ]; then
      NM_BIN="$candidate"
      break
    fi
  done
fi
if [ -z "$NM_BIN" ]; then
  echo "FAIL: no nm/llvm-nm available for native-symbol gate" >&2
  exit 1
fi

SO="$INPUT"
TMPDIR_GATE=""
cleanup() { if [ -n "$TMPDIR_GATE" ]; then rm -rf "$TMPDIR_GATE"; fi; }
trap cleanup EXIT
case "$INPUT" in
  *.apk)
    TMPDIR_GATE="$(mktemp -d)"
    SO="$TMPDIR_GATE/librustyfeed.so"
    if ! unzip -p "$INPUT" "lib/arm64-v8a/librustyfeed.so" > "$SO" \
        || [ ! -s "$SO" ]; then
      echo "FAIL: lib/arm64-v8a/librustyfeed.so missing in $INPUT" >&2
      exit 1
    fi
    ;;
esac

echo "native-symbol gate: $INPUT (nm: $NM_BIN)"
DYNAMIC_SYMBOLS="$("$NM_BIN" -D "$SO")"
echo "$DYNAMIC_SYMBOLS" | grep -E ' (android_main|ANativeActivity_onCreate)$' || true

if echo "$DYNAMIC_SYMBOLS" | grep -qE '^[[:space:]]*U[[:space:]]+android_main$'; then
  echo "FAIL: android_main is UNDEFINED in $INPUT" >&2
  echo "System.loadLibrary would fail under BIND_NOW before onBind." >&2
  echo "Define android_main (see crates/rustyfeed/src/lib.rs)." >&2
  exit 1
fi
if ! echo "$DYNAMIC_SYMBOLS" | grep -qE '^[0-9a-fA-F]+[[:space:]]+T[[:space:]]+android_main$'; then
  echo "FAIL: android_main is not a defined text symbol in $INPUT" >&2
  exit 1
fi
echo "native-symbol gate ok: android_main defined, not undefined"
