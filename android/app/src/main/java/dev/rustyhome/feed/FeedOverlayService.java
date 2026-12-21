package dev.rustyhome.feed;

import android.animation.Animator;
import android.animation.AnimatorListenerAdapter;
import android.animation.ValueAnimator;
import android.app.Service;
import android.content.Intent;
import android.content.pm.PackageManager;
import android.graphics.PixelFormat;
import android.net.Uri;
import android.os.Binder;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.IBinder;
import android.os.Looper;
import android.os.RemoteException;
import android.util.DisplayMetrics;
import android.view.Gravity;
import android.view.MotionEvent;
import android.view.SurfaceHolder;
import android.view.SurfaceView;
import android.view.View;
import android.view.WindowManager;

import com.google.android.libraries.launcherclient.ILauncherOverlay;
import com.google.android.libraries.launcherclient.ILauncherOverlayCallback;

/**
 * ILauncherOverlay provider: the -1 panel left of the home screen.
 *
 * The launcher binds with action com.android.launcher3.WINDOW_OVERLAY
 * and data app://&lt;launcher-package&gt;:&lt;launcher-uid&gt;. The pair is
 * verified in onBind (the named package must exist and actually own
 * the named uid), and every binder call afterwards must come from
 * that uid. The launcher then hands over its window LayoutParams
 * (windowAttached, or windowAttached2 with the params in the bundle
 * under "layout_params"); the panel is added as our own
 * TYPE_APPLICATION window using that token (the token is the
 * launcher activity's app token, not a parent window token, so a
 * sub-window type such as TYPE_APPLICATION_PANEL ends up behind
 * the launcher window for input: visible through the transparent
 * home screen but never receiving touches — the 0.2.0
 * "feed does not scroll" bug), translated
 * in from the left edge as onScroll progress goes 0 -&gt; 1.
 *
 * The panel content is a SurfaceView rendered by GPUI/Rust
 * (0.3.0 port; before that a Java view tree). The surface is
 * handed to the GPUI host render thread on creation and taken
 * back on destruction, exactly like the companion's activities.
 *
 * All view work happens on the main thread; binder entry points
 * only check the caller and post. Progress is reported back through
 * ILauncherOverlayCallback on every change, with a status event
 * (1 = fully open, 0 = fully closed) on transitions.
 *
 * The panel is a left-edge panel (LTR assumption); RTL mirroring
 * is a known limitation, see docs/FEED.md.
 */
public final class FeedOverlayService extends Service {

    private static FeedOverlayService instance;

    /** Rust (swipe-left close) asks the panel to snap closed. */
    static boolean requestClose() {
        FeedOverlayService service = instance;
        if (service == null || !service.attached || service.progress <= 0f) {
            return false;
        }
        service.mainHandler.post(() -> {
            service.scrolling = false;
            service.snapTo(0f);
        });
        return true;
    }

    private final Handler mainHandler = new Handler(Looper.getMainLooper());

    // Written in onBind, read on binder threads.
    private volatile int verifiedCallerUid = -1;
    private volatile boolean hasContent = true;

    // Main-thread state.
    private WindowManager windowManager;
    private SurfaceView panelView;
    private WindowManager.LayoutParams panelParams;
    private IBinder windowToken;
    private ILauncherOverlayCallback callback;
    private float progress;
    private boolean scrolling;
    private boolean attached;
    private int lastStatusSent = -1;
    private ValueAnimator snapAnimator;

    @Override
    public void onCreate() {
        super.onCreate();
        instance = this;
        windowManager = (WindowManager) getSystemService(WINDOW_SERVICE);
        FeedBridge.init(this);
        hasContent = FeedBridge.nativeHasContent();
    }

    @Override
    public IBinder onBind(Intent intent) {
        if (intent == null
                || !"com.android.launcher3.WINDOW_OVERLAY".equals(intent.getAction())) {
            return null;
        }
        Uri data = intent.getData();
        if (data == null || !"app".equals(data.getScheme())) return null;
        String callerPackage = data.getHost();
        int callerUid = data.getPort();
        if (callerPackage == null || callerPackage.isEmpty() || callerUid <= 0) {
            return null;
        }
        try {
            int actualUid = getPackageManager()
                    .getApplicationInfo(callerPackage, 0).uid;
            if (actualUid != callerUid) return null;
        } catch (PackageManager.NameNotFoundException e) {
            return null;
        }
        verifiedCallerUid = callerUid;
        return binder;
    }

    @Override
    public boolean onUnbind(Intent intent) {
        mainHandler.post(new Runnable() {
            @Override
            public void run() {
                detachPanel();
                callback = null;
                verifiedCallerUid = -1;
            }
        });
        return false;
    }

    @Override
    public void onDestroy() {
        detachPanel();
        if (instance == this) instance = null;
        super.onDestroy();
    }

    // ---- panel window ------------------------------------------------

