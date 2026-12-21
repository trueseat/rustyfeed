package dev.rustyhome.feed;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URI;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.util.ArrayList;
import java.util.List;
import java.util.Properties;

/**
 * HTTP fetch + on-disk cache for one feed source. Pure Java (the
 * cache directory is passed in), no Android imports.
 *
 * Behaviour:
 *   - Cache-first within the TTL: no network at all.
 *   - Conditional GET (ETag / Last-Modified) after the TTL; a 304
 *     refreshes the cache timestamp without re-downloading.
 *   - Offline / error fallback: any cached copy, however old, is
 *     served with {@code stale=true} and the error attached, so
 *     the panel shows old items plus an honest banner instead of
 *     an empty screen.
 *   - Local rate floor: at most one network attempt per source per
 *     {@link #minNetworkGapMillis} even on manual refresh, so
 *     hammering Refresh cannot get the user rate-limited (429) by
 *     Reddit/Wykop. Manual refresh bypasses the TTL, not the floor.
 *   - Response body capped at 2 MB; timeouts bounded; HTTPS only
 *     (source URLs are built by FeedSource, never user-typed).
 *   - A descriptive User-Agent with no device or user identifiers.
 */
public final class FeedFetcher {
    public static final String USER_AGENT =
            "rustyhome-feed/0.2.0 (Android companion; public RSS reader)";
    private static final int MAX_BODY_BYTES = 2 * 1024 * 1024;
    private static final int CONNECT_TIMEOUT_MS = 10_000;
    private static final int READ_TIMEOUT_MS = 15_000;

    public static final class SourceResult {
        public final FeedSource source;
        public final List<FeedItem> items;
        /** Human-readable error, or null on clean success/cache. */
        public final String error;
        public final boolean fromCache;
        /** True when items may be older than the TTL (offline etc.). */
        public final boolean stale;
        /** When the served copy was fetched from the network. */
        public final long fetchedAtMillis;
        /** True when this call actually touched the network. */
        public final boolean didNetwork;

        SourceResult(FeedSource source, List<FeedItem> items, String error,
                     boolean fromCache, boolean stale, long fetchedAtMillis,
                     boolean didNetwork) {
            this.source = source;
            this.items = items;
            this.error = error;
            this.fromCache = fromCache;
            this.stale = stale;
            this.fetchedAtMillis = fetchedAtMillis;
            this.didNetwork = didNetwork;
        }
    }

    private final File cacheDir;

    public FeedFetcher(File cacheDir) {
        this.cacheDir = cacheDir;
    }

    static long minNetworkGapMillis(FeedSource.Kind kind) {
        // Reddit unauthenticated RSS: roughly one request/minute.
        return kind == FeedSource.Kind.REDDIT ? 60_000L : 30_000L;
    }

    // Wykop API credentials/token, set by FeedEngine from settings.
    private String wykopKey = "", wykopSecret = "", wykopToken = "";
    public void setWykopCredentials(String key, String secret) {
        if (!key.equals(wykopKey) || !secret.equals(wykopSecret)) wykopToken = "";
        wykopKey = key; wykopSecret = secret;
    }

    private List<FeedItem> parseSource(FeedSource source, byte[] body)
            throws FeedParser.FeedParseException {
        List<FeedItem> raw;
        if (source.isWykopApi()) {
            raw = WykopApi.parseEntries(
                    new String(body, StandardCharsets.UTF_8),
                    source.label, source.tag);
        } else {
            raw = FeedParser.parse(body, labelFor(source));
        }
        List<FeedItem> out = new ArrayList<>(raw.size());
        for (FeedItem item : raw) {
            // Tag-stream news keeps NEWS; everything else takes
            // the source category.
            if (source.kind == FeedSource.Kind.WYKOP_TAG
                    && item.category == FeedItem.Category.NEWS) out.add(item);
            else out.add(item.withCategory(source.category));
        }
        return out;
    }

