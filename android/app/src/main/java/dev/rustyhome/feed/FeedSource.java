package dev.rustyhome.feed;

import java.io.UnsupportedEncodingException;
import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Feed source definitions and the pure merge/dedupe logic.
 *
 * Endpoints (public, no login, no API key):
 *   Reddit: https://www.reddit.com/r/&lt;sub&gt;/.rss  (Atom despite
 *           the .rss suffix). Several subreddits are combined into a
 *           single multireddit request /r/a+b+c/.rss because
 *           unauthenticated Reddit RSS is aggressively rate limited
 *           (HTTP 429 after roughly one request per minute from one
 *           address in 2026 reports); one combined request is the
 *           difference between working and permanent 429s. The
 *           per-item source label comes from the Atom category term.
 *   Wykop:  https://wykop.pl/rss/ (main page, RSS 2.0; verified
 *           live 2026-12-20) and the historical per-tag form
 *           https://wykop.pl/tag/&lt;tag&gt;/rss/ . The tag form
 *           returned HTTP 404 when checked 2026-12-20, so tag
 *           sources currently surface as a per-source error while
 *           the main feed keeps working; the URL is kept because it
 *           is the documented historical shape and may return.
 *
 * Pure Java: no Android imports, host-testable.
 */
public final class FeedSource {
    public enum Kind { REDDIT, WYKOP_NEWS, WYKOP_MIKROBLOG, WYKOP_TAG, GENERIC }

    public final Kind kind;
    public final FeedItem.Category category;
    /** Wykop tag for WYKOP_TAG sources, else empty. */
    public final String tag;
    /** Display label, e.g. "Reddit" or "Wykop #technologia". */
    public final String label;
    public final String url;
    /**
     * For a single-subreddit Reddit source, the label applied to its
     * items ("r/android"); empty for combined/Wykop sources, where
     * the parser label / category term decides.
     */
    public final String itemSourceLabel;

    private FeedSource(Kind kind, String label, String url, String itemSourceLabel) {
        this(kind, label, url, itemSourceLabel, "");
    }

    private FeedSource(Kind kind, String label, String url,
                       String itemSourceLabel, String tag) {
        this.kind = kind;
        this.label = label;
        this.url = url;
        this.itemSourceLabel = itemSourceLabel;
        this.tag = tag == null ? "" : tag;
        switch (kind) {
            case REDDIT: category = FeedItem.Category.REDDIT; break;
            case WYKOP_NEWS: category = FeedItem.Category.NEWS; break;
            case WYKOP_MIKROBLOG:
            case WYKOP_TAG: category = FeedItem.Category.MIKROBLOG; break;
            default: category = FeedItem.Category.CUSTOM;
        }
    }

    public boolean isWykopApi() {
        return kind == Kind.WYKOP_MIKROBLOG || kind == Kind.WYKOP_TAG;
    }

    public static final int MAX_SUBREDDITS = 10;
    public static final int MAX_TAGS = 5;
    public static final int MAX_ITEMS = 150;

    public static List<FeedSource> build(boolean redditEnabled, List<String> subreddits,
                                         boolean wykopEnabled, List<String> wykopTags) {
        return build(redditEnabled, subreddits, wykopEnabled, wykopTags,
                false, null);
    }

