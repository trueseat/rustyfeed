package dev.rustyhome.feed;

import android.content.Context;
import android.content.SharedPreferences;

import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * User settings + local read/saved state, own SharedPreferences.
 * Defaults are a ready product: Wykop (mikroblog preferred once
 * API credentials are added, news RSS meanwhile) + Reddit
 * r/android, r/polska, 6 h timeline, All sources ranked
 * mikroblog-first, images off (old-device performance).
 */
public final class FeedSettings {
    private static final String PREFS = "feed_settings";
    private static final String STATE = "feed_state";

    public static final String DEFAULT_SUBREDDITS = "android, polska";
    public static final int DEFAULT_INTERVAL_MINUTES = 30;
    public static final int[] INTERVAL_CHOICES = {0, 15, 30, 60, 180, 360};

    public boolean redditEnabled = true;
    public String subredditsRaw = DEFAULT_SUBREDDITS;
    public boolean wykopEnabled = true;
    public String wykopTagsRaw = "";
    public int intervalMinutes = DEFAULT_INTERVAL_MINUTES;
    /** User's own Wykop developer-panel app credentials. */
    public String wykopAppKey = "";
    public String wykopAppSecret = "";
    public String genericUrlsRaw = "";
    public String muteWordsRaw = "";
    public boolean imagesEnabled = false;
    public int windowHours = FeedRanker.DEFAULT_WINDOW_HOURS;
    public FeedRanker.SourceFilter sourceFilter = FeedRanker.SourceFilter.ALL;
    /** 0 low, 1 normal, 2 high per category. */
    public int weightMikroblog = 2, weightNews = 1, weightReddit = 1, weightCustom = 1;
    public boolean onboarded = false;

    private FeedSettings() {}

    public static FeedSettings load(Context context) {
        SharedPreferences p = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE);
        FeedSettings s = new FeedSettings();
        s.redditEnabled = p.getBoolean("reddit_enabled", true);
        s.subredditsRaw = p.getString("subreddits", DEFAULT_SUBREDDITS);
        s.wykopEnabled = p.getBoolean("wykop_enabled", true);
        s.wykopTagsRaw = p.getString("wykop_tags", "");
        s.intervalMinutes = p.getInt("refresh_interval_minutes", DEFAULT_INTERVAL_MINUTES);
        s.wykopAppKey = p.getString("wykop_app_key", "");
        s.wykopAppSecret = p.getString("wykop_app_secret", "");
        s.genericUrlsRaw = p.getString("generic_urls", "");
        s.muteWordsRaw = p.getString("mute_words", "");
        s.imagesEnabled = p.getBoolean("images_enabled", false);
        s.windowHours = p.getInt("window_hours", FeedRanker.DEFAULT_WINDOW_HOURS);
        try {
            s.sourceFilter = FeedRanker.SourceFilter.valueOf(
                    p.getString("source_filter", "ALL"));
        } catch (Exception e) {
            s.sourceFilter = FeedRanker.SourceFilter.ALL;
        }
        s.weightMikroblog = p.getInt("w_mikroblog", 2);
        s.weightNews = p.getInt("w_news", 1);
        s.weightReddit = p.getInt("w_reddit", 1);
        s.weightCustom = p.getInt("w_custom", 1);
        s.onboarded = p.getBoolean("onboarded", false);
        return s;
    }

    public void save(Context context) {
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit()
                .putBoolean("reddit_enabled", redditEnabled)
                .putString("subreddits", subredditsRaw)
                .putBoolean("wykop_enabled", wykopEnabled)
                .putString("wykop_tags", wykopTagsRaw)
                .putInt("refresh_interval_minutes", intervalMinutes)
                .putString("wykop_app_key", wykopAppKey)
                .putString("wykop_app_secret", wykopAppSecret)
                .putString("generic_urls", genericUrlsRaw)
                .putString("mute_words", muteWordsRaw)
                .putBoolean("images_enabled", imagesEnabled)
                .putInt("window_hours", windowHours)
                .putString("source_filter", sourceFilter.name())
                .putInt("w_mikroblog", weightMikroblog)
                .putInt("w_news", weightNews)
                .putInt("w_reddit", weightReddit)
                .putInt("w_custom", weightCustom)
                .putBoolean("onboarded", onboarded)
                .apply();
    }

    public List<String> subreddits() { return FeedSource.parseList(subredditsRaw, true); }
    public List<String> wykopTags() { return FeedSource.parseList(wykopTagsRaw, false); }
    public List<String> genericUrls() { return FeedSource.parseUrls(genericUrlsRaw); }
    public boolean wykopApiConfigured() {
        return !wykopAppKey.trim().isEmpty() && !wykopAppSecret.trim().isEmpty();
    }

    public List<FeedSource> sources() {
        return FeedSource.build(redditEnabled, subreddits(), wykopEnabled,
                wykopTags(), wykopApiConfigured(), genericUrls());
    }

    public boolean hasAnySource() { return !sources().isEmpty(); }
    public long ttlMillis() { return intervalMinutes <= 0 ? 0 : intervalMinutes * 60_000L; }

    private static double weight(int level, double base) {
        return level <= 0 ? base * 0.6 : level >= 2 ? base * 1.35 : base;
    }

    public FeedRanker.Options rankerOptions(Context context) {
        FeedRanker.Options o = new FeedRanker.Options();
        o.windowHours = windowHours;
        o.filter = sourceFilter;
        o.followedTags = new HashSet<>(wykopTags());
        o.muteWords = FeedSource.parseList(muteWordsRaw.replace(',', ' '), false);
        // parseList drops multi-word mutes; also keep raw lines.
        for (String line : muteWordsRaw.split("[,\\n]")) {
            String w = line.trim().toLowerCase(Locale.ROOT);
            if (!w.isEmpty() && !o.muteWords.contains(w)) o.muteWords.add(w);
        }
        o.readKeys = readKeys(context);
        o.savedKeys = savedKeys(context);
        o.wMikroblog = weight(weightMikroblog, 1.35);
        o.wNews = weight(weightNews, 1.0);
        o.wReddit = weight(weightReddit, 1.05);
        o.wCustom = weight(weightCustom, 1.0);
        return o;
    }

    // ---- local read/saved state (never leaves the device) ----

    private static SharedPreferences state(Context c) {
        return c.getSharedPreferences(STATE, Context.MODE_PRIVATE);
    }
    public static Set<String> readKeys(Context c) {
        return new HashSet<>(state(c).getStringSet("read", new HashSet<String>()));
    }
    public static Set<String> savedKeys(Context c) {
        return new HashSet<>(state(c).getStringSet("saved", new HashSet<String>()));
    }
    public static void markRead(Context c, String key) {
        Set<String> set = readKeys(c);
        set.add(key);
        if (set.size() > 500) set = new HashSet<>(new java.util.ArrayList<>(set).subList(set.size() - 400, set.size()));
        state(c).edit().putStringSet("read", set).apply();
    }
    /** Returns true if now saved. */
    public static boolean toggleSaved(Context c, String key) {
        Set<String> set = savedKeys(c);
        boolean now = !set.contains(key);
        if (now) set.add(key); else set.remove(key);
        state(c).edit().putStringSet("saved", set).apply();
        return now;
    }
}