    private String wykopAuthToken() throws IOException {
        if (!wykopToken.isEmpty()) return wykopToken;
        HttpURLConnection conn = null;
        try {
            conn = (HttpURLConnection) URI.create(
                    "https://wykop.pl/api/v3/auth").toURL().openConnection();
            conn.setConnectTimeout(CONNECT_TIMEOUT_MS);
            conn.setReadTimeout(READ_TIMEOUT_MS);
            conn.setRequestMethod("POST");
            conn.setDoOutput(true);
            conn.setRequestProperty("User-Agent", USER_AGENT);
            conn.setRequestProperty("Content-Type", "application/json");
            byte[] payload = WykopApi.authBody(wykopKey, wykopSecret)
                    .getBytes(StandardCharsets.UTF_8);
            conn.getOutputStream().write(payload);
            int code = conn.getResponseCode();
            InputStream in = code >= 200 && code < 300
                    ? conn.getInputStream() : conn.getErrorStream();
            String body = in == null ? "" : new String(readCapped(in), StandardCharsets.UTF_8);
            if (code < 200 || code >= 300) {
                String msg = WykopApi.errorMessage(body);
                throw new IOException("Wykop API auth HTTP " + code
                        + (msg.isEmpty() ? "" : " (" + msg + ")")
                        + " — check app key/secret in Settings");
            }
            wykopToken = WykopApi.tokenFromAuth(body);
            if (wykopToken.isEmpty()) throw new IOException("Wykop API auth: no token");
            return wykopToken;
        } finally {
            if (conn != null) conn.disconnect();
        }
    }

    /** Cached copy only, never network. Null when nothing cached. */
    public SourceResult cachedOnly(FeedSource source) {
        CacheEntry entry = readCache(source);
        if (entry == null || entry.body == null) return null;
        try {
            List<FeedItem> items = parseSource(source, entry.body);
            return new SourceResult(source, items, null, true, true,
                    entry.fetchedAtMillis, false);
        } catch (FeedParser.FeedParseException e) {
            return null;
        }
    }

    /**
     * Fetch honoring TTL / force / rate floor. {@code ttlMillis}
     * of 0 means manual-only: cached copy is always fresh enough
     * unless {@code force} is set.
     */
    public SourceResult fetch(FeedSource source, long ttlMillis, boolean force) {
        long now = System.currentTimeMillis();
        CacheEntry entry = readCache(source);

        if (entry != null && entry.body != null && !force) {
            boolean fresh = ttlMillis <= 0
                    || now - entry.fetchedAtMillis < ttlMillis;
            if (fresh) {
                SourceResult cached = parseCached(source, entry, null, false);
                if (cached != null) return cached;
            }
        }
        if (entry != null && now - entry.lastAttemptMillis
                < minNetworkGapMillis(source.kind)) {
            long waitSec = (minNetworkGapMillis(source.kind)
                    - (now - entry.lastAttemptMillis) + 999) / 1000;
            SourceResult cached = parseCached(source, entry,
                    source.label + ": refresh rate-limited locally, "
                            + "try again in " + waitSec + " s", true);
            if (cached != null) return cached;
            return new SourceResult(source, new ArrayList<FeedItem>(),
                    source.label + ": refresh rate-limited locally, "
                            + "try again in " + waitSec + " s",
                    false, true, 0, false);
        }
        return fetchNetwork(source, entry, now);
    }

