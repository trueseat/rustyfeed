package dev.rustyhome.feed;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;

/**
 * Wykop API v3 response parsing (pure Java). Auth: the user
 * registers their own application in the Wykop developer panel
 * and pastes appkey/secret into Settings; no credentials are
 * bundled (a bundled secret in a public APK would be public).
 * Endpoints used, per doc.wykop.pl openapi.yaml (checked
 * 2026-12-21): POST /api/v3/auth {data:{key,secret}} -> JWT;
 * GET /api/v3/entries?sort=hot|newest&limit=50 (mikroblog);
 * GET /api/v3/tags/{tag}/stream?type=entry&sort=all&limit=50.
 * There is no mikroblog/tag RSS (both 404, verified 2026-12-21).
 */
public final class WykopApi {
    private WykopApi() {}

    public static String authBody(String key, String secret) {
        return "{\"data\":{\"key\":\"" + JsonMini.escape(key)
                + "\",\"secret\":\"" + JsonMini.escape(secret) + "\"}}";
    }

    public static String tokenFromAuth(String json) {
        Map<String, Object> root = JsonMini.asMap(JsonMini.parse(json));
        if (root == null) return "";
        Map<String, Object> data = JsonMini.asMap(root.get("data"));
        return data == null ? "" : JsonMini.asString(data.get("token"));
    }

    public static String errorMessage(String json) {
        Map<String, Object> root = JsonMini.asMap(JsonMini.parse(json));
        if (root == null) return "";
        Map<String, Object> err = JsonMini.asMap(root.get("error"));
        return err == null ? "" : JsonMini.asString(err.get("message"));
    }

    /** Parse entries/tag-stream data[] into mikroblog items. */
    public static List<FeedItem> parseEntries(String json, String sourceLabel,
                                              String fallbackTag)
            throws FeedParser.FeedParseException {
        Map<String, Object> root = JsonMini.asMap(JsonMini.parse(json));
        if (root == null) throw new FeedParser.FeedParseException("bad Wykop JSON");
        List<Object> data = JsonMini.asList(root.get("data"));
        if (data == null) {
            String msg = errorMessage(json);
            throw new FeedParser.FeedParseException(
                    msg.isEmpty() ? "Wykop API returned no data" : msg);
        }
        List<FeedItem> out = new ArrayList<>();
        for (Object o : data) {
            Map<String, Object> e = JsonMini.asMap(o);
            if (e == null) continue;
            // Tag stream mixes links (news) and entries; entry
            // items have content, links have title+slug.
            String content = FeedParser.cleanText(JsonMini.asString(e.get("content")));
            int id = JsonMini.asInt(e.get("id"));
            if (id <= 0) continue;
            boolean isMikroPost = !content.isEmpty() || e.containsKey("content");
            String title, link, summary;
            FeedItem.Category category;
            if (isMikroPost) {
                title = content;
                if (title.length() > 140) title = title.substring(0, 140).trim() + "…";
                if (title.isEmpty()) title = "Wpis na mikroblogu";
                summary = content.length() > 140 ? content : "";
                link = "https://wykop.pl/wpis/" + id;
                category = FeedItem.Category.MIKROBLOG;
            } else {
                title = FeedParser.cleanText(JsonMini.asString(e.get("title")));
                summary = FeedParser.cleanText(JsonMini.asString(e.get("description")));
                String slug = JsonMini.asString(e.get("slug"));
                link = "https://wykop.pl/link/" + id
                        + (slug.isEmpty() ? "" : "/" + slug);
                category = FeedItem.Category.NEWS;
            }
            if (title.isEmpty()) continue;
            if (summary.length() > 500) summary = summary.substring(0, 500).trim() + "…";
            long published = FeedParser.parseDate(firstNonEmpty(
                    JsonMini.asString(e.get("created_at")),
                    JsonMini.asString(e.get("published_at"))));
            // Wykop dates are Europe/Warsaw local "yyyy-MM-dd HH:mm:ss"
            // with no offset; parseDate treats them as device-local,
            // which is right for the target user and close enough
            // for a timeline window elsewhere.
            String author = "";
            Map<String, Object> a = JsonMini.asMap(e.get("author"));
            if (a != null) author = JsonMini.asString(a.get("username"));
            List<String> tags = new ArrayList<>();
            List<Object> rawTags = JsonMini.asList(e.get("tags"));
            if (rawTags != null) for (Object t : rawTags) {
                String tag = JsonMini.asString(t).toLowerCase(Locale.ROOT);
                if (!tag.isEmpty() && !tags.contains(tag)) tags.add(tag);
            }
            if (fallbackTag != null && !fallbackTag.isEmpty()
                    && !tags.contains(fallbackTag)) tags.add(fallbackTag);
            int score = 0;
            Map<String, Object> votes = JsonMini.asMap(e.get("votes"));
            if (votes != null) score = JsonMini.asInt(votes.get("up"))
                    - JsonMini.asInt(votes.get("down"));
            if (score == 0) score = JsonMini.asInt(e.get("votes_count"));
            String image = "";
            Map<String, Object> media = JsonMini.asMap(e.get("media"));
            if (media != null) {
                Map<String, Object> photo = JsonMini.asMap(media.get("photo"));
                if (photo != null) image = JsonMini.asString(photo.get("url"));
            }
            String label = sourceLabel;
            if (isMikroPost && !tags.isEmpty() && sourceLabel.equals("Wykop mikroblog")) {
                label = "Wykop mikroblog #" + tags.get(0);
            }
            out.add(new FeedItem(String.valueOf(id), title, link, label, summary,
                    published, category, author, tags, score,
                    image.startsWith("https://") ? image : ""));
        }
        return out;
    }

    private static String firstNonEmpty(String a, String b) {
        return a != null && !a.trim().isEmpty() ? a : (b == null ? "" : b);
    }
}
