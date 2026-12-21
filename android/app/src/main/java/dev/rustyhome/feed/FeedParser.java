package dev.rustyhome.feed;

import java.io.IOException;
import java.io.InputStream;
import java.text.ParseException;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Date;
import java.util.HashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.TimeZone;

/**
 * RSS 2.0 + Atom parser built on a small purpose-written XML pull
 * tokenizer.
 *
 * Why not a platform pull parser: org.xmlpull.v1 exists on Android
 * but not on a desktop JDK, and javax.xml.stream exists on the JDK
 * but not on Android. A tiny tokenizer for the feed subset keeps
 * this class pure Java, so the exact code that ships in the APK is
 * host-tested by android/tools/FeedParserTest.java, and it is
 * XXE-safe by construction: DTDs are skipped wholesale, external
 * entities are never resolved, and only the five predefined XML
 * entities plus numeric character references are expanded.
 *
 * Tolerances: mismatched end tags pop to the matching open tag,
 * a truncated final item is discarded, unknown elements are
 * ignored, and a document with no feed/channel element at all is
 * rejected so an HTML error page is an error state, not an empty
 * feed. Input is decoded as UTF-8 (both supported sources serve
 * UTF-8); a conflicting XML encoding declaration is ignored.
 */
public final class FeedParser {

    public static final class FeedParseException extends Exception {
        public FeedParseException(String message) {
            super(message);
        }
    }

    private static final int MAX_ITEMS_PER_FEED = 200;
    private static final int MAX_TITLE_CHARS = 300;
    private static final int MAX_SUMMARY_CHARS = 500;

    private FeedParser() {}

    public static List<FeedItem> parse(byte[] bytes, String sourceLabel)
            throws FeedParseException {
        String xml = new String(bytes, java.nio.charset.StandardCharsets.UTF_8);
        return parse(xml, sourceLabel);
    }

    public static List<FeedItem> parse(InputStream in, String sourceLabel)
            throws IOException, FeedParseException {
        java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
        byte[] buf = new byte[8192];
        int n;
        while ((n = in.read(buf)) >= 0) out.write(buf, 0, n);
        return parse(out.toByteArray(), sourceLabel);
    }

    public static List<FeedItem> parse(String xml, String sourceLabel)
            throws FeedParseException {
        if (xml == null) throw new FeedParseException("empty document");
        String trimmed = xml.trim();
        if (trimmed.startsWith("{")) return parseJsonFeed(trimmed, sourceLabel);
        Pull pull = new Pull(xml);
        List<FeedItem> items = new ArrayList<>();
        boolean sawFeedRoot = false;

        // Current item being collected; null outside item/entry.
        Map<String, String> fields = null;
        String categoryTerm = null;
        // Element stack (local names) for context checks.
        List<String> stack = new ArrayList<>();
        // Text accumulator for the innermost element we care about.
        StringBuilder text = new StringBuilder();
        String textElement = null;

        Pull.Event ev;
        while ((ev = pull.next()) != null) {
            if (ev.type == Pull.START) {
                String name = ev.name;
                if (name.equals("rss") || name.equals("feed")
                        || name.equals("channel") || name.equals("rdf")) {
                    sawFeedRoot = true;
                }
                boolean inItem = fields != null;
                if (!inItem && (name.equals("item") || name.equals("entry"))) {
                    fields = new HashMap<>();
                    categoryTerm = null;
                } else if (inItem) {
                    if (name.equals("link")) {
                        // Atom: <link rel="alternate" href="..."/>
                        String href = ev.attrs.get("href");
                        String rel = ev.attrs.get("rel");
                        if (href != null && (rel == null || rel.equals("alternate"))) {
                            fields.put("link", href.trim());
                        }
                    } else if (name.equals("category")) {
                        // Atom category term = subreddit name on Reddit.
                        String term = ev.attrs.get("term");
                        if (term != null && categoryTerm == null) {
                            categoryTerm = term.trim();
                        }
                    }
                }
                stack.add(name);
                textElement = name;
                text.setLength(0);
            } else if (ev.type == Pull.TEXT) {
                if (textElement != null) text.append(ev.text);
            } else if (ev.type == Pull.END) {
                String name = ev.name;
                // Pop to the matching open tag; tolerate mismatch.
                int idx = stack.lastIndexOf(name);
                if (idx >= 0) {
                    while (stack.size() > idx) stack.remove(stack.size() - 1);
                }
                if (fields != null && name.equals(textElement)) {
                    String value = text.toString().trim();
                    if (!value.isEmpty()) {
                        // First occurrence wins (e.g. Atom published
                        // before updated is handled by field choice
                        // below, not by overwriting).
                        if (!fields.containsKey(name)) fields.put(name, value);
                    }
                }
                if (fields != null && (name.equals("item") || name.equals("entry"))) {
                    FeedItem item = buildItem(fields, categoryTerm, sourceLabel);
                    if (item != null) items.add(item);
                    fields = null;
                    categoryTerm = null;
                    if (items.size() >= MAX_ITEMS_PER_FEED) break;
                }
                textElement = stack.isEmpty() ? null : stack.get(stack.size() - 1);
                text.setLength(0);
            }
        }
        if (!sawFeedRoot) {
            throw new FeedParseException("not an RSS/Atom document");
        }
        return items;
    }

