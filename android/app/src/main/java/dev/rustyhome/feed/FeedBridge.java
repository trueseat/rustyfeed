package dev.rustyhome.feed;

import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.util.Base64;
import android.view.MotionEvent;
import android.view.Surface;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URI;
import java.nio.charset.StandardCharsets;
import java.util.Map;
import java.util.Set;
import java.util.TimeZone;

/**
 * Thin Java bridge for the Rust/GPUI shell, mirroring rustyhome's
 * bridge pattern: Java owns only what Rust cannot reach directly
 * (HttpURLConnection with system TLS, SharedPreferences, intents,
 * SAF, bitmap decoding). All feed logic, parsing, ranking,
 * settings and UI are Rust/GPUI.
 *
 * Wire formats are documented in crates/rustyfeed/src/bridge.rs.
 */
public final class FeedBridge {
    static {
        System.loadLibrary("rustyfeed");
    }

    public static final int MODE_PANEL = 0;
    public static final int MODE_MAIN = 1;
    public static final int MODE_SETTINGS = 2;

    private static Context appContext;
    private static Activity currentActivity;
    private static String pendingExportOpml;

    private FeedBridge() {}

    // ---- native entry points (Rust) ----
    private static native void nativeInit(String filesDir, String prefsDump,
                                          int tzOffsetMinutes);
    private static native void nativeSetHostActivity(Activity activity);
    private static native void nativeSurfaceCreated(Surface surface, float scale, int mode);
    private static native void nativeSurfaceDestroyed(int mode);
    private static native void nativeMotion(int action, int actionIndex,
                                            int[] ids, float[] xs, float[] ys);
    private static native void nativeKey(int keyCode, int action, int metaState);
    static native void nativeEvent(String event);
    static native boolean nativeHasContent();
    private static native String nativeAgentCall(String requestJson, String caller);

    /** MCP-shaped agent dispatch; caller is Binder-verified. */
    public static String agentCall(String requestJson, String caller) {
        return nativeAgentCall(requestJson, caller);
    }

    /** Idempotent; called by the service and both activities. */
    public static synchronized void init(Context context) {
        if (appContext == null) {
            appContext = context.getApplicationContext();
        }
        int tzOffset = TimeZone.getDefault().getOffset(System.currentTimeMillis()) / 60_000;
        nativeInit(appContext.getFilesDir().getAbsolutePath(), prefsDump(), tzOffset);
    }

    public static void setHostActivity(Activity activity) {
        currentActivity = activity;
        init(activity);
        nativeSetHostActivity(activity);
    }

    public static void surfaceCreated(Surface surface, float scale, int mode) {
        nativeSurfaceCreated(surface, scale, mode);
    }

    public static void surfaceDestroyed(int mode) {
        nativeSurfaceDestroyed(mode);
    }

    public static void motion(MotionEvent event) {
        int count = event.getPointerCount();
        int[] ids = new int[count];
        float[] xs = new float[count];
        float[] ys = new float[count];
        for (int i = 0; i < count; i++) {
            ids[i] = event.getPointerId(i);
            xs[i] = event.getX(i);
            ys[i] = event.getY(i);
        }
        nativeMotion(event.getActionMasked(), event.getActionIndex(), ids, xs, ys);
    }

    public static void key(int keyCode, int action, int metaState) {
        nativeKey(keyCode, action, metaState);
    }

    // ---- SharedPreferences dump/apply (same files/keys as 0.2.x) ----

    private static String escape(String value) {
        return value.replace("\\", "\\\\")
                .replace("\t", "\\t")
                .replace("\n", "\\n")
                .replace("\r", "\\r");
    }

    private static String unescape(String value) {
        StringBuilder out = new StringBuilder(value.length());
        for (int i = 0; i < value.length(); i++) {
            char c = value.charAt(i);
            if (c == '\\' && i + 1 < value.length()) {
                char next = value.charAt(++i);
                switch (next) {
                    case 't': out.append('\t'); break;
                    case 'n': out.append('\n'); break;
                    case 'r': out.append('\r'); break;
                    default: out.append(next);
                }
            } else {
                out.append(c);
            }
        }
        return out.toString();
    }

    private static String prefsDump() {
        StringBuilder out = new StringBuilder();
        for (String file : new String[]{"feed_settings", "feed_state"}) {
            SharedPreferences prefs =
                    appContext.getSharedPreferences(file, Context.MODE_PRIVATE);
            for (Map.Entry<String, ?> entry : prefs.getAll().entrySet()) {
                Object value = entry.getValue();
                String type;
                String text;
                if (value instanceof Boolean) {
                    type = "b";
                    text = value.toString();
                } else if (value instanceof Integer) {
                    type = "i";
                    text = value.toString();
                } else if (value instanceof Set) {
                    type = "set";
                    StringBuilder joined = new StringBuilder();
                    for (Object item : (Set<?>) value) {
                        if (joined.length() > 0) joined.append('\u001f');
                        joined.append(String.valueOf(item));
                    }
                    text = joined.toString();
                } else {
                    type = "s";
                    text = String.valueOf(value);
                }
                out.append(file).append('\t').append(entry.getKey()).append('\t')
                        .append(type).append('\t').append(escape(text)).append('\n');
            }
        }
        return out.toString();
    }

