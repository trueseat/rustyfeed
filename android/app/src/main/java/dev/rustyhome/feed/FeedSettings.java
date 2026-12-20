package dev.rustyhome.feed;

import android.content.Context;
import android.content.SharedPreferences;

import java.util.List;

/**
 * User settings for the companion, in its own SharedPreferences.
 * The launcher app never reads these; the companion never reads
 * launcher state. Defaults: Reddit r/android + r/polska and the
 * Wykop main feed, refresh at most every 30 minutes (and only
 * when the panel/activity is opened — there is no background
 * polling, no alarm, no service kept alive for fetching).
 */
public final class FeedSettings {
    private static final String PREFS = "feed_settings";
    private static final String KEY_REDDIT_ON = "reddit_enabled";
    private static final String KEY_SUBREDDITS = "subreddits";
    private static final String KEY_WYKOP_ON = "wykop_enabled";
    private static final String KEY_WYKOP_TAGS = "wykop_tags";
    private static final String KEY_INTERVAL_MIN = "refresh_interval_minutes";

    public static final String DEFAULT_SUBREDDITS = "android, polska";
    public static final int DEFAULT_INTERVAL_MINUTES = 30;
    /** Selectable intervals; 0 = manual refresh only. */
    public static final int[] INTERVAL_CHOICES = {0, 15, 30, 60, 180, 360};

    public boolean redditEnabled;
    public String subredditsRaw;
    public boolean wykopEnabled;
    public String wykopTagsRaw;
    public int intervalMinutes;

    private FeedSettings() {}

    public static FeedSettings load(Context context) {
        SharedPreferences prefs =
                context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        FeedSettings s = new FeedSettings();
        s.redditEnabled = prefs.getBoolean(KEY_REDDIT_ON, true);
        s.subredditsRaw = prefs.getString(KEY_SUBREDDITS, DEFAULT_SUBREDDITS);
        s.wykopEnabled = prefs.getBoolean(KEY_WYKOP_ON, true);
        s.wykopTagsRaw = prefs.getString(KEY_WYKOP_TAGS, "");
        s.intervalMinutes = prefs.getInt(KEY_INTERVAL_MIN, DEFAULT_INTERVAL_MINUTES);
        return s;
    }

    public void save(Context context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
                .putBoolean(KEY_REDDIT_ON, redditEnabled)
                .putString(KEY_SUBREDDITS, subredditsRaw)
                .putBoolean(KEY_WYKOP_ON, wykopEnabled)
                .putString(KEY_WYKOP_TAGS, wykopTagsRaw)
                .putInt(KEY_INTERVAL_MIN, intervalMinutes)
                .apply();
    }

    public List<String> subreddits() {
        return FeedSource.parseList(subredditsRaw, true);
    }

    public List<String> wykopTags() {
        return FeedSource.parseList(wykopTagsRaw, false);
    }

    public List<FeedSource> sources() {
        return FeedSource.build(redditEnabled, subreddits(),
                wykopEnabled, wykopTags());
    }

    public boolean hasAnySource() {
        return !sources().isEmpty();
    }

    /** Cache TTL; 0 = manual only (cache never expires on its own). */
    public long ttlMillis() {
        return intervalMinutes <= 0 ? 0 : intervalMinutes * 60_000L;
    }
}