    private static FeedItem buildItem(Map<String, String> f, String categoryTerm,
                                      String sourceLabel) {
        String title = cleanText(first(f, "title"));
        String link = first(f, "link");
        if (link != null) link = link.trim();
        if (title.isEmpty() || link == null || link.isEmpty()) return null;
        if (!(link.startsWith("https://") || link.startsWith("http://"))) return null;

        String id = first(f, "guid", "id");
        String dateText = first(f, "pubdate", "published", "updated", "date");
        long published = parseDate(dateText);
        String summary = cleanText(first(f, "description", "summary", "content", "encoded"));
        if (summary.length() > MAX_SUMMARY_CHARS) {
            summary = summary.substring(0, MAX_SUMMARY_CHARS).trim() + "…";
        }
        if (title.length() > MAX_TITLE_CHARS) {
            title = title.substring(0, MAX_TITLE_CHARS).trim() + "…";
        }
        String image = extractImage(first(f, "description", "summary", "content", "encoded"));
        String author = cleanText(first(f, "creator", "author", "name"));
        java.util.List<String> tags = new java.util.ArrayList<>();
        String cat = first(f, "category");
        if (cat != null) {
            for (String t : cat.split("[,\\s]+")) {
                String tag = t.trim().toLowerCase(java.util.Locale.ROOT);
                if (!tag.isEmpty() && !tags.contains(tag)) tags.add(tag);
            }
        }
        if (categoryTerm != null && !categoryTerm.isEmpty()
                && !tags.contains(categoryTerm.toLowerCase(java.util.Locale.ROOT))) {
            tags.add(categoryTerm.toLowerCase(java.util.Locale.ROOT));
        }
        String source = sourceLabel;
        if ((source == null || source.isEmpty()) && categoryTerm != null
                && !categoryTerm.isEmpty()) {
            source = "r/" + categoryTerm;
        } else if (source != null && source.equals("Reddit")
                && categoryTerm != null && !categoryTerm.isEmpty()) {
            // Combined multireddit request: label per subreddit.
            source = "r/" + categoryTerm;
        }
        return new FeedItem(id == null ? "" : id.trim(), title, link,
                source == null ? "" : source, summary, published,
                FeedItem.Category.CUSTOM, author, tags, 0, image);
    }

    private static String first(Map<String, String> f, String... keys) {
        for (String key : keys) {
            String v = f.get(key);
            if (v != null && !v.trim().isEmpty()) return v;
        }
        return null;
    }

