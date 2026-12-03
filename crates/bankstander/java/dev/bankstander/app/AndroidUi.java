package dev.bankstander.app;

import android.app.Activity;
import android.app.AlertDialog;
import android.content.DialogInterface;
import android.graphics.Insets;
import android.os.Build;
import android.view.DisplayCutout;
import android.view.KeyEvent;
import android.view.View;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.TextView;

import java.util.ArrayDeque;

/**
 * Small native UI helpers for the Rust app (NativeActivity), loaded from an in-memory dex.
 * Rust calls the static methods through JNI and polls for results; nothing calls back
 * into native code.
 */
public final class AndroidUi {
    private static final ArrayDeque<String> RESULTS = new ArrayDeque<>();

    private AndroidUi() {}

    /**
     * Opens a text-input dialog on the UI thread. Its outcome is queued for {@link #poll}
     * as "id:1text" (OK) or "id:0" (cancelled); exactly one result per call.
     */
    public static void showTextInput(final Activity act, final long id, final String title, final String initial) {
        act.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                final boolean[] done = {false};
                final EditText edit = new EditText(act);
                edit.setSingleLine(true);
                edit.setImeOptions(EditorInfo.IME_ACTION_DONE);
                edit.setText(initial);
                edit.setSelection(edit.getText().length());
                final AlertDialog dialog = new AlertDialog.Builder(act)
                        .setTitle(title)
                        .setView(edit)
                        .setPositiveButton(android.R.string.ok, new DialogInterface.OnClickListener() {
                            @Override
                            public void onClick(DialogInterface d, int which) {
                                finish(done, id, edit.getText().toString());
                            }
                        })
                        .setNegativeButton(android.R.string.cancel, null)
                        .create();
                dialog.setOnDismissListener(new DialogInterface.OnDismissListener() {
                    @Override
                    public void onDismiss(DialogInterface d) {
                        finish(done, id, null);
                    }
                });
                edit.setOnEditorActionListener(new TextView.OnEditorActionListener() {
                    @Override
                    public boolean onEditorAction(TextView v, int actionId, KeyEvent event) {
                        finish(done, id, edit.getText().toString());
                        dialog.dismiss();
                        return true;
                    }
                });
                dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
                try {
                    dialog.show();
                } catch (RuntimeException e) {
                    // e.g. WindowManager.BadTokenException while the activity is finishing:
                    // no dialog, so report the request as cancelled instead of leaving it open.
                    finish(done, id, null);
                    return;
                }
                edit.requestFocus();
            }
        });
    }

    private static void finish(boolean[] done, long id, String text) {
        if (done[0]) {
            return;
        }
        done[0] = true;
        synchronized (RESULTS) {
            RESULTS.add(text == null ? id + ":0" : id + ":1" + text);
        }
    }

    /** The oldest queued dialog result, or null. */
    public static String poll() {
        synchronized (RESULTS) {
            return RESULTS.poll();
        }
    }

    /**
     * System bar + display cutout insets in pixels as {left, top, right, bottom},
     * or null while the window isn't attached yet.
     */
    public static int[] insets(Activity act) {
        View decor = act.getWindow().getDecorView();
        WindowInsets wi = decor.getRootWindowInsets();
        if (wi == null) {
            return null;
        }
        if (Build.VERSION.SDK_INT >= 30) {
            Insets i = wi.getInsets(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
            return new int[] {i.left, i.top, i.right, i.bottom};
        }
        int[] r = {
            wi.getSystemWindowInsetLeft(), wi.getSystemWindowInsetTop(),
            wi.getSystemWindowInsetRight(), wi.getSystemWindowInsetBottom()
        };
        if (Build.VERSION.SDK_INT >= 28) {
            DisplayCutout c = wi.getDisplayCutout();
            if (c != null) {
                r[0] = Math.max(r[0], c.getSafeInsetLeft());
                r[1] = Math.max(r[1], c.getSafeInsetTop());
                r[2] = Math.max(r[2], c.getSafeInsetRight());
                r[3] = Math.max(r[3], c.getSafeInsetBottom());
            }
        }
        return r;
    }
}