    /** Called from Rust when settings/read/saved state changes. */
    public static String applyPrefs(String dump) {
        if (appContext == null) return "ERR";
        SharedPreferences.Editor settings =
                appContext.getSharedPreferences("feed_settings", Context.MODE_PRIVATE).edit();
        SharedPreferences.Editor state =
                appContext.getSharedPreferences("feed_state", Context.MODE_PRIVATE).edit();
        for (String line : dump.split("\n")) {
            String[] parts = line.split("\t", 4);
            if (parts.length < 4) continue;
            SharedPreferences.Editor editor =
                    "feed_state".equals(parts[0]) ? state : settings;
            String key = parts[1];
            String value = unescape(parts[3]);
            switch (parts[2]) {
                case "b":
                    editor.putBoolean(key, "true".equals(value));
                    break;
                case "i":
                    try {
                        editor.putInt(key, Integer.parseInt(value));
                    } catch (NumberFormatException ignored) {
                    }
                    break;
                case "set": {
                    java.util.HashSet<String> set = new java.util.HashSet<>();
                    if (!value.isEmpty()) {
                        for (String item : value.split("\u001f")) set.add(item);
                    }
                    editor.putStringSet(key, set);
                    break;
                }
                default:
                    editor.putString(key, value);
            }
        }
        settings.apply();
        state.apply();
        return "ok";
    }

    // ---- HTTP (system TLS; caps/timeouts as the Java build) ----

    private static final int MAX_BODY_BYTES = 8 * 1024 * 1024;

    private static final class TooLargeException extends Exception {
        TooLargeException(String message) { super(message); }
    }

    /**
     * Synchronous request on the caller's (Rust worker) thread.
     * Manual redirect handling (max 5, no HTTPS downgrade,
     * Authorization stripped on host change) so the endpoint
     * client can enforce FEED-SPEC §24.4. Returns
     * "code\nETag\nLast-Modified\nContent-Type\nCache-Control\n
     * Retry-After\nfinalUrl\nbase64(body)" or
     * "ERR\nkind\nmessage". Headers arrive as "name\tvalue" lines;
     * X-Rustyfeed-Allow-Insecure-Local is an internal flag for a
     * user-marked loopback/LAN HTTP endpoint and is never sent.
     */
    public static String http(String method, String url, String headers, String body) {
        boolean allowInsecureLocal = false;
        java.util.LinkedHashMap<String, String> requestHeaders =
                new java.util.LinkedHashMap<>();
        if (headers != null) {
            for (String line : headers.split("\n")) {
                int tab = line.indexOf('\t');
                if (tab <= 0) continue;
                String name = line.substring(0, tab);
                String value = line.substring(tab + 1);
                if ("X-Rustyfeed-Allow-Insecure-Local".equals(name)) {
                    allowInsecureLocal = "1".equals(value);
                } else {
                    requestHeaders.put(name, value);
                }
            }
        }
        String currentUrl = url;
        for (int redirect = 0; redirect <= 5; redirect++) {
            HttpURLConnection conn = null;
            try {
                boolean https = currentUrl.startsWith("https://");
                boolean http = currentUrl.startsWith("http://");
                if (!https && !(http && allowInsecureLocal)) {
                    return "ERR\ninsecure\nrefusing non-HTTPS feed URL";
                }
                conn = (HttpURLConnection) URI.create(currentUrl).toURL().openConnection();
                conn.setConnectTimeout(10_000);
                conn.setReadTimeout(15_000);
                conn.setRequestMethod(method);
                conn.setInstanceFollowRedirects(false);
                for (Map.Entry<String, String> header : requestHeaders.entrySet()) {
                    conn.setRequestProperty(header.getKey(), header.getValue());
                }
                if (body != null && !body.isEmpty()) {
                    conn.setDoOutput(true);
                    conn.getOutputStream().write(body.getBytes(StandardCharsets.UTF_8));
                }
                int code = conn.getResponseCode();
                if (code >= 300 && code < 400 && "GET".equals(method)) {
                    String location = conn.getHeaderField("Location");
                    if (location == null || location.isEmpty()) {
                        // Fall through and return the 3xx as-is.
                    } else {
                        if (redirect == 5) {
                            return "ERR\nnetwork\ntoo many redirects";
                        }
                        String next = URI.create(currentUrl).resolve(location).toString();
                        if (currentUrl.startsWith("https://") && next.startsWith("http://")) {
                            return "ERR\ninsecure\nrefusing HTTPS downgrade redirect";
                        }
                        String currentHost = URI.create(currentUrl).getHost();
                        String nextHost = URI.create(next).getHost();
                        if (currentHost == null || !currentHost.equalsIgnoreCase(
                                nextHost == null ? "" : nextHost)) {
                            requestHeaders.remove("Authorization");
                        }
                        currentUrl = next;
                        continue;
                    }
                }
                InputStream in = code >= 200 && code < 300
                        ? conn.getInputStream() : conn.getErrorStream();
                byte[] bytes = in == null ? new byte[0] : readCapped(in);
                return code + "\n"
                        + headerOrEmpty(conn, "ETag") + "\n"
                        + headerOrEmpty(conn, "Last-Modified") + "\n"
                        + headerOrEmpty(conn, "Content-Type") + "\n"
                        + headerOrEmpty(conn, "Cache-Control") + "\n"
                        + headerOrEmpty(conn, "Retry-After") + "\n"
                        + currentUrl + "\n"
                        + Base64.encodeToString(bytes, Base64.NO_WRAP);
            } catch (TooLargeException e) {
                return "ERR\ntoo-large\n" + e.getMessage();
            } catch (Exception e) {
                String message = e.getMessage();
                return "ERR\nnetwork\n" + (message == null || message.isEmpty()
                        ? e.getClass().getSimpleName() : message);
            } finally {
                if (conn != null) conn.disconnect();
            }
        }
        return "ERR\nnetwork\ntoo many redirects";
    }