    /**
     * Strip HTML markup from a summary/title, collapse whitespace.
     * Entities were already expanded by the tokenizer; Reddit Atom
     * content is entity-escaped HTML, so after expansion it is real
     * markup here and tags are removed textually.
     */
    static String cleanText(String raw) {
        if (raw == null) return "";
        StringBuilder out = new StringBuilder(raw.length());
        boolean inTag = false;
        for (int i = 0; i < raw.length(); i++) {
            char c = raw.charAt(i);
            if (c == '<') {
                inTag = true;
                out.append(' ');
            } else if (c == '>') {
                inTag = false;
            } else if (!inTag) {
                out.append(c);
            }
        }
        String s = unescapeEntities(out.toString());
        s = s.replaceAll("\\s+", " ").trim();
        return s;
    }

    static String unescapeEntities(String s) {
        if (s.indexOf('&') < 0) return s;
        StringBuilder out = new StringBuilder(s.length());
        int i = 0;
        while (i < s.length()) {
            char c = s.charAt(i);
            if (c == '&') {
                int semi = s.indexOf(';', i);
                if (semi > i && semi - i <= 10) {
                    String ent = s.substring(i + 1, semi);
                    String replacement = entityValue(ent);
                    if (replacement != null) {
                        out.append(replacement);
                        i = semi + 1;
                        continue;
                    }
                }
            }
            out.append(c);
            i++;
        }
        return out.toString();
    }

    private static String entityValue(String ent) {
        switch (ent) {
            case "amp": return "&";
            case "lt": return "<";
            case "gt": return ">";
            case "quot": return "\"";
            case "apos": return "'";
            case "nbsp": return " ";
            default:
                try {
                    int code;
                    if (ent.startsWith("#x") || ent.startsWith("#X")) {
                        code = Integer.parseInt(ent.substring(2), 16);
                    } else if (ent.startsWith("#")) {
                        code = Integer.parseInt(ent.substring(1));
                    } else {
                        return null;
                    }
                    if (code <= 0 || code > 0x10FFFF) return null;
                    return new String(Character.toChars(code));
                } catch (NumberFormatException e) {
                    return null;
                }
        }
    }

    private static final String[] DATE_PATTERNS = {
        // Atom / ISO 8601.
        "yyyy-MM-dd'T'HH:mm:ssXXX",
        "yyyy-MM-dd'T'HH:mm:ss.SSSXXX",
        "yyyy-MM-dd'T'HH:mm:ss'Z'",
        "yyyy-MM-dd'T'HH:mm:ss.SSS'Z'",
        // RSS 2.0 RFC 822 (Wykop: Sun, 20 Dec 2026 14:49:03 +0100).
        "EEE, dd MMM yyyy HH:mm:ss Z",
        "EEE, dd MMM yyyy HH:mm Z",
        "dd MMM yyyy HH:mm:ss Z",
        "yyyy-MM-dd HH:mm:ss",
    };

    /** Epoch millis or 0 when unparseable. */
    static long parseDate(String text) {
        if (text == null) return 0;
        String s = text.trim();
        if (s.isEmpty()) return 0;
        // ISO offsets sometimes arrive as +00:00 with the XXX
        // pattern handled above; a trailing Z with offset pattern
        // is normalized for the literal-Z patterns.
        for (String pattern : DATE_PATTERNS) {
            try {
                SimpleDateFormat fmt = new SimpleDateFormat(pattern, Locale.US);
                fmt.setLenient(false);
                if (pattern.endsWith("'Z'")) {
                    fmt.setTimeZone(TimeZone.getTimeZone("UTC"));
                }
                Date d = fmt.parse(s);
                if (d != null) return d.getTime();
            } catch (ParseException e) {
                // Try the next pattern.
            }
        }
        return 0;
    }


    static String extractImage(String html) {
        if (html == null) return "";
        int img = html.toLowerCase(java.util.Locale.ROOT).indexOf("<img");
        if (img < 0) return "";
        int src = html.toLowerCase(java.util.Locale.ROOT).indexOf("src=", img);
        if (src < 0) return "";
        int q = src + 4;
        if (q >= html.length()) return "";
        char quote = html.charAt(q);
        if (quote == '"' || quote == '\'') {
            int end = html.indexOf(quote, q + 1);
            if (end > q) {
                String url = unescapeEntities(html.substring(q + 1, end).trim());
                return url.startsWith("https://") ? url : "";
            }
        }
        return "";
    }