    /**
     * Generalized source list. Wykop mikroblog/tag sources use the
     * official API v3 (no RSS exists for mikroblog; tag RSS 404s)
     * and are only added when the user supplied their own Wykop
     * app key/secret in Settings. Generic sources are user RSS /
     * Atom / JSON Feed URLs (https only).
     */
    public static List<FeedSource> build(boolean redditEnabled, List<String> subreddits,
                                         boolean wykopEnabled, List<String> wykopTags,
                                         boolean wykopApiConfigured,
                                         List<String> genericUrls) {
        List<FeedSource> out = new ArrayList<>();
        if (redditEnabled && subreddits != null && !subreddits.isEmpty()) {
            List<String> subs = subreddits.subList(
                    0, Math.min(subreddits.size(), MAX_SUBREDDITS));
            StringBuilder url = new StringBuilder("https://www.reddit.com/r/");
            for (int i = 0; i < subs.size(); i++) {
                if (i > 0) url.append('+');
                url.append(subs.get(i));
            }
            url.append("/.rss");
            String itemLabel = subs.size() == 1 ? "r/" + subs.get(0) : "";
            out.add(new FeedSource(Kind.REDDIT, "Reddit", url.toString(), itemLabel));
        }
        if (wykopEnabled) {
            if (wykopApiConfigured) {
                out.add(new FeedSource(Kind.WYKOP_MIKROBLOG, "Wykop mikroblog",
                        "https://wykop.pl/api/v3/entries?sort=hot&limit=50",
                        "Wykop mikroblog"));
                if (wykopTags != null) {
                    int n = Math.min(wykopTags.size(), MAX_TAGS);
                    for (int i = 0; i < n; i++) {
                        String tag = wykopTags.get(i);
                        out.add(new FeedSource(Kind.WYKOP_TAG, "Wykop #" + tag,
                                "https://wykop.pl/api/v3/tags/"
                                        + encodePathSegment(tag)
                                        + "/stream?type=entry&sort=all&limit=50",
                                "Wykop #" + tag, tag));
                    }
                }
            }
            out.add(new FeedSource(Kind.WYKOP_NEWS, "Wykop news",
                    "https://wykop.pl/rss/", "Wykop news"));
        }
        if (genericUrls != null) {
            int n = Math.min(genericUrls.size(), MAX_GENERIC);
            for (int i = 0; i < n; i++) {
                String url = genericUrls.get(i).trim();
                if (!url.startsWith("https://")) continue;
                out.add(new FeedSource(Kind.GENERIC, hostLabel(url), url, hostLabel(url)));
            }
        }
        return out;
    }

    public static final int MAX_GENERIC = 20;

    static String hostLabel(String url) {
        String s = url;
        int scheme = s.indexOf("://");
        if (scheme >= 0) s = s.substring(scheme + 3);
        int slash = s.indexOf('/');
        if (slash >= 0) s = s.substring(0, slash);
        return s.isEmpty() ? "Feed" : s;
    }

    /** Parse user feed URLs (one per line / comma separated). */
    public static List<String> parseUrls(String raw) {
        LinkedHashSet<String> out = new LinkedHashSet<>();
        if (raw != null) {
            for (String part : raw.split("[,;\\s]+")) {
                String u = part.trim();
                if (u.startsWith("https://") && u.length() > 10) out.add(u);
            }
        }
        return new ArrayList<>(out);
    }

    /**
     * Parse a user-edited list (comma / whitespace / newline
     * separated). Entries may carry an "r/" or "#" prefix, which is
     * stripped. Invalid entries are dropped here and reported by
     * {@link #invalidEntries(String, boolean)} so the settings UI
     * can warn instead of silently saving a broken source.
     */
    public static List<String> parseList(String raw, boolean subreddits) {
        LinkedHashSet<String> out = new LinkedHashSet<>();
        for (String token : tokens(raw)) {
            String name = normalizeName(token, subreddits);
            if (name != null) out.add(name);
        }
        return new ArrayList<>(out);
    }

    public static List<String> invalidEntries(String raw, boolean subreddits) {
        List<String> out = new ArrayList<>();
        for (String token : tokens(raw)) {
            if (normalizeName(token, subreddits) == null) out.add(token);
        }
        return out;
    }

    private static List<String> tokens(String raw) {
        List<String> out = new ArrayList<>();
        if (raw == null) return out;
        for (String part : raw.split("[,;\\s]+")) {
            String t = part.trim();
            if (!t.isEmpty()) out.add(t);
        }
        return out;
    }