    private static String headerOrEmpty(HttpURLConnection conn, String name) {
        String value = conn.getHeaderField(name);
        return value == null ? "" : value.replace("\n", " ").replace("\r", " ");
    }

    private static byte[] readCapped(InputStream in) throws Exception {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        int n;
        while ((n = in.read(buf)) >= 0) {
            out.write(buf, 0, n);
            if (out.size() > MAX_BODY_BYTES) {
                throw new TooLargeException("response larger than 8 MB, refusing");
            }
        }
        return out.toByteArray();
    }

    /**
     * Fetch + decode + downscale an image to PNG (max 720px wide),
     * base64. Empty string on any failure: images are decoration.
     */
    public static String fetchImagePng(String url) {
        HttpURLConnection conn = null;
        try {
            if (!url.startsWith("https://")) return "";
            conn = (HttpURLConnection) URI.create(url).toURL().openConnection();
            conn.setConnectTimeout(8_000);
            conn.setReadTimeout(10_000);
            conn.setRequestProperty("User-Agent",
                    "rustyhome-feed/0.5.1 (Android companion; public RSS reader)");
            int code = conn.getResponseCode();
            if (code < 200 || code >= 300) return "";
            BitmapFactory.Options opts = new BitmapFactory.Options();
            opts.inSampleSize = 2;
            Bitmap bitmap = BitmapFactory.decodeStream(conn.getInputStream(), null, opts);
            if (bitmap == null) return "";
            if (bitmap.getWidth() > 720) {
                int height = Math.max(1, bitmap.getHeight() * 720 / bitmap.getWidth());
                bitmap = Bitmap.createScaledBitmap(bitmap, 720, height, true);
            }
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            bitmap.compress(Bitmap.CompressFormat.PNG, 90, out);
            return Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP);
        } catch (Exception ignored) {
            return "";
        } finally {
            if (conn != null) conn.disconnect();
        }
    }

    // ---- intents / SAF, called from Rust ----

    public static String openUrl(String url) {
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(url));
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            appContext.startActivity(intent);
            return "ok";
        } catch (Exception e) {
            return "ERR";
        }
    }

    public static String openSettings() {
        try {
            Intent intent = new Intent(appContext, SettingsActivity.class);
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            appContext.startActivity(intent);
            return "ok";
        } catch (Exception e) {
            return "ERR";
        }
    }

    public static String closePanelOrFinish() {
        if (FeedOverlayService.requestClose()) return "ok";
        Activity activity = currentActivity;
        if (activity != null) {
            activity.runOnUiThread(activity::finish);
            return "ok";
        }
        return "ERR";
    }

    public static String importOpml() {
        Activity activity = currentActivity;
        if (activity == null) return "ERR";
        activity.runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");
            activity.startActivityForResult(intent, SettingsActivity.REQ_IMPORT_OPML);
        });
        return "ok";
    }

    public static String exportOpml(String content) {
        Activity activity = currentActivity;
        if (activity == null) return "ERR";
        pendingExportOpml = content;
        activity.runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_CREATE_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("text/x-opml");
            intent.putExtra(Intent.EXTRA_TITLE, "rustyfeed.opml");
            activity.startActivityForResult(intent, SettingsActivity.REQ_EXPORT_OPML);
        });
        return "ok";
    }

    /** Import an agent .rf.json bundle via the file picker. */
    public static String importBundle() {
        Activity activity = currentActivity;
        if (activity == null) return "ERR";
        activity.runOnUiThread(() -> {
            Intent intent = new Intent(Intent.ACTION_OPEN_DOCUMENT);
            intent.addCategory(Intent.CATEGORY_OPENABLE);
            intent.setType("*/*");
            activity.startActivityForResult(intent, SettingsActivity.REQ_IMPORT_BUNDLE);
        });
        return "ok";
    }

    static String takePendingExportOpml() {
        String content = pendingExportOpml;
        pendingExportOpml = null;
        return content;
    }
}