    private void attachPanel(WindowManager.LayoutParams launcherParams,
                             ILauncherOverlayCallback cb) {
        if (cb != null) callback = cb;
        IBinder token = launcherParams == null ? null : launcherParams.token;
        if (token == null) return;
        if (attached && token.equals(windowToken)) {
            applyProgress(progress);
            return;
        }
        detachPanel();
        windowToken = token;

        if (panelView == null) panelView = createPanelView();
        int width = displayWidthPx();
        panelParams = new WindowManager.LayoutParams(
                width,
                WindowManager.LayoutParams.MATCH_PARENT,
                WindowManager.LayoutParams.TYPE_APPLICATION,
                panelFlags(progress),
                PixelFormat.TRANSLUCENT);
        panelParams.token = token;
        panelParams.setTitle("rustyhome feed panel");
        panelParams.gravity = Gravity.TOP | Gravity.LEFT;
        panelParams.x = offsetFor(progress, width);
        panelParams.y = 0;
        panelView.setVisibility(progress > 0 ? View.VISIBLE : View.GONE);
        try {
            windowManager.addView(panelView, panelParams);
            attached = true;
        } catch (WindowManager.BadTokenException e) {
            // Launcher window already gone; a later windowAttached
            // with a fresh token will retry.
            attached = false;
            windowToken = null;
        }
    }

    private SurfaceView createPanelView() {
        SurfaceView view = new SurfaceView(this);
        view.getHolder().addCallback(new SurfaceHolder.Callback() {
            @Override public void surfaceCreated(SurfaceHolder holder) {
                FeedBridge.surfaceCreated(holder.getSurface(),
                        getResources().getDisplayMetrics().density,
                        FeedBridge.MODE_PANEL);
            }
            @Override public void surfaceChanged(SurfaceHolder holder, int format,
                    int width, int height) {
                FeedBridge.surfaceCreated(holder.getSurface(),
                        getResources().getDisplayMetrics().density,
                        FeedBridge.MODE_PANEL);
            }
            @Override public void surfaceDestroyed(SurfaceHolder holder) {
                FeedBridge.surfaceDestroyed(FeedBridge.MODE_PANEL);
            }
        });
        view.setOnTouchListener((v, event) -> {
            FeedBridge.motion(event);
            return true;
        });
        return view;
    }

    private void detachPanel() {
        cancelSnap();
        if (attached && panelView != null) {
            try {
                windowManager.removeView(panelView);
            } catch (IllegalArgumentException ignored) {
                // Already removed by the system with the parent window.
            }
        }
        attached = false;
        windowToken = null;
        progress = 0;
        scrolling = false;
        lastStatusSent = -1;
    }

    private int displayWidthPx() {
        DisplayMetrics metrics = getResources().getDisplayMetrics();
        return metrics.widthPixels;
    }

    /**
     * Window flags for a given openness. At rest (fully closed)
     * the full-screen panel must be untouchable so it can never
     * swallow home-screen touches; as soon as it starts opening
     * it becomes touchable so the list/chips/buttons receive the
     * next touch (input target is chosen at touch-down, so the
     * opening swipe itself still belongs to the launcher).
     * NOT_FOCUSABLE keeps key/IME focus with the launcher; it
     * does not block touch.
     */
    static int panelFlags(float progress) {
        int flags = WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE
                | WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                | WindowManager.LayoutParams.FLAG_HARDWARE_ACCELERATED;
        if (progress <= 0f) {
            flags |= WindowManager.LayoutParams.FLAG_NOT_TOUCHABLE;
        }
        return flags;
    }

    private static int offsetFor(float progress, int width) {
        return Math.round(-(1f - clamp(progress)) * width);
    }

    private static float clamp(float value) {
        if (Float.isNaN(value)) return 0f;
        return Math.max(0f, Math.min(1f, value));
    }

    /** Move the panel and report progress to the launcher. */
    private void applyProgress(float value) {
        progress = clamp(value);
        if (attached && panelView != null && panelParams != null) {
            int width = displayWidthPx();
            if (panelParams.width != width) panelParams.width = width;
            int x = offsetFor(progress, width);
            int flags = panelFlags(progress);
            if (panelParams.x != x || panelParams.flags != flags) {
                panelParams.x = x;
                panelParams.flags = flags;
                try {
                    windowManager.updateViewLayout(panelView, panelParams);
                } catch (IllegalArgumentException ignored) {
                    // View detached underneath us; next attach fixes it.
                }
            }
            if (progress > 0) {
                panelView.setVisibility(View.VISIBLE);
            } else if (!scrolling) {
                panelView.setVisibility(View.GONE);
            }
        }
        reportProgress();
    }

    private void reportProgress() {
        ILauncherOverlayCallback cb = callback;
        if (cb == null) return;
        try {
            cb.overlayScrollChanged(progress);
            int status = progress >= 1f ? 1 : (progress <= 0f ? 0 : -1);
            if (status >= 0 && status != lastStatusSent) {
                lastStatusSent = status;
                cb.overlayStatusChanged(status);
            }
        } catch (RemoteException e) {
            callback = null;
        }
    }

