package dev.rustyhome.feed;

import android.content.Intent;
import android.net.Uri;
import android.os.Bundle;
import android.view.MotionEvent;
import android.view.Surface;

import dev.gpui.mobile.GpuiInputActivity;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;

/**
 * Settings screen host: the form itself is GPUI/Rust; this
 * activity only hosts the surface, IME and OPML file pickers.
 */
public final class SettingsActivity extends GpuiInputActivity {

    static final int REQ_IMPORT_OPML = 41;
    static final int REQ_EXPORT_OPML = 42;
    static final int REQ_IMPORT_BUNDLE = 43;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        FeedBridge.setHostActivity(this);
    }

    @Override
    public void onBackPressed() {
        FeedBridge.nativeEvent("back");
    }

    @Override
    protected void onGpuiSurfaceCreated(Surface surface, float scale) {
        FeedBridge.surfaceCreated(surface, scale, FeedBridge.MODE_SETTINGS);
    }

    @Override
    protected void onGpuiSurfaceDestroyed() {
        FeedBridge.surfaceDestroyed(FeedBridge.MODE_SETTINGS);
    }

    @Override
    protected void onGpuiMotion(MotionEvent event) {
        FeedBridge.motion(event);
    }

    @Override
    protected void onGpuiKey(int keyCode, int action, int metaState) {
        FeedBridge.key(keyCode, action, metaState);
    }

    @Override
    protected void onActivityResult(int requestCode, int resultCode, Intent data) {
        super.onActivityResult(requestCode, resultCode, data);
        if (resultCode != RESULT_OK || data == null || data.getData() == null) return;
        Uri uri = data.getData();
        try {
            if (requestCode == REQ_IMPORT_OPML || requestCode == REQ_IMPORT_BUNDLE) {
                InputStream in = getContentResolver().openInputStream(uri);
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                byte[] buf = new byte[8192];
                int n;
                while (in != null && (n = in.read(buf)) >= 0) {
                    out.write(buf, 0, n);
                    if (out.size() > 2 * 1024 * 1024) break;
                }
                if (in != null) in.close();
                FeedBridge.nativeEvent((requestCode == REQ_IMPORT_BUNDLE
                        ? "bundle_import\n" : "opml_import\n")
                        + new String(out.toByteArray(), StandardCharsets.UTF_8));
            } else if (requestCode == REQ_EXPORT_OPML) {
                String content = FeedBridge.takePendingExportOpml();
                OutputStream out = getContentResolver().openOutputStream(uri);
                if (out != null && content != null) {
                    out.write(content.getBytes(StandardCharsets.UTF_8));
                    out.close();
                    FeedBridge.nativeEvent("opml_exported");
                }
            }
        } catch (Exception e) {
            FeedBridge.nativeEvent("opml_error\n" + e.getMessage());
        }
    }
}