    /** JSON Feed 1.x: {items:[{title,url,date_published,...}]} */
    static List<FeedItem> parseJsonFeed(String json, String sourceLabel)
            throws FeedParseException {
        Object root = JsonMini.parse(json);
        java.util.Map<String, Object> map = JsonMini.asMap(root);
        if (map == null) throw new FeedParseException("not a JSON Feed document");
        List<Object> items = JsonMini.asList(map.get("items"));
        if (items == null) throw new FeedParseException("JSON Feed has no items");
        String feedTitle = JsonMini.asString(map.get("title"));
        String label = sourceLabel == null || sourceLabel.isEmpty() ? feedTitle : sourceLabel;
        List<FeedItem> out = new ArrayList<>();
        for (Object o : items) {
            java.util.Map<String, Object> it = JsonMini.asMap(o);
            if (it == null) continue;
            String title = cleanText(JsonMini.asString(it.get("title")));
            String link = JsonMini.asString(it.get("url"));
            if (link.isEmpty()) link = JsonMini.asString(it.get("external_url"));
            if (title.isEmpty()) {
                title = cleanText(JsonMini.asString(it.get("content_text")));
                if (title.length() > 120) title = title.substring(0, 120).trim() + "…";
            }
            if (title.isEmpty() || !(link.startsWith("https://") || link.startsWith("http://"))) continue;
            String summary = cleanText(firstNonEmpty(
                    JsonMini.asString(it.get("summary")),
                    JsonMini.asString(it.get("content_text")),
                    JsonMini.asString(it.get("content_html"))));
            if (summary.length() > MAX_SUMMARY_CHARS)
                summary = summary.substring(0, MAX_SUMMARY_CHARS).trim() + "…";
            long published = parseDate(firstNonEmpty(
                    JsonMini.asString(it.get("date_published")),
                    JsonMini.asString(it.get("date_modified"))));
            java.util.List<String> tags = new java.util.ArrayList<>();
            List<Object> rawTags = JsonMini.asList(it.get("tags"));
            if (rawTags != null) for (Object t : rawTags)
                tags.add(JsonMini.asString(t).toLowerCase(java.util.Locale.ROOT));
            String author = "";
            java.util.Map<String, Object> a = JsonMini.asMap(it.get("author"));
            if (a != null) author = JsonMini.asString(a.get("name"));
            out.add(new FeedItem(JsonMini.asString(it.get("id")), title, link,
                    label, summary, published, FeedItem.Category.CUSTOM,
                    author, tags, 0, JsonMini.asString(it.get("image"))));
            if (out.size() >= MAX_ITEMS_PER_FEED) break;
        }
        return out;
    }

    private static String firstNonEmpty(String... values) {
        for (String v : values) if (v != null && !v.trim().isEmpty()) return v;
        return "";
    }

    /**
     * Minimal XML pull tokenizer: START / TEXT / END events with
     * local names lowercased, attributes entity-expanded, CDATA
     * delivered as text, comments/PIs/DOCTYPE skipped.
     */
    static final class Pull {
        static final int START = 1;
        static final int TEXT = 2;
        static final int END = 3;

        static final class Event {
            int type;
            String name;
            String text;
            Map<String, String> attrs;
        }

        private final String xml;
        private int pos;
        private Event pendingEnd;

        Pull(String xml) {
            this.xml = xml;
        }