    private SourceResult fetchNetwork(FeedSource source, CacheEntry entry, long now) {
        HttpURLConnection conn = null;
        try {
            URL url = URI.create(source.url).toURL();
            if (!"https".equals(url.getProtocol())) {
                throw new IOException("refusing non-HTTPS feed URL");
            }
            conn = (HttpURLConnection) url.openConnection();
            conn.setConnectTimeout(CONNECT_TIMEOUT_MS);
            conn.setReadTimeout(READ_TIMEOUT_MS);
            conn.setRequestProperty("User-Agent", USER_AGENT);
            conn.setRequestProperty("Accept",
                    "application/atom+xml, application/rss+xml, application/feed+json, application/json, application/xml;q=0.9, */*;q=0.5");
            if (source.isWykopApi()) {
                conn.setRequestProperty("Authorization", "Bearer " + wykopAuthToken());
            }
            if (entry != null && entry.body != null) {
                if (entry.etag != null) {
                    conn.setRequestProperty("If-None-Match", entry.etag);
                }
                if (entry.lastModified != null) {
                    conn.setRequestProperty("If-Modified-Since", entry.lastModified);
                }
            }
            int code = conn.getResponseCode();
            if (code == HttpURLConnection.HTTP_NOT_MODIFIED
                    && entry != null && entry.body != null) {
                writeMeta(source, now, now, entry.etag, entry.lastModified);
                CacheEntry refreshed = new CacheEntry(
                        entry.body, now, now, entry.etag, entry.lastModified);
                SourceResult cached = parseCached(source, refreshed, null, false);
                if (cached != null) {
                    return new SourceResult(source, cached.items, null,
                            true, false, now, true);
                }
            }
            if (code == 401 && source.isWykopApi()) wykopToken = "";
            if (code == 429) {
                throw new IOException("HTTP 429 (rate limited by "
                        + source.label + ")");
            }
            if (code < 200 || code >= 300) {
                throw new IOException("HTTP " + code + " from " + source.label);
            }
            byte[] body = readCapped(conn.getInputStream());
            List<FeedItem> items = parseSource(source, body);
            String etag = conn.getHeaderField("ETag");
            String lastModified = conn.getHeaderField("Last-Modified");
            writeCache(source, body, now, etag, lastModified);
            return new SourceResult(source, items, null, false, false, now, true);
        } catch (Exception e) {
            // Record the attempt so the rate floor also covers
            // failures (a 429 must not be retried in a tight loop).
            if (entry != null) {
                writeMeta(source, entry.fetchedAtMillis, now,
                        entry.etag, entry.lastModified);
                SourceResult cached = parseCached(source, entry,
                        describe(source, e), true);
                if (cached != null) {
                    return new SourceResult(source, cached.items, cached.error,
                            true, true, entry.fetchedAtMillis, true);
                }
            } else {
                writeMeta(source, 0, now, null, null);
            }
            return new SourceResult(source, new ArrayList<FeedItem>(),
                    describe(source, e), false, true, 0, true);
        } finally {
            if (conn != null) conn.disconnect();
        }
    }

    private static String describe(FeedSource source, Exception e) {
        String msg = e.getMessage();
        if (msg == null || msg.isEmpty()) msg = e.getClass().getSimpleName();
        if (e instanceof FeedParser.FeedParseException) {
            return source.label + ": unreadable feed (" + msg + ")";
        }
        return source.label + ": " + msg;
    }

    private SourceResult parseCached(FeedSource source, CacheEntry entry,
                                     String error, boolean stale) {
        if (entry.body == null) return null;
        try {
            List<FeedItem> items = parseSource(source, entry.body);
            return new SourceResult(source, items, error, true, stale,
                    entry.fetchedAtMillis, false);
        } catch (FeedParser.FeedParseException e) {
            return null;
        }
    }

    private static String labelFor(FeedSource source) {
        return source.itemSourceLabel.isEmpty()
                ? source.label : source.itemSourceLabel;
    }

    private static byte[] readCapped(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        int n;
        while ((n = in.read(buf)) >= 0) {
            out.write(buf, 0, n);
            if (out.size() > MAX_BODY_BYTES) {
                throw new IOException("feed larger than 2 MB, refusing");
            }
        }
        return out.toByteArray();
    }

    // ---- cache files -------------------------------------------------

    private static final class CacheEntry {
        final byte[] body;
        final long fetchedAtMillis;
        final long lastAttemptMillis;
        final String etag;
        final String lastModified;

