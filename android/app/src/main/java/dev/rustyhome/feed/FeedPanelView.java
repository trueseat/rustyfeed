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
import android.widget.ListView;
import android.widget.TextView;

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

        statusView = new TextView(context);
        statusView.setTextColor(COLOR_MUTED);
        statusView.setTextSize(13);
        statusView.setPadding(0, dp(6), 0, dp(10));
        addView(statusView);

        FrameLayout body = new FrameLayout(context);
        ListView list = new ListView(context);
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
        body.addView(emptyView, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT));

        addView(body, new LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f));
        updateStatus();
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
        adapter.setItems(result.items);
        updateStatus();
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
        statusView.setText(status.toString().trim());

        if (result.items.isEmpty()) {
            if (result.noSources) {
                showEmpty("No sources enabled.\nOpen Settings to turn on "
                        + "Reddit and/or Wykop.");
            } else if (!result.errors.isEmpty()) {
                showEmpty("Could not load the feed and no offline copy "
                        + "is cached yet.\nCheck the connection and tap Refresh.");
            } else {
                showEmpty("No items yet.\nTap Refresh to load the feed.");
            }
        } else {
            emptyView.setVisibility(GONE);
        }
    }

    private void showEmpty(String text) {
        if (text.isEmpty()) {
            emptyView.setVisibility(GONE);
            return;
        }
        emptyView.setText(text);
        emptyView.setVisibility(VISIBLE);
    }

    private void openItem(FeedItem item) {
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
            row.title.setText(item.title);
            StringBuilder meta = new StringBuilder(item.source);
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
            return row.root;
        }
    }

    private final class Row {
        final LinearLayout root;
        final TextView title;
        final TextView meta;
        final TextView summary;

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
        }
    }
}
