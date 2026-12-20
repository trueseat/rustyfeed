package com.google.android.libraries.launcherclient;

/*
 * Provider -> launcher callbacks. Order is the wire protocol
 * (see ILauncherOverlay.aidl); never reorder.
 *
 * overlayScrollChanged: panel progress, 0 = closed, 1 = open.
 * overlayStatusChanged: 1 when the panel reaches fully open,
 * 0 when it reaches fully closed (transition events only).
 */
interface ILauncherOverlayCallback {
    oneway void overlayScrollChanged(float progress);
    oneway void overlayStatusChanged(int status);
}
