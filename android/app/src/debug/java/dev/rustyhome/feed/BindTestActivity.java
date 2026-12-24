package dev.rustyhome.feed;

import android.app.Activity;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.ServiceConnection;
import android.net.Uri;
import android.os.Bundle;
import android.os.IBinder;
import android.os.Process;
import android.util.Log;
import android.view.WindowManager;
import android.widget.TextView;

import com.google.android.libraries.launcherclient.ILauncherOverlay;
import com.google.android.libraries.launcherclient.ILauncherOverlayCallback;

/**
 * Debug-only overlay bind harness (emulator CI): binds
 * FeedOverlayService exactly like rustyhome does (explicit
 * component, WINDOW_OVERLAY action, app://package:uid data),
 * attaches with this activity's window token and opens the
 * panel. Stages are logged with tag BINDTEST so CI can assert
 * connected/attached/open instead of guessing. Never in release.
 */
public final class BindTestActivity extends Activity {
    private TextView label;

    private final ILauncherOverlayCallback callback =
            new ILauncherOverlayCallback.Stub() {
                @Override public void overlayScrollChanged(float progress) {
                    Log.i("BINDTEST", "progress " + progress);
                }
                @Override public void overlayStatusChanged(int status) {
                    Log.i("BINDTEST", "status " + status);
                    if (status == 1) Log.i("BINDTEST", "PANEL_OPEN");
                }
            };

    private final ServiceConnection connection = new ServiceConnection() {
        @Override public void onServiceConnected(ComponentName name, IBinder service) {
            Log.i("BINDTEST", "CONNECTED");
            try {
                ILauncherOverlay overlay = ILauncherOverlay.Stub.asInterface(service);
                WindowManager.LayoutParams lp = new WindowManager.LayoutParams();
                lp.copyFrom(getWindow().getAttributes());
                Bundle bundle = new Bundle();
                bundle.putParcelable("layout_params", lp);
                overlay.windowAttached2(bundle, callback);
                overlay.setActivityState(1);
                Log.i("BINDTEST", "ATTACHED hasContent=" + overlay.hasOverlayContent());
                overlay.openOverlay(0);
                Log.i("BINDTEST", "OPEN_SENT");
            } catch (Exception e) {
                Log.e("BINDTEST", "attach/open failed", e);
            }
        }
        @Override public void onServiceDisconnected(ComponentName name) {
            Log.e("BINDTEST", "DISCONNECTED");
        }
        @Override public void onBindingDied(ComponentName name) {
            Log.e("BINDTEST", "BINDING_DIED");
        }
        @Override public void onNullBinding(ComponentName name) {
            Log.e("BINDTEST", "NULL_BINDING");
        }
    };

    @Override protected void onCreate(Bundle state) {
        super.onCreate(state);
        label = new TextView(this);
        label.setText("bind test");
        setContentView(label);
        Intent intent = new Intent("com.android.launcher3.WINDOW_OVERLAY");
        intent.setComponent(new ComponentName(this, FeedOverlayService.class));
        intent.setData(Uri.parse("app://" + getPackageName() + ":" + Process.myUid() + "?v=7&cv=9"));
        boolean ok = bindService(intent, connection, Context.BIND_AUTO_CREATE);
        Log.i("BINDTEST", "bindService returned " + ok);
    }
}