        Event next() {
            if (pendingEnd != null) {
                Event e = pendingEnd;
                pendingEnd = null;
                return e;
            }
            while (pos < xml.length()) {
                int lt = xml.indexOf('<', pos);
                if (lt < 0) {
                    String rest = xml.substring(pos);
                    pos = xml.length();
                    if (rest.trim().isEmpty()) return null;
                    return textEvent(unescapeEntities(rest));
                }
                if (lt > pos) {
                    String chunk = xml.substring(pos, lt);
                    pos = lt;
                    if (!chunk.trim().isEmpty() || chunk.contains("&")) {
                        return textEvent(unescapeEntities(chunk));
                    }
                    continue;
                }
                // pos is at '<'.
                if (xml.startsWith("<!--", pos)) {
                    int end = xml.indexOf("-->", pos + 4);
                    pos = end < 0 ? xml.length() : end + 3;
                    continue;
                }
                if (xml.startsWith("<![CDATA[", pos)) {
                    int end = xml.indexOf("]]>", pos + 9);
                    String chunk = end < 0
                            ? xml.substring(pos + 9)
                            : xml.substring(pos + 9, end);
                    pos = end < 0 ? xml.length() : end + 3;
                    return textEvent(chunk);
                }
                if (xml.startsWith("<?", pos)) {
                    int end = xml.indexOf("?>", pos + 2);
                    pos = end < 0 ? xml.length() : end + 2;
                    continue;
                }
                if (xml.startsWith("<!", pos)) {
                    // DOCTYPE and friends: skip, never expand.
                    int end = xml.indexOf('>', pos + 2);
                    pos = end < 0 ? xml.length() : end + 1;
                    continue;
                }
                int gt = findTagEnd(pos);
                if (gt < 0) {
                    pos = xml.length();
                    return null;
                }
                String inside = xml.substring(pos + 1, gt);
                pos = gt + 1;
                return tagEvent(inside);
            }
            return null;
        }

        private Event textEvent(String text) {
            Event e = new Event();
            e.type = TEXT;
            e.text = text;
            return e;
        }

        private Event tagEvent(String inside) {
            Event e = new Event();
            String s = inside.trim();
            if (s.startsWith("/")) {
                e.type = END;
                e.name = localName(s.substring(1).trim());
                return e;
            }
            boolean selfClosing = s.endsWith("/");
            if (selfClosing) s = s.substring(0, s.length() - 1).trim();
            int split = firstWhitespace(s);
            String rawName = split < 0 ? s : s.substring(0, split);
            e.type = START;
            e.name = localName(rawName);
            e.attrs = split < 0
                    ? new HashMap<String, String>()
                    : parseAttrs(s.substring(split + 1));
            if (selfClosing) {
                Event end = new Event();
                end.type = END;
                end.name = e.name;
                pendingEnd = end;
            }
            return e;
        }

        private int findTagEnd(int from) {
            char quote = 0;
            for (int i = from + 1; i < xml.length(); i++) {
                char c = xml.charAt(i);
                if (quote != 0) {
                    if (c == quote) quote = 0;
                } else if (c == '"' || c == '\'') {
                    quote = c;
                } else if (c == '>') {
                    return i;
                }
            }
            return -1;
        }

        private static int firstWhitespace(String s) {
            for (int i = 0; i < s.length(); i++) {
                if (Character.isWhitespace(s.charAt(i))) return i;
            }
            return -1;
        }

        private static String localName(String raw) {
            String name = raw.trim();
            int colon = name.indexOf(':');
            if (colon >= 0) name = name.substring(colon + 1);
            int space = firstWhitespace(name);
            if (space >= 0) name = name.substring(0, space);
            return name.toLowerCase(Locale.ROOT);
        }

        private static Map<String, String> parseAttrs(String s) {
            Map<String, String> attrs = new HashMap<>();
            int i = 0;
            while (i < s.length()) {
                while (i < s.length() && Character.isWhitespace(s.charAt(i))) i++;
                if (i >= s.length()) break;
                int eq = s.indexOf('=', i);
                if (eq < 0) break;
                String name = localName(s.substring(i, eq));
                i = eq + 1;
                while (i < s.length() && Character.isWhitespace(s.charAt(i))) i++;
                if (i >= s.length()) break;
                char quote = s.charAt(i);
                String value;
                if (quote == '"' || quote == '\'') {
                    int end = s.indexOf(quote, i + 1);
                    if (end < 0) end = s.length();
                    value = s.substring(i + 1, end);
                    i = Math.min(end + 1, s.length());
                } else {
                    int end = i;
                    while (end < s.length()
                            && !Character.isWhitespace(s.charAt(end))) end++;
                    value = s.substring(i, end);
                    i = end;
                }
                attrs.put(name, unescapeEntities(value));
            }
            return attrs;
        }
    }
}
