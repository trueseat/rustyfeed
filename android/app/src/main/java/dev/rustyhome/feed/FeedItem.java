package dev.rustyhome.feed;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/** One feed entry. Pure Java, host-testable. */
public final class FeedItem {
    public enum Category { MIKROBLOG, NEWS, REDDIT, CUSTOM }

    public final String id;
    public final String title;
    public final String link;
    public final String source;
    public final String summary;
    public final long publishedMillis;
    public final Category category;
    public final String author;
    public final List<String> tags;
    /** Upvotes/score when the source provides it, else 0. */
    public final int score;
    public final String imageUrl;

    public FeedItem(String id, String title, String link, String source,
                    String summary, long publishedMillis) {
        this(id, title, link, source, summary, publishedMillis,
                Category.CUSTOM, "", null, 0, "");
    }

    public FeedItem(String id, String title, String link, String source,
                    String summary, long publishedMillis, Category category,
                    String author, List<String> tags, int score, String imageUrl) {
        this.id = id == null ? "" : id;
        this.title = title == null ? "" : title;
        this.link = link == null ? "" : link;
        this.source = source == null ? "" : source;
        this.summary = summary == null ? "" : summary;
        this.publishedMillis = publishedMillis;
        this.category = category == null ? Category.CUSTOM : category;
        this.author = author == null ? "" : author;
        this.tags = tags == null ? Collections.<String>emptyList()
                : Collections.unmodifiableList(new ArrayList<>(tags));
        this.score = score;
        this.imageUrl = imageUrl == null ? "" : imageUrl;
    }

    public FeedItem withCategory(Category c) {
        return new FeedItem(id, title, link, source, summary, publishedMillis,
                c, author, tags, score, imageUrl);
    }

    /** Stable local key for read/saved state. */
    public String key() {
        String k = FeedSource.normalizeLink(link);
        return k.isEmpty() ? (source + "\n" + title).toLowerCase(java.util.Locale.ROOT) : k;
    }

    @Override public String toString() { return source + " | " + title + " | " + link; }
}
