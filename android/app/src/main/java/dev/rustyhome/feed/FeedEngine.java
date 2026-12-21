package dev.rustyhome.feed;

import android.content.Context;
import android.os.Handler;
import android.os.Looper;

import java.io.File;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Process-wide feed state shared by the overlay panel and the
 * companion's own activity. One single-thread executor: sources
 * are fetched sequentially with a pause between network requests
 * (politeness + Reddit's unauthenticated rate limit), never in
 * parallel. Refresh is only ever triggered by the panel opening,
 * the activity resuming, or the user tapping Refresh — nothing
 * polls in the background.
 */
public final class FeedEngine {

    public static final class Result {
        public final List<FeedItem> items;
        /** Per-source errors, already human-readable. */
        public final List<String> errors;
        public final boolean anyFromCache;
        public final boolean anyStale;
        public final boolean noSources;
        /** Newest network fetch time among served copies, or 0. */
        public final long lastFetchedAtMillis;

        Result(List<FeedItem> items, List<String> errors, boolean anyFromCache,
               boolean anyStale, boolean noSources, long lastFetchedAtMillis) {
            this.items = items;
            this.errors = errors;
            this.anyFromCache = anyFromCache;
            this.anyStale = anyStale;
            this.noSources = noSources;
            this.lastFetchedAtMillis = lastFetchedAtMillis;
        }

        static Result empty(boolean noSources) {
            return new Result(new ArrayList<FeedItem>(), new ArrayList<String>(),
                    false, false, noSources, 0);
        }
    }

    public interface Listener {
        void onFeedResult(Result result);
        void onFeedRefreshing(boolean refreshing);
    }

    private static FeedEngine instance;

    public static synchronized FeedEngine get(Context context) {
        if (instance == null) {
            instance = new FeedEngine(context.getApplicationContext());
        }
        return instance;
    }

    private final Context appContext;
    private final FeedFetcher fetcher;
    private final ExecutorService executor = Executors.newSingleThreadExecutor();
    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final List<Listener> listeners = new CopyOnWriteArrayList<>();
    private volatile Result lastResult;
    private volatile boolean refreshing;

    private FeedEngine(Context appContext) {
        this.appContext = appContext;
        File cacheDir = new File(appContext.getFilesDir(), "feed-cache");
        this.fetcher = new FeedFetcher(cacheDir);
    }

    public void addListener(Listener listener) {
        if (!listeners.contains(listener)) listeners.add(listener);
        Result result = lastResult;
        if (result != null) listener.onFeedResult(result);
        listener.onFeedRefreshing(refreshing);
    }

    public void removeListener(Listener listener) {
        listeners.remove(listener);
    }

    public Result lastResult() {
        return lastResult;
    }

    public boolean isRefreshing() {
        return refreshing;
    }

    /**
     * Show whatever is cached immediately, then fetch in the
     * background honoring TTL (or forced). Safe to call on every
     * panel open: fresh cache means no network.
     */
    public void refresh(final boolean force) {
        final FeedSettings settings = FeedSettings.load(appContext);
        fetcher.setWykopCredentials(settings.wykopAppKey.trim(), settings.wykopAppSecret.trim());
        final List<FeedSource> sources = settings.sources();
        if (sources.isEmpty()) {
            deliver(Result.empty(true));
            return;
        }
        executor.execute(new Runnable() {
            @Override
            public void run() {
                // Instant cached snapshot first (offline-first UI).
                Result snapshot = collect(sources, true, settings);
                if (snapshot != null && !snapshot.items.isEmpty()) {
                    deliver(snapshot);
                }
                setRefreshing(true);
                try {
                    Result result = collect(sources, false, settings, force);
                    deliver(result);
                } finally {
                    setRefreshing(false);
                }
            }
        });
    }

    private Result collect(List<FeedSource> sources, boolean cacheOnly,
                           FeedSettings settings) {
        return collect(sources, cacheOnly, settings, false);
    }

    private Result collect(List<FeedSource> sources, boolean cacheOnly,
                           FeedSettings settings, boolean force) {
        List<FeedItem> all = new ArrayList<>();
        List<String> errors = new ArrayList<>();
        boolean anyFromCache = false;
        boolean anyStale = false;
        long lastFetched = 0;
        boolean previousDidNetwork = false;
        for (FeedSource source : sources) {
            FeedFetcher.SourceResult r;
            if (cacheOnly) {
                r = fetcher.cachedOnly(source);
                if (r == null) continue;
            } else {
                if (previousDidNetwork) {
                    try {
                        Thread.sleep(1500);
                    } catch (InterruptedException e) {
                        Thread.currentThread().interrupt();
                        break;
                    }
                }
                r = fetcher.fetch(source, settings.ttlMillis(), force);
                previousDidNetwork = r.didNetwork;
            }
            all.addAll(r.items);
            if (r.error != null) errors.add(r.error);
            anyFromCache |= r.fromCache;
            anyStale |= r.stale;
            lastFetched = Math.max(lastFetched, r.fetchedAtMillis);
        }
        if (cacheOnly && all.isEmpty()) return null;
        return new Result(FeedSource.merge(all), errors, anyFromCache,
                anyStale, false, lastFetched);
    }

    private void deliver(final Result result) {
        lastResult = result;
        mainHandler.post(new Runnable() {
            @Override
            public void run() {
                for (Listener listener : listeners) {
                    listener.onFeedResult(result);
                }
            }
        });
    }

    private void setRefreshing(final boolean value) {
        refreshing = value;
        mainHandler.post(new Runnable() {
            @Override
            public void run() {
                for (Listener listener : listeners) {
                    listener.onFeedRefreshing(value);
                }
            }
        });
    }
}
