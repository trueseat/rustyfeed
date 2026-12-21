package dev.rustyhome.feed;

import android.content.ActivityNotFoundException;
import android.content.Context;
import android.content.Intent;
import android.graphics.Color;
import android.graphics.Typeface;
import android.net.Uri;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.BaseAdapter;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.HorizontalScrollView;
import android.widget.ImageView;
import android.widget.ListView;
import android.widget.TextView;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.util.LruCache;
import android.view.MotionEvent;
import java.io.InputStream;
import java.net.HttpURLConnection;
import java.net.URI;
import java.util.Set;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

import java.util.ArrayList;
import java.util.List;

/**
 * The -1 panel content, also reused full-screen by the companion's
 * own activity. Programmatic views only (no AndroidX, no layout
 * inflation cost), dark and readable, text-only rows: no images
 * are fetched at all in this version, which keeps old devices
 * fast and the network footprint to the feed XML itself.
 */
public final class FeedPanelView extends LinearLayout
        implements FeedEngine.Listener {

    public interface Host {
        void onOpenSettings();
        /** Swipe-left-to-close on the panel (not on chip rows). */
        void onCloseRequest();
    }

    static final int COLOR_BG = Color.rgb(0x12, 0x12, 0x12);
    static final int COLOR_CARD = Color.rgb(0x1e, 0x1e, 0x1e);
    static final int COLOR_TEXT = Color.rgb(0xec, 0xec, 0xec);
    static final int COLOR_MUTED = Color.rgb(0xa8, 0xa8, 0xa8);
    static final int COLOR_ACCENT = Color.rgb(0x4f, 0xc3, 0xd9);
    static final int COLOR_ERROR = Color.rgb(0xff, 0xb3, 0x8a);

    private final Host host;
    private final TextView statusView;
    private final TextView emptyView;
    private final Button refreshButton;
    private final ItemAdapter adapter;
    private FeedEngine.Result lastResult;
    private boolean refreshing;
    private FeedSettings settings;
    private final java.util.List<Button> windowChips = new ArrayList<>();
    private final java.util.List<Button> sourceChips = new ArrayList<>();
    private ListView listView;
    private View windowChipRow;
    private View sourceChipRow;
    private float pullStartY = -1;
    private static final ExecutorService IMAGE_POOL = Executors.newFixedThreadPool(2);
    private static final LruCache<String, Bitmap> IMAGE_CACHE =
            new LruCache<String, Bitmap>(4 * 1024 * 1024) {
                @Override protected int sizeOf(String k, Bitmap v) {
                    return v.getByteCount();
                }
            };

    public FeedPanelView(Context context, Host host) {
        super(context);
        this.host = host;
        setOrientation(VERTICAL);
        setBackgroundColor(COLOR_BG);
        int pad = dp(16);
        setPadding(pad, dp(20), pad, pad);

        LinearLayout header = new LinearLayout(context);
        header.setOrientation(HORIZONTAL);
        header.setGravity(Gravity.CENTER_VERTICAL);

        TextView title = new TextView(context);
        title.setText("rustyhome Feed");
        title.setTextColor(COLOR_TEXT);
        title.setTextSize(20);
        title.setTypeface(Typeface.DEFAULT_BOLD);
        header.addView(title, new LayoutParams(
                0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        refreshButton = new Button(context);
        refreshButton.setText("Refresh");
        refreshButton.setOnClickListener(new OnClickListener() {
            @Override
            public void onClick(View v) {
                FeedEngine.get(getContext()).refresh(true);
            }
        });
        header.addView(refreshButton);

        Button settingsButton = new Button(context);
        settingsButton.setText("Settings");
        settingsButton.setOnClickListener(new OnClickListener() {
            @Override
            public void onClick(View v) {
                if (FeedPanelView.this.host != null) {
                    FeedPanelView.this.host.onOpenSettings();
                }
            }
        });
        header.addView(settingsButton);
        addView(header);
        settings = FeedSettings.load(context);
        windowChipRow = chipRow(true);
        addView(windowChipRow);
        sourceChipRow = chipRow(false);
        addView(sourceChipRow);

        statusView = new TextView(context);
        statusView.setTextColor(COLOR_MUTED);
        statusView.setTextSize(13);
        statusView.setPadding(0, dp(6), 0, dp(10));
        addView(statusView);

        FrameLayout body = new FrameLayout(context);
        ListView list = new ListView(context);
        listView = list;
        // Pull-to-refresh at the top of the list (no AndroidX).
        list.setOnTouchListener(new OnTouchListener() {
            @Override public boolean onTouch(View v, MotionEvent e) {
                if (listView.getFirstVisiblePosition() == 0
                        && (listView.getChildCount() == 0
                            || listView.getChildAt(0).getTop() >= 0)) {
                    if (e.getAction() == MotionEvent.ACTION_DOWN) pullStartY = e.getY();
                    if (e.getAction() == MotionEvent.ACTION_UP && pullStartY >= 0) {
                        if (e.getY() - pullStartY > dp(90) && !refreshing) {
                            FeedEngine.get(getContext()).refresh(true);
                        }
                        pullStartY = -1;
                    }
                } else pullStartY = -1;
                return false;
            }
        });
        list.setDivider(null);
        list.setDividerHeight(dp(8));
        adapter = new ItemAdapter(context);
        list.setAdapter(adapter);
        body.addView(list, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));

        emptyView = new TextView(context);
        emptyView.setTextColor(COLOR_MUTED);
        emptyView.setTextSize(15);
        emptyView.setGravity(Gravity.CENTER);
        emptyView.setPadding(dp(24), dp(24), dp(24), dp(24));
        emptyView.setVisibility(GONE);
        // Never let the empty-state overlay eat list touches.
        emptyView.setClickable(false);
        emptyView.setFocusable(false);
        body.addView(emptyView, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));

        addView(body, new LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        updateStatus();
    }

    private float closeSwipeStartX = -1;
    private float closeSwipeStartY = -1;
    private boolean closeSwipeArmed;

    /**
     * Horizontal swipe-left closes the -1 panel (the reverse of
     * the opening swipe). Vertical movement is left entirely to
     * the ListView, and swipes starting on the chip rows are
     * left to their HorizontalScrollViews. Interception only
     * happens once the gesture is clearly horizontal, so list
     * scrolling and chip scrolling are unaffected.
     */
    @Override
    public boolean onInterceptTouchEvent(MotionEvent e) {
        switch (e.getActionMasked()) {
            case MotionEvent.ACTION_DOWN:
                closeSwipeStartX = e.getX();
                closeSwipeStartY = e.getY();
                closeSwipeArmed = !isInChipRows(e.getY());
                break;
            case MotionEvent.ACTION_MOVE:
                if (closeSwipeArmed && closeSwipeStartX >= 0) {
                    float dx = e.getX() - closeSwipeStartX;
                    float dy = e.getY() - closeSwipeStartY;
                    if (dx < -dp(24) && Math.abs(dx) > Math.abs(dy) * 1.5f) {
                        return true;
                    }
                }
                break;
            case MotionEvent.ACTION_UP:
            case MotionEvent.ACTION_CANCEL:
                closeSwipeArmed = false;
                closeSwipeStartX = -1;
                break;
            default:
                break;
        }
        return super.onInterceptTouchEvent(e);
    }

    @Override
    public boolean onTouchEvent(MotionEvent e) {
        if (closeSwipeArmed && closeSwipeStartX >= 0) {
            float dx = e.getX() - closeSwipeStartX;
            if (e.getActionMasked() == MotionEvent.ACTION_UP
                    && dx < -dp(72)) {
                closeSwipeArmed = false;
                closeSwipeStartX = -1;
                if (host != null) host.onCloseRequest();
                return true;
            }
            if (e.getActionMasked() == MotionEvent.ACTION_UP
                    || e.getActionMasked() == MotionEvent.ACTION_CANCEL) {
                closeSwipeArmed = false;
                closeSwipeStartX = -1;
            }
            return true;
        }
        return super.onTouchEvent(e);
    }

    private boolean isInChipRows(float y) {
        return (windowChipRow != null
                    && y >= windowChipRow.getTop() && y < windowChipRow.getBottom())
                || (sourceChipRow != null
                    && y >= sourceChipRow.getTop() && y < sourceChipRow.getBottom());
    }

    @Override
    protected void onAttachedToWindow() {
        super.onAttachedToWindow();
        FeedEngine.get(getContext()).addListener(this);
    }

    @Override
    protected void onDetachedFromWindow() {
        FeedEngine.get(getContext()).removeListener(this);
        super.onDetachedFromWindow();
    }

    @Override
    public void onFeedResult(FeedEngine.Result result) {
        lastResult = result;
        applyRanking();
        updateStatus();
    }

    private void applyRanking() {
        if (lastResult == null) return;
        settings = FeedSettings.load(getContext());
        adapter.setItems(FeedRanker.rank(lastResult.items,
                settings.rankerOptions(getContext())));
        refreshChips();
    }

    private HorizontalScrollView chipRow(final boolean windowRow) {
        HorizontalScrollView scroll = new HorizontalScrollView(getContext());
        scroll.setHorizontalScrollBarEnabled(false);
        LinearLayout row = new LinearLayout(getContext());
        row.setOrientation(HORIZONTAL);
        row.setPadding(0, dp(8), 0, 0);
        if (windowRow) {
            for (final int hours : FeedRanker.WINDOW_HOURS) {
                Button chip = chip(hours + "h", "Timeline " + hours + " hours");
                chip.setOnClickListener(new OnClickListener() {
                    @Override public void onClick(View v) {
                        settings.windowHours = hours;
                        settings.save(getContext());
                        applyRanking(); updateStatus();
                    }
                });
                windowChips.add(chip);
                row.addView(chip);
            }
        } else {
            final String[] labels = {"All", "Mikroblog", "News", "Reddit", "Custom", "Saved"};
            final FeedRanker.SourceFilter[] filters = FeedRanker.SourceFilter.values();
            for (int i = 0; i < labels.length; i++) {
                final FeedRanker.SourceFilter filter = filters[i];
                Button chip = chip(labels[i], "Source " + labels[i]);
                chip.setOnClickListener(new OnClickListener() {
                    @Override public void onClick(View v) {
                        settings.sourceFilter = filter;
                        settings.save(getContext());
                        applyRanking(); updateStatus();
                    }
                });
                sourceChips.add(chip);
                row.addView(chip);
            }
        }
        scroll.addView(row);
        return scroll;
    }

    private Button chip(String text, String description) {
        Button chip = new Button(getContext());
        chip.setText(text);
        chip.setContentDescription(description);
        chip.setTextSize(13);
        chip.setMinHeight(dp(40));
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.rightMargin = dp(8);
        chip.setLayoutParams(lp);
        return chip;
    }

    private void refreshChips() {
        for (int i = 0; i < windowChips.size(); i++) {
            boolean selected = FeedRanker.WINDOW_HOURS[i] == settings.windowHours;
            windowChips.get(i).setTextColor(selected ? COLOR_BG : COLOR_TEXT);
            windowChips.get(i).setBackgroundColor(selected ? COLOR_ACCENT : COLOR_CARD);
        }
        for (int i = 0; i < sourceChips.size(); i++) {
            boolean selected = FeedRanker.SourceFilter.values()[i] == settings.sourceFilter;
            sourceChips.get(i).setTextColor(selected ? COLOR_BG : COLOR_TEXT);
            sourceChips.get(i).setBackgroundColor(selected ? COLOR_ACCENT : COLOR_CARD);
        }
    }

    @Override
    public void onFeedRefreshing(boolean value) {
        refreshing = value;
        refreshButton.setEnabled(!value);
        refreshButton.setText(value ? "Refreshing…" : "Refresh");
        updateStatus();
    }

    private void updateStatus() {
        FeedEngine.Result result = lastResult;
        if (result == null) {
            statusView.setText(refreshing ? "Loading…" : "Not loaded yet");
            showEmpty(refreshing ? "" : "Pull the panel open or tap Refresh.");
            return;
        }
        StringBuilder status = new StringBuilder();
        if (refreshing) status.append("Refreshing…  ");
        if (result.lastFetchedAtMillis > 0) {
            status.append("Updated ").append(relativeTime(result.lastFetchedAtMillis));
            if (result.anyStale) status.append(" (offline copy)");
            status.append("  ");
        }
        for (String error : result.errors) {
            if (status.length() > 0) status.append("\n");
            status.append(error);
        }
        statusView.setTextColor(result.errors.isEmpty() ? COLOR_MUTED : COLOR_ERROR);
        if (settings.wykopEnabled && !settings.wykopApiConfigured()) {
            if (status.length() > 0) status.append("\n");
            status.append("Mikroblog needs your Wykop API key/secret "
                    + "(Settings) — news RSS works without it.");
        }
        statusView.setText(status.toString().trim());

        if (adapter.getCount() == 0) {
            if (result.noSources) {
                showEmpty("No sources enabled.\nOpen Settings to turn on "
                        + "Reddit and/or Wykop.");
            } else if (!result.errors.isEmpty()) {
                showEmpty("Could not load the feed and no offline copy "
                        + "is cached yet.\nCheck the connection and tap Refresh.");
            } else if (!result.items.isEmpty()) {
                showEmpty("Nothing in the last " + settings.windowHours
                        + "h for this source.\nTry a longer timeline or All.");
            } else {
                showEmpty("No items yet.\nTap Refresh to load the feed.");
            }
        } else {
            emptyView.setVisibility(GONE);
        // Never let the empty-state overlay eat list touches.
        emptyView.setClickable(false);
        emptyView.setFocusable(false);
        }
    }

    private void showEmpty(String text) {
        if (text.isEmpty()) {
            emptyView.setVisibility(GONE);
        // Never let the empty-state overlay eat list touches.
        emptyView.setClickable(false);
        emptyView.setFocusable(false);
            return;
        }
        emptyView.setText(text);
        emptyView.setVisibility(VISIBLE);
    }

    private void openItem(FeedItem item) {
        FeedSettings.markRead(getContext(), item.key());
        try {
            Intent intent = new Intent(Intent.ACTION_VIEW, Uri.parse(item.link));
            intent.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
            getContext().startActivity(intent);
        } catch (ActivityNotFoundException e) {
            statusView.setTextColor(COLOR_ERROR);
            statusView.setText("No browser found to open this link.");
        }
    }

    static String relativeTime(long thenMillis) {
        long diff = System.currentTimeMillis() - thenMillis;
        if (diff < 60_000) return "just now";
        long minutes = diff / 60_000;
        if (minutes < 60) return minutes + " min ago";
        long hours = minutes / 60;
        if (hours < 24) return hours + (hours == 1 ? " hour ago" : " hours ago");
        long days = hours / 24;
        return days + (days == 1 ? " day ago" : " days ago");
    }

    private int dp(int value) {
        return Math.round(value * getResources().getDisplayMetrics().density);
    }

    private final class ItemAdapter extends BaseAdapter {
        private final Context context;
        private List<FeedItem> items = new ArrayList<>();

        ItemAdapter(Context context) {
            this.context = context;
        }

        void setItems(List<FeedItem> newItems) {
            items = newItems == null ? new ArrayList<FeedItem>() : newItems;
            notifyDataSetChanged();
        }

        @Override
        public int getCount() {
            return items.size();
        }

        @Override
        public FeedItem getItem(int position) {
            return items.get(position);
        }

        @Override
        public long getItemId(int position) {
            return position;
        }

        @Override
        public View getView(int position, View convertView, ViewGroup parent) {
            Row row;
            if (convertView instanceof LinearLayout
                    && convertView.getTag() instanceof Row) {
                row = (Row) convertView.getTag();
            } else {
                row = new Row(context);
                row.root.setTag(row);
            }
            final FeedItem item = items.get(position);
            Set<String> saved = FeedSettings.savedKeys(context);
            Set<String> read = FeedSettings.readKeys(context);
            boolean isSaved = saved.contains(item.key());
            row.title.setText((isSaved ? "★ " : "") + item.title);
            row.title.setTextColor(read.contains(item.key()) ? COLOR_MUTED : COLOR_TEXT);
            StringBuilder meta = new StringBuilder(item.source);
            if (!item.author.isEmpty()) meta.append("  ·  @").append(item.author);
            if (item.score != 0) meta.append("  ·  ").append(item.score > 0 ? "+" : "").append(item.score);
            for (String tag : item.tags) {
                if (!meta.toString().contains("#" + tag)) meta.append("  #").append(tag);
            }
            if (item.publishedMillis > 0) {
                if (meta.length() > 0) meta.append("  ·  ");
                meta.append(relativeTime(item.publishedMillis));
            }
            row.meta.setText(meta.toString());
            if (item.summary.isEmpty()) {
                row.summary.setVisibility(GONE);
            } else {
                row.summary.setVisibility(VISIBLE);
                row.summary.setText(item.summary);
            }
            row.root.setOnClickListener(new OnClickListener() {
                @Override
                public void onClick(View v) {
                    openItem(item);
                }
            });
            row.root.setOnLongClickListener(new OnLongClickListener() {
                @Override public boolean onLongClick(View v) {
                    boolean nowSaved = FeedSettings.toggleSaved(context, item.key());
                    statusView.setText(nowSaved ? "Saved" : "Removed from saved");
                    applyRanking();
                    return true;
                }
            });
            row.root.setContentDescription(item.title + ", " + meta
                    + ". Tap opens, long press saves.");
            loadImage(row, item);
            return row.root;
        }
    }

    private final class Row {
        final LinearLayout root;
        final TextView title;
        final TextView meta;
        final TextView summary;
        final ImageView image;

        Row(Context context) {
            root = new LinearLayout(context);
            root.setOrientation(VERTICAL);
            root.setBackgroundColor(COLOR_CARD);
            int pad = dp(14);
            root.setPadding(pad, dp(12), pad, dp(12));

            title = new TextView(context);
            title.setTextColor(COLOR_TEXT);
            title.setTextSize(16);
            title.setTypeface(Typeface.DEFAULT_BOLD);
            title.setMaxLines(3);
            title.setEllipsize(TextUtils.TruncateAt.END);
            root.addView(title);

            meta = new TextView(context);
            meta.setTextColor(COLOR_ACCENT);
            meta.setTextSize(12);
            meta.setPadding(0, dp(4), 0, 0);
            root.addView(meta);

            summary = new TextView(context);
            summary.setTextColor(COLOR_MUTED);
            summary.setTextSize(13);
            summary.setMaxLines(2);
            summary.setEllipsize(TextUtils.TruncateAt.END);
            summary.setPadding(0, dp(4), 0, 0);
            root.addView(summary);
            image = new ImageView(context);
            image.setAdjustViewBounds(true);
            image.setMaxHeight(dp(180));
            image.setVisibility(GONE);
            image.setContentDescription("Feed image");
            root.addView(image);
        }
    }

    private void loadImage(final Row row, final FeedItem item) {
        if (!settings.imagesEnabled || item.imageUrl.isEmpty()) {
            row.image.setVisibility(GONE);
            row.image.setTag(null);
            return;
        }
        Bitmap cached = IMAGE_CACHE.get(item.imageUrl);
        if (cached != null) {
            row.image.setImageBitmap(cached);
            row.image.setVisibility(VISIBLE);
            return;
        }
        row.image.setVisibility(GONE);
        row.image.setTag(item.imageUrl);
        IMAGE_POOL.execute(new Runnable() {
            @Override public void run() {
                HttpURLConnection conn = null;
                try {
                    conn = (HttpURLConnection) URI.create(item.imageUrl).toURL().openConnection();
                    conn.setConnectTimeout(8000);
                    conn.setReadTimeout(10000);
                    conn.setRequestProperty("User-Agent", FeedFetcher.USER_AGENT);
                    if (conn.getResponseCode() < 200 || conn.getResponseCode() >= 300) return;
                    InputStream in = conn.getInputStream();
                    BitmapFactory.Options opts = new BitmapFactory.Options();
                    opts.inSampleSize = 2;
                    final Bitmap bmp = BitmapFactory.decodeStream(in, null, opts);
                    if (bmp == null) return;
                    IMAGE_CACHE.put(item.imageUrl, bmp);
                    row.image.post(new Runnable() {
                        @Override public void run() {
                            if (item.imageUrl.equals(row.image.getTag())) {
                                row.image.setImageBitmap(bmp);
                                row.image.setVisibility(VISIBLE);
                            }
                        }
                    });
                } catch (Exception ignored) {
                    // Images are optional decoration.
                } finally {
                    if (conn != null) conn.disconnect();
                }
            }
        });
    }
}
