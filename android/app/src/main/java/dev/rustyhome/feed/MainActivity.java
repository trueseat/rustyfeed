package dev.rustyhome.feed;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;

/**
 * The companion's own launcher entry: the same panel content the
 * overlay shows, full-screen. Useful for checking the feed and
 * reaching Settings without a launcher that supports the -1 panel.
 */
public final class MainActivity extends Activity
        implements FeedPanelView.Host {

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(new FeedPanelView(this, this));
    }

    @Override
    protected void onResume() {
        super.onResume();
        FeedEngine.get(this).refresh(false);
    }

    @Override
    public void onCloseRequest() {
        finish();
    }

    @Override
    public void onOpenSettings() {
        startActivity(new Intent(this, SettingsActivity.class));
    }
}
