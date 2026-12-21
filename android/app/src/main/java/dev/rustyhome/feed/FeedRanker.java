package dev.rustyhome.feed;

import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Timeline window + source filter + ranking. Pure Java.
 *
 * Ranking intent (Adam 2026-12-21): mikroblog preferred over
 * news, followed tags prioritized over merely popular topics,
 * everything inside the chosen 1/2/6/12/24 h window. Score =
 * recency decay within the window, category/source weights,
 * followed-tag boost, vote score (log), saved boost, read
 * penalty. Muted words/sources are removed entirely.
 */
public final class FeedRanker {
    public enum SourceFilter { ALL, MIKROBLOG, NEWS, REDDIT, CUSTOM, SAVED }

    public static final int[] WINDOW_HOURS = {1, 2, 6, 12, 24};
    public static final int DEFAULT_WINDOW_HOURS = 6;

    public static final class Options {
        public int windowHours = DEFAULT_WINDOW_HOURS;
        public SourceFilter filter = SourceFilter.ALL;
        public Set<String> followedTags = new HashSet<>();
        public List<String> muteWords = new ArrayList<>();
        public Set<String> mutedSources = new HashSet<>();
        public Set<String> readKeys = new HashSet<>();
        public Set<String> savedKeys = new HashSet<>();
        /** Multipliers per category; defaults prefer mikroblog. */
        public double wMikroblog = 1.35, wNews = 1.0, wReddit = 1.05, wCustom = 1.0;
        public long nowMillis = System.currentTimeMillis();
    }

    private FeedRanker() {}

    public static boolean inWindow(FeedItem item, int windowHours, long now) {
        if (item.publishedMillis <= 0) return false;
        long age = now - item.publishedMillis;
        // Small future tolerance for clock skew / feed rounding.
        return age >= -15 * 60_000L && age <= windowHours * 3_600_000L;
    }

    public static boolean matchesFilter(FeedItem item, Options o) {
        switch (o.filter) {
            case MIKROBLOG: return item.category == FeedItem.Category.MIKROBLOG;
            case NEWS: return item.category == FeedItem.Category.NEWS;
            case REDDIT: return item.category == FeedItem.Category.REDDIT;
            case CUSTOM: return item.category == FeedItem.Category.CUSTOM;
            case SAVED: return o.savedKeys.contains(item.key());
            default: return true;
        }
    }

    public static double score(FeedItem item, Options o) {
        double windowMs = Math.max(1, o.windowHours) * 3_600_000d;
        double age = Math.max(0, o.nowMillis - item.publishedMillis);
        double recency = Math.max(0, 1.0 - age / windowMs); // 1 fresh -> 0 at edge
        double s = 0.25 + 0.75 * recency * recency;
        switch (item.category) {
            case MIKROBLOG: s *= o.wMikroblog; break;
            case NEWS: s *= o.wNews; break;
            case REDDIT: s *= o.wReddit; break;
            default: s *= o.wCustom;
        }
        // Followed tags beat popular-but-unfollowed topics.
        int followed = 0;
        for (String tag : item.tags) {
            if (o.followedTags.contains(tag.toLowerCase(Locale.ROOT))) followed++;
        }
        if (followed > 0) s *= 1.6 + 0.25 * Math.min(3, followed - 1);
        // Source label "#tag" also counts (RSS tag sources).
        String src = item.source.toLowerCase(Locale.ROOT);
        for (String tag : o.followedTags) {
            if (src.contains("#" + tag)) { s *= 1.6; break; }
        }
        if (item.score > 0) s *= 1.0 + Math.min(0.6, Math.log10(1 + item.score) * 0.18);
        if (o.savedKeys.contains(item.key())) s *= 1.4;
        if (o.readKeys.contains(item.key())) s *= 0.55;
        return s;
    }

    private static boolean muted(FeedItem item, Options o) {
        if (o.mutedSources.contains(item.source.toLowerCase(Locale.ROOT))) return true;
        if (o.muteWords.isEmpty()) return false;
        String hay = (item.title + " " + item.summary + " " + item.source)
                .toLowerCase(Locale.ROOT);
        for (String w : o.muteWords) {
            String needle = w.trim().toLowerCase(Locale.ROOT);
            if (!needle.isEmpty() && hay.contains(needle)) return true;
        }
        return false;
    }

    /** Filter + rank. Saved view ignores the time window. */
    public static List<FeedItem> rank(List<FeedItem> items, final Options o) {
        List<FeedItem> out = new ArrayList<>();
        for (FeedItem item : items) {
            if (!matchesFilter(item, o) || muted(item, o)) continue;
            if (o.filter != SourceFilter.SAVED
                    && !inWindow(item, o.windowHours, o.nowMillis)) continue;
            out.add(item);
        }
        Collections.sort(out, new Comparator<FeedItem>() {
            @Override public int compare(FeedItem a, FeedItem b) {
                double sa = score(a, o), sb = score(b, o);
                if (Math.abs(sa - sb) > 1e-9) return sa > sb ? -1 : 1;
                if (a.publishedMillis != b.publishedMillis)
                    return a.publishedMillis > b.publishedMillis ? -1 : 1;
                return a.title.compareToIgnoreCase(b.title);
            }
        });
        if (out.size() > FeedSource.MAX_ITEMS)
            return new ArrayList<>(out.subList(0, FeedSource.MAX_ITEMS));
        return out;
    }
}
