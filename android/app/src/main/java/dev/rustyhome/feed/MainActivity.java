package dev.rustyhome.feed;

import android.content.Intent;
import android.os.Bundle;
import android.view.MotionEvent;
import android.view.Surface;

import dev.gpui.mobile.GpuiInputActivity;

/**
 * The companion's own launcher entry: the same GPUI feed panel
 * the overlay shows, full-screen.
 */
public final class MainActivity extends GpuiInputActivity {

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        FeedBridge.setHostActivity(this);
        handleShare(getIntent());
    }

    @Override
    protected void onNewIntent(Intent intent) {
        super.onNewIntent(intent);
        setIntent(intent);
        handleShare(intent);
    }

    /** Agent .rf.json bundle shared as text -> publish gate. */
    private void handleShare(Intent intent) {
        if (intent != null && Intent.ACTION_SEND.equals(intent.getAction())) {
            String text = intent.getStringExtra(Intent.EXTRA_TEXT);
            if (text != null && !text.isEmpty()) {
                FeedBridge.nativeEvent("bundle_import\n" + text);
            }
        }
    }

    @Override
    protected void onResume() {
        super.onResume();
        FeedBridge.nativeEvent("activity_resume");
    }

    @Override
    public void onBackPressed() {
        FeedBridge.nativeEvent("back");
    }

    @Override
    protected void onGpuiSurfaceCreated(Surface surface, float scale) {
        FeedBridge.surfaceCreated(surface, scale, FeedBridge.MODE_MAIN);
    }

    @Override
    protected void onGpuiSurfaceDestroyed() {
        FeedBridge.surfaceDestroyed(FeedBridge.MODE_MAIN);
    }

    @Override
    protected void onGpuiMotion(MotionEvent event) {
        FeedBridge.motion(event);
    }

    @Override
    protected void onGpuiKey(int keyCode, int action, int metaState) {
        FeedBridge.key(keyCode, action, metaState);
    }
}