    private void snapTo(final float target) {
        cancelSnap();
        if (progress == target) {
            applyProgress(target);
            return;
        }
        snapAnimator = ValueAnimator.ofFloat(progress, target);
        snapAnimator.setDuration(220);
        snapAnimator.addUpdateListener(new ValueAnimator.AnimatorUpdateListener() {
            @Override
            public void onAnimationUpdate(ValueAnimator animation) {
                applyProgress((Float) animation.getAnimatedValue());
            }
        });
        snapAnimator.addListener(new AnimatorListenerAdapter() {
            @Override
            public void onAnimationEnd(Animator animation) {
                applyProgress(target);
                if (target >= 1f) {
                    FeedBridge.nativeEvent("panel_open");
                }
            }
        });
        snapAnimator.start();
    }

    private void cancelSnap() {
        if (snapAnimator != null) {
            snapAnimator.cancel();
            snapAnimator = null;
        }
    }

    // ---- binder ------------------------------------------------------

    private boolean callerAllowed() {
        int uid = Binder.getCallingUid();
        return uid == verifiedCallerUid || uid == android.os.Process.myUid();
    }

    private void post(Runnable runnable) {
        mainHandler.post(runnable);
    }

    private final ILauncherOverlay.Stub binder = new ILauncherOverlay.Stub() {
        @Override
        public void startScroll() {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    cancelSnap();
                    scrolling = true;
                    if (attached && panelView != null) {
                        panelView.setVisibility(View.VISIBLE);
                    }
                }
            });
        }

        @Override
        public void onScroll(final float value) {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    scrolling = true;
                    applyProgress(value);
                }
            });
        }

        @Override
        public void endScroll() {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    scrolling = false;
                    snapTo(progress >= 0.5f ? 1f : 0f);
                }
            });
        }

        @Override
        public void windowAttached(final WindowManager.LayoutParams lp,
                                   final ILauncherOverlayCallback cb,
                                   int flags) {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    attachPanel(lp, cb);
                }
            });
        }

        @Override
        public void windowAttached2(final Bundle bundle,
                                    final ILauncherOverlayCallback cb) {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    WindowManager.LayoutParams lp = null;
                    if (bundle != null) {
                        if (Build.VERSION.SDK_INT >= 33) {
                            lp = bundle.getParcelable("layout_params",
                                    WindowManager.LayoutParams.class);
                        } else {
                            @SuppressWarnings("deprecation")
                            WindowManager.LayoutParams legacy =
                                    bundle.getParcelable("layout_params");
                            lp = legacy;
                        }
                    }
                    attachPanel(lp, cb);
                }
            });
        }

        @Override
        public void windowDetached(boolean isChangingConfigurations) {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    detachPanel();
                }
            });
        }

        @Override
        public void closeOverlay(int flags) {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    scrolling = false;
                    snapTo(0f);
                }
            });
        }

        @Override
        public void openOverlay(int flags) {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    scrolling = false;
                    if (attached && panelView != null) {
                        panelView.setVisibility(View.VISIBLE);
                    }
                    snapTo(1f);
                }
            });
        }

        @Override
        public void onPause() {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    pausePanel();
                }
            });
        }

        @Override
        public void onResume() {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    resumePanel();
                }
            });
        }

        @Override
        public void setActivityState(final int flags) {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    // Client activity-state bits vary by revision;
                    // zero unambiguously means stopped/paused, any
                    // bit set means the launcher is coming forward.
                    if (flags == 0) {
                        pausePanel();
                    } else {
                        resumePanel();
                    }
                }
            });
        }

        @Override
        public void redraw() {
            if (!callerAllowed()) return;
            post(new Runnable() {
                @Override
                public void run() {
                    if (panelView != null) panelView.invalidate();
                    if (progress > 0) {
                        FeedBridge.nativeEvent("panel_open");
                    }
                }
            });
        }

        @Override
        public void requestVoiceDetection(boolean start) {
            // No voice detection in this companion.
        }

        @Override
        public String getVoiceSearchLanguage() {
            return null;
        }

        @Override
        public boolean isVoiceDetectionRunning() {
            return false;
        }

        @Override
        public boolean hasOverlayContent() {
            FeedBridge.init(FeedOverlayService.this);
            hasContent = FeedBridge.nativeHasContent();
            return hasContent;
        }

        @Override
        public void unusedMethod() {
        }

        @Override
        public boolean startSearch(byte[] data, Bundle bundle) {
            return false;
        }
    };

    private void pausePanel() {
        cancelSnap();
        scrolling = false;
        if (progress < 1f) {
            // Half-open panel while the launcher pauses: settle
            // closed so it cannot strand over another app. A fully
            // open panel stays open; the system hides the sub-window
            // with its parent.
            applyProgress(0f);
        }
    }

    private void resumePanel() {
        hasContent = FeedBridge.nativeHasContent();
        if (attached && panelView != null) {
            panelView.setVisibility(progress > 0 ? View.VISIBLE : View.GONE);
        }
        if (progress > 0) {
            FeedBridge.nativeEvent("panel_open");
        }
    }
}