        CacheEntry(byte[] body, long fetchedAtMillis, long lastAttemptMillis,
                   String etag, String lastModified) {
            this.body = body;
            this.fetchedAtMillis = fetchedAtMillis;
            this.lastAttemptMillis = lastAttemptMillis;
            this.etag = etag;
            this.lastModified = lastModified;
        }
    }

    private String cacheKey(FeedSource source) {
        try {
            MessageDigest digest = MessageDigest.getInstance("SHA-256");
            byte[] hash = digest.digest(source.url.getBytes(StandardCharsets.UTF_8));
            StringBuilder hex = new StringBuilder();
            for (int i = 0; i < 12; i++) {
                hex.append(String.format("%02x", hash[i] & 0xff));
            }
            return hex.toString();
        } catch (Exception e) {
            return Integer.toHexString(source.url.hashCode());
        }
    }

    private File bodyFile(FeedSource source) {
        return new File(cacheDir, cacheKey(source) + ".xml");
    }

    private File metaFile(FeedSource source) {
        return new File(cacheDir, cacheKey(source) + ".meta");
    }

    private CacheEntry readCache(FeedSource source) {
        File body = bodyFile(source);
        Properties meta = readMeta(source);
        long fetchedAt = parseLong(meta.getProperty("fetchedAt"));
        long lastAttempt = parseLong(meta.getProperty("lastAttemptAt"));
        if (!body.isFile()) {
            // Attempt-only record (a previous fetch failed before
            // any body was cached): body stays null, but the
            // attempt timestamp still drives the rate floor.
            if (lastAttempt <= 0) return null;
            return new CacheEntry(null, fetchedAt, lastAttempt,
                    meta.getProperty("etag"), meta.getProperty("lastModified"));
        }
        try (InputStream in = new FileInputStream(body)) {
            byte[] bytes = readCapped(in);
            return new CacheEntry(bytes, fetchedAt, lastAttempt,
                    meta.getProperty("etag"), meta.getProperty("lastModified"));
        } catch (IOException e) {
            return null;
        }
    }

    private Properties readMeta(FeedSource source) {
        Properties meta = new Properties();
        File file = metaFile(source);
        if (file.isFile()) {
            try (InputStream in = new FileInputStream(file)) {
                meta.load(in);
            } catch (IOException ignored) {
                // Corrupt meta: treat as never fetched.
            }
        }
        return meta;
    }

    private void writeCache(FeedSource source, byte[] body, long now,
                            String etag, String lastModified) {
        try {
            if (!cacheDir.isDirectory()) cacheDir.mkdirs();
            File tmp = new File(cacheDir, cacheKey(source) + ".tmp");
            try (FileOutputStream out = new FileOutputStream(tmp)) {
                out.write(body);
            }
            if (!tmp.renameTo(bodyFile(source))) {
                try (FileOutputStream out = new FileOutputStream(bodyFile(source))) {
                    out.write(body);
                }
                tmp.delete();
            }
        } catch (IOException ignored) {
            // Cache write failure must not fail the fetch.
        }
        writeMeta(source, now, now, etag, lastModified);
    }

    private void writeMeta(FeedSource source, long fetchedAt, long lastAttempt,
                           String etag, String lastModified) {
        try {
            if (!cacheDir.isDirectory()) cacheDir.mkdirs();
            Properties meta = new Properties();
            meta.setProperty("url", source.url);
            meta.setProperty("fetchedAt", Long.toString(fetchedAt));
            meta.setProperty("lastAttemptAt", Long.toString(lastAttempt));
            if (etag != null) meta.setProperty("etag", etag);
            if (lastModified != null) meta.setProperty("lastModified", lastModified);
            try (FileOutputStream out = new FileOutputStream(metaFile(source))) {
                meta.store(out, "rustyhome feed cache");
            }
        } catch (IOException ignored) {
            // See writeCache.
        }
    }

    private static long parseLong(String s) {
        if (s == null) return 0;
        try {
            return Long.parseLong(s.trim());
        } catch (NumberFormatException e) {
            return 0;
        }
    }
}
