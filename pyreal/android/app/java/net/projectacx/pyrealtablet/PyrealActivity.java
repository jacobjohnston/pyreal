package net.projectacx.pyrealtablet;

import android.app.NativeActivity;
import android.os.Bundle;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowInsetsController;
import android.view.WindowManager;

/**
 * Pyreal's tablet activity: the NativeActivity the Rust app runs in, full screen. Android lets only
 * the activity itself hide the system bars (the taskbar and the status bar); a swipe from the edge
 * shows them for a moment.
 */
public class PyrealActivity extends NativeActivity {
    @Override
    protected void onCreate(Bundle state) {
        super.onCreate(state);
        WindowManager.LayoutParams a = getWindow().getAttributes();
        a.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
        getWindow().setAttributes(a);
        getWindow().setDecorFitsSystemWindows(false);
        fullScreen();
        // Bars that come up and stay (after a call, a recording, another app) go again.
        View all = getWindow().getDecorView();
        all.setOnApplyWindowInsetsListener((view, insets) -> {
            if (insets.isVisible(WindowInsets.Type.statusBars())
                    || insets.isVisible(WindowInsets.Type.navigationBars())) {
                view.removeCallbacks(hide);
                view.postDelayed(hide, 2500);
            }
            return view.onApplyWindowInsets(insets);
        });
    }

    private final Runnable hide = this::fullScreen;

    @Override
    public void onWindowFocusChanged(boolean focused) {
        super.onWindowFocusChanged(focused);
        if (focused) {
            fullScreen();
        }
    }

    /**
     * Pyreal has ended and saved, or Android closes it: the process goes too. Android would keep it,
     * and the next start would run inside what is left of this one, which cannot start again.
     */
    @Override
    protected void onDestroy() {
        // NativeActivity waits here for the app's own thread to end, which it does not when Android
        // closes the screen under it. What was not saved yet is lost, as when Android ends an app.
        Thread end = new Thread(() -> {
            try {
                Thread.sleep(3000);
            } catch (InterruptedException e) {
                // It ends now.
            }
            android.os.Process.killProcess(android.os.Process.myPid());
        });
        end.setDaemon(true);
        end.start();
        super.onDestroy();
        end.interrupt();
    }

    private void fullScreen() {
        WindowInsetsController c = getWindow().getInsetsController();
        if (c != null) {
            c.hide(WindowInsets.Type.systemBars());
            c.setSystemBarsBehavior(WindowInsetsController.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE);
        }
    }
}
