package dev.rustyhome.feed;

/**
 * One feed entry. Pure Java (no Android imports) so the parser and
 * merge logic can be unit-tested on a desktop JDK; see
 * android/tools/FeedParserTest.java.
 */
public final class FeedItem {
    public final String id;
    public final String title;
    public final String link;
    /** Display source, e.g. "r/android" or "Wykop #technologia". */
    public final String source;
    /** Plain-text summary, HTML already stripped; may be empty. */
    public final String summary;
    /** Epoch millis, or 0 when the feed gave no usable date. */
    public final long publishedMillis;

    public FeedItem(String id, String title, String link, String source,
                    String summary, long publishedMillis) {
        this.id = id == null ? "" : id;
        this.title = title == null ? "" : title;
        this.link = link == null ? "" : link;
        this.source = source == null ? "" : source;
        this.summary = summary == null ? "" : summary;
        this.publishedMillis = publishedMillis;
    }

    @Override
    public String toString() {
        return source + " | " + title + " | " + link;
    }
}