    private static String normalizeName(String token, boolean subreddit) {
        String name = token.trim();
        if (name.startsWith("#")) name = name.substring(1);
        if (name.length() > 2 && (name.startsWith("r/") || name.startsWith("R/"))) {
            name = name.substring(2);
        }
        if (name.isEmpty() || name.length() > 30) return null;
        for (int i = 0; i < name.length(); i++) {
            char c = name.charAt(i);
            boolean ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
                    || (c >= '0' && c <= '9') || c == '_'
                    // Wykop tags use Polish diacritics; subreddit
                    // names do not.
                    || (!subreddit && c > 127 && Character.isLetter(c));
            if (!ok) return null;
        }
        // Reddit names are case-insensitive; keep the user's case
        // for display in the single-sub label but dedupe lowercased
        // by the caller storing exactly this value.
        return subreddit ? name : name.toLowerCase(Locale.ROOT);
    }

    /** Percent-encode one URL path segment (UTF-8). */
    static String encodePathSegment(String segment) {
        StringBuilder out = new StringBuilder();
        try {
            for (byte b : segment.getBytes("UTF-8")) {
                int c = b & 0xff;
                boolean unreserved = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
                        || (c >= '0' && c <= '9')
                        || c == '-' || c == '_' || c == '.' || c == '~';
                if (unreserved) {
                    out.append((char) c);
                } else {
                    out.append('%');
                    out.append(Character.toUpperCase(Character.forDigit(c >> 4, 16)));
                    out.append(Character.toUpperCase(Character.forDigit(c & 0xf, 16)));
                }
            }
        } catch (UnsupportedEncodingException e) {
            return segment; // UTF-8 is always available.
        }
        return out.toString();
    }

    /**
     * Merge per-source items: dedupe by normalized link (falling
     * back to id, then title+source), newest first, undated last,
     * capped at {@link #MAX_ITEMS}.
     */
    public static List<FeedItem> merge(List<FeedItem> items) {
        Set<String> seen = new HashSet<>();
        List<FeedItem> out = new ArrayList<>();
        for (FeedItem item : items) {
            if (item.title.isEmpty() || item.link.isEmpty()) continue;
            String key = normalizeLink(item.link);
            if (key.isEmpty()) key = item.id;
            if (key.isEmpty()) key = item.source + "\n" + item.title;
            if (seen.add(key)) out.add(item);
        }
        Collections.sort(out, new Comparator<FeedItem>() {
            @Override
            public int compare(FeedItem a, FeedItem b) {
                long ta = a.publishedMillis;
                long tb = b.publishedMillis;
                if (ta != tb) return ta > tb ? -1 : 1;
                return a.title.compareToIgnoreCase(b.title);
            }
        });
        if (out.size() > MAX_ITEMS) {
            return new ArrayList<>(out.subList(0, MAX_ITEMS));
        }
        return out;
    }

    /** Link normalization for dedupe: drop tracking params/fragment. */
    static String normalizeLink(String link) {
        if (link == null) return "";
        String s = link.trim();
        int hash = s.indexOf('#');
        if (hash >= 0) s = s.substring(0, hash);
        int q = s.indexOf('?');
        if (q >= 0) {
            String base = s.substring(0, q);
            StringBuilder kept = new StringBuilder();
            for (String param : s.substring(q + 1).split("&")) {
                String name = param;
                int eq = param.indexOf('=');
                if (eq >= 0) name = param.substring(0, eq);
                String lower = name.toLowerCase(Locale.ROOT);
                if (lower.startsWith("utm_") || lower.equals("fbclid")
                        || lower.equals("gclid")) {
                    continue;
                }
                if (kept.length() > 0) kept.append('&');
                kept.append(param);
            }
            s = kept.length() > 0 ? base + "?" + kept : base;
        }
        if (s.endsWith("/") && s.length() > 1) s = s.substring(0, s.length() - 1);
        return s.toLowerCase(Locale.ROOT);
    }
}
