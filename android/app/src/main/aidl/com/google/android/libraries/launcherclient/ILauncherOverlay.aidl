package com.google.android.libraries.launcherclient;

import android.os.Bundle;
import android.view.WindowManager.LayoutParams;
import com.google.android.libraries.launcherclient.ILauncherOverlayCallback;

/*
 * The launcher -1 panel ("overlay") contract, as used by
 * Launcher3-derived launchers and feed providers (Lawnfeed et al).
 *
 * METHOD ORDER IS THE WIRE PROTOCOL: AIDL transaction codes are
 * assigned by position, so reordering or inserting a method in
 * the middle silently changes what every later call means on the
 * other side. The order below matches the established interface
 * (startScroll=1 ... startSearch=17); redraw is appended at 18,
 * where newer clients expect it, which cannot disturb 1-17.
 * Never reorder this file.
 *
 * Handshake: the launcher binds an intent with action
 * com.android.launcher3.WINDOW_OVERLAY and data
 * app://<launcher-package>:<launcher-uid> (optionally ?v=&cv=),
 * after reading the service.api.version meta-data on the service.
 * Version gates used by clients: >=3 windowAttached2 instead of
 * windowAttached, >=4 setActivityState, >=7 redraw. This
 * companion declares 4 and implements every method, so any of
 * those paths works.
 */
interface ILauncherOverlay {
    oneway void startScroll();
    oneway void onScroll(in float progress);
    oneway void endScroll();
    oneway void windowAttached(in LayoutParams lp, in ILauncherOverlayCallback cb, in int flags);
    oneway void windowDetached(in boolean isChangingConfigurations);
    oneway void closeOverlay(in int flags);
    oneway void onPause();
    oneway void onResume();
    oneway void openOverlay(in int flags);
    oneway void requestVoiceDetection(in boolean start);
    String getVoiceSearchLanguage();
    boolean isVoiceDetectionRunning();
    boolean hasOverlayContent();
    oneway void windowAttached2(in Bundle bundle, in ILauncherOverlayCallback cb);
    oneway void unusedMethod();
    oneway void setActivityState(in int flags);
    boolean startSearch(in byte[] data, in Bundle bundle);
    oneway void redraw();
}
