package dev.bankstander.app;

import android.app.Activity;
import android.app.Dialog;
import android.content.DialogInterface;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.StateListDrawable;
import android.os.Build;
import android.text.Editable;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.DisplayCutout;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.widget.EditText;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.io.File;
import java.util.ArrayDeque;

/**
 * Small native UI helpers for the Rust app (NativeActivity), loaded from an in-memory dex.
 * Rust calls the static methods through JNI and polls for results; nothing calls back
 * into native code.
 */
public final class AndroidUi {
    private static final ArrayDeque<String> RESULTS = new ArrayDeque<>();

    private AndroidUi() {}

    // The app's colours (docs/superpowers/specs/references/scim-design-tokens.md).
    private static final int PANEL = 0xff221c14;
    private static final int BORDER = 0xff3e3428;
    private static final int HEADING = 0xffe2cea3;
    private static final int INSET = 0xff0c0a06;
    private static final int TEXT = 0xffd3c2a3;
    private static final int MUTED = 0xff9c8768;
    private static final int ACCENT = 0xffcf8a3e;
    private static final int ACCENT_INK = 0xffe0a35c;
    private static final int SURFACE = 0xff181410;
    private static final int LABEL = 0xffc3a777;
    /** The primary button's fill (the app's PRIMARY_FILL). */
    private static final int PRIMARY_FILL = 0xff312920;
    /** The selection: the accent, see-through so the selected text stays readable. */
    private static final int SELECTION = 0x66cf8a3e;
    /**
     * Opens a text-input dialog on the UI thread, drawn in the app's look, at the top of
     * the screen below the status bar (no dim, so the app's results show between it and
     * the keyboard). Events are queued for {@link #poll}: "id:2text" for every change
     * while it is open (Clear included; a run of them not yet polled keeps only the
     * latest), then exactly one result: "id:1text" with the box's text on OK, the
     * keyboard's Done or a tap outside (the results behind it show the typed text, so
     * tapping away keeps it), or with the text from before it opened on Cancel or Back;
     * "id:0" only if it could not be opened.
     *
     * Sizes are in pixels, worked out by Rust from the app's scale: {@code ppp} is one
     * point, the text sizes are the app's, {@code widthPx} is the screen less the app's
     * side margin. A zero picks a default. {@code fontsDir} holds the RuneScape fonts;
     * empty, or a missing file, uses the default typeface.
     */
    public static void showTextInput(final Activity act, final long id, final String title, final String initial,
            final String fontsDir, final float ppp, final float titlePx, final float textPx,
            final int widthPx, final int padPx, final int touchPx) {
        act.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                final boolean[] done = {false};
                float pt = ppp > 0 ? ppp : act.getResources().getDisplayMetrics().density;
                int line = Math.max(1, Math.round(pt));
                float corner = 2 * pt;
                int pad = padPx > 0 ? padPx : Math.round(16 * pt);
                int touch = touchPx > 0 ? touchPx : Math.round(44 * pt);
                float tSize = titlePx > 0 ? titlePx : 16 * pt;
                float bSize = textPx > 0 ? textPx : 15 * pt;
                int gap = Math.round(12 * pt);
                Typeface bold = font(fontsDir, "RuneScape-Bold-12.ttf", Typeface.DEFAULT_BOLD);
                Typeface plain = font(fontsDir, "RuneScape-Plain-12.ttf", Typeface.DEFAULT);

                final EditText[] box = {null};
                final Dialog dialog = new Dialog(act) {
                    // A tap outside keeps the typed text, like OK; Back still cancels.
                    // The tap only closes the dialog: the app behind never gets it.
                    @Override
                    public boolean onTouchEvent(MotionEvent ev) {
                        if (ev.getAction() == MotionEvent.ACTION_DOWN && outside(this, ev) && box[0] != null) {
                            finish(done, id, box[0].getText().toString());
                            dismiss();
                            return true;
                        }
                        return super.onTouchEvent(ev);
                    }
                };
                dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
                // Outside taps are handled above, not as a cancel.
                dialog.setCanceledOnTouchOutside(false);

                LinearLayout panel = new LinearLayout(act);
                panel.setOrientation(LinearLayout.VERTICAL);
                panel.setBackground(box(PANEL, BORDER, line, corner));
                panel.setPadding(pad, pad, pad, pad);

                TextView head = new TextView(act);
                head.setText(title);
                head.setTextColor(HEADING);
                head.setTypeface(bold);
                head.setTextSize(TypedValue.COMPLEX_UNIT_PX, tSize);
                head.setIncludeFontPadding(false);
                // The app's hard 1px black shadow under titles.
                head.setShadowLayer(0.01f, line, line, Color.BLACK);
                panel.addView(head, new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));

                final EditText edit = new EditText(act);
                box[0] = edit;
                edit.setSingleLine(true);
                edit.setImeOptions(EditorInfo.IME_ACTION_DONE);
                edit.setText(initial);
                edit.setSelection(edit.getText().length());
                edit.setHint(title);
                edit.setTextColor(TEXT);
                edit.setHintTextColor(MUTED);
                edit.setHighlightColor(SELECTION);
                edit.setTypeface(plain);
                edit.setTextSize(TypedValue.COMPLEX_UNIT_PX, bSize);
                edit.setIncludeFontPadding(false);
                edit.setMinHeight(touch);
                int inner = Math.round(8 * pt);
                edit.setPadding(inner, 0, inner, 0);
                // An inset well whose border turns accent while focused.
                StateListDrawable well = new StateListDrawable();
                well.addState(new int[] {android.R.attr.state_focused}, box(INSET, ACCENT, line, corner));
                well.addState(new int[] {}, box(INSET, BORDER, line, corner));
                edit.setBackground(well);
                if (Build.VERSION.SDK_INT >= 29) {
                    GradientDrawable cursor = new GradientDrawable();
                    cursor.setColor(ACCENT);
                    cursor.setSize(Math.max(2, 2 * line), Math.round(bSize));
                    edit.setTextCursorDrawable(cursor);
                }
                LinearLayout.LayoutParams editLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                editLp.topMargin = gap;
                panel.addView(edit, editLp);

                LinearLayout buttons = new LinearLayout(act);
                buttons.setOrientation(LinearLayout.HORIZONTAL);
                buttons.setGravity(Gravity.END);
                TextView clear = button(act, "Clear", SURFACE, BORDER, LABEL, plain, bSize, line, corner, touch, pt);
                TextView cancel = button(act, "Cancel", SURFACE, BORDER, LABEL, plain, bSize, line, corner, touch, pt);
                TextView ok = button(act, "OK", PRIMARY_FILL, ACCENT, ACCENT_INK, plain, bSize, line, corner, touch, pt);
                // Clear on its own at the start; Cancel and OK together at the end.
                buttons.addView(clear);
                buttons.addView(new View(act), new LinearLayout.LayoutParams(0, 0, 1f));
                buttons.addView(cancel);
                LinearLayout.LayoutParams okLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                okLp.leftMargin = Math.round(8 * pt);
                buttons.addView(ok, okLp);
                LinearLayout.LayoutParams rowLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                rowLp.topMargin = gap;
                panel.addView(buttons, rowLp);

                dialog.setContentView(panel);

                ok.setOnClickListener(new View.OnClickListener() {
                    @Override
                    public void onClick(View v) {
                        finish(done, id, edit.getText().toString());
                        dialog.dismiss();
                    }
                });
                clear.setOnClickListener(new View.OnClickListener() {
                    @Override
                    public void onClick(View v) {
                        // Stays open; the watcher sends the empty text.
                        edit.setText("");
                    }
                });
                cancel.setOnClickListener(new View.OnClickListener() {
                    @Override
                    public void onClick(View v) {
                        dialog.dismiss();
                    }
                });
                // Cancel and Back end here: put back the text from before. (OK, Done and a
                // tap outside have already finished with the typed text.)
                dialog.setOnDismissListener(new DialogInterface.OnDismissListener() {
                    @Override
                    public void onDismiss(DialogInterface d) {
                        finish(done, id, initial);
                    }
                });
                // Added after setText(initial), so only the user's changes are sent.
                edit.addTextChangedListener(new TextWatcher() {
                    @Override
                    public void beforeTextChanged(CharSequence s, int start, int count, int after) {}

                    @Override
                    public void onTextChanged(CharSequence s, int start, int before, int count) {}

                    @Override
                    public void afterTextChanged(Editable s) {
                        live(done, id, s.toString());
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
                Window w = dialog.getWindow();
                // No Material card, rounding or elevation tint: the panel draws itself.
                w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
                // No dim: the list filtering below should be readable while typing.
                w.clearFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
                w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE);
                // At the top, a small gap below the status bar, within the system bars
                // and the cutout; the keyboard comes up below it.
                WindowManager.LayoutParams lp = w.getAttributes();
                lp.gravity = Gravity.TOP | Gravity.CENTER_HORIZONTAL;
                lp.y = gap;
                if (Build.VERSION.SDK_INT >= 30) {
                    lp.setFitInsetsTypes(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout());
                }
                w.setAttributes(lp);
                // Before API 30 a floating window is laid out within the status bar as
                // long as it isn't laid out in (or beyond) the screen.
                w.clearFlags(WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                        | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS);
                try {
                    dialog.show();
                } catch (RuntimeException e) {
                    // e.g. WindowManager.BadTokenException while the activity is finishing:
                    // no dialog, so report the request as cancelled instead of leaving it open.
                    finish(done, id, null);
                    return;
                }
                if (widthPx > 0) {
                    w.setLayout(widthPx, ViewGroup.LayoutParams.WRAP_CONTENT);
                }
                edit.requestFocus();
            }
        });
    }

    /**
     * Whether {@code ev} (in the dialog window's coordinates) is outside its panel. A
     * modal dialog window receives the taps around it, at coordinates past its bounds.
     */
    private static boolean outside(Dialog d, MotionEvent ev) {
        View decor = d.getWindow().getDecorView();
        int slop = ViewConfiguration.get(d.getContext()).getScaledWindowTouchSlop();
        int x = (int) ev.getX();
        int y = (int) ev.getY();
        return x < -slop || y < -slop || x > decor.getWidth() + slop || y > decor.getHeight() + slop;
    }

    /** The font file {@code name} in {@code dir}, or {@code fallback} if it can't be loaded. */
    private static Typeface font(String dir, String name, Typeface fallback) {
        if (dir == null || dir.isEmpty()) {
            return fallback;
        }
        File f = new File(dir, name);
        if (!f.isFile()) {
            return fallback;
        }
        try {
            return Typeface.createFromFile(f);
        } catch (RuntimeException e) {
            return fallback;
        }
    }

    /** A filled box with a {@code line}-px border and the app's 2-point corners. */
    private static GradientDrawable box(int fill, int border, int line, float corner) {
        GradientDrawable d = new GradientDrawable();
        d.setColor(fill);
        d.setStroke(line, border);
        d.setCornerRadius(corner);
        return d;
    }

    /** A square button in the app's look; an inset fill while pressed. */
    private static TextView button(Activity act, String text, int fill, int border, int ink, Typeface face,
            float size, int line, float corner, int touch, float pt) {
        TextView b = new TextView(act);
        b.setText(text);
        b.setTextColor(ink);
        b.setTypeface(face);
        b.setTextSize(TypedValue.COMPLEX_UNIT_PX, size);
        b.setIncludeFontPadding(false);
        b.setGravity(Gravity.CENTER);
        b.setMinHeight(touch);
        b.setMinWidth(Math.round(72 * pt));
        int h = Math.round(16 * pt);
        b.setPadding(h, 0, h, 0);
        StateListDrawable bg = new StateListDrawable();
        bg.addState(new int[] {android.R.attr.state_pressed}, box(INSET, border, line, corner));
        bg.addState(new int[] {}, box(fill, border, line, corner));
        b.setBackground(bg);
        b.setClickable(true);
        b.setFocusable(true);
        return b;
    }

    /** Queues the one result of dialog {@code id}: "id:1text", or "id:0" for null. */
    private static void finish(boolean[] done, long id, String text) {
        if (done[0]) {
            return;
        }
        done[0] = true;
        synchronized (RESULTS) {
            RESULTS.add(text == null ? id + ":0" : id + ":1" + text);
        }
    }

    /**
     * Queues "id:2text" while dialog {@code id} is open, replacing its live text still
     * at the end of the queue (fast typing sends only the latest).
     */
    private static void live(boolean[] done, long id, String text) {
        if (done[0]) {
            return;
        }
        String prefix = id + ":2";
        synchronized (RESULTS) {
            String last = RESULTS.peekLast();
            if (last != null && last.startsWith(prefix)) {
                RESULTS.pollLast();
            }
            RESULTS.add(prefix + text);
        }
    }

    /** The oldest queued dialog event, or null. */
    public static String poll() {
        synchronized (RESULTS) {
            return RESULTS.poll();
        }
    }

    /** Moves the app's task to the background (Back at the root of the app), on the UI thread. */
    public static void moveToBack(final Activity act) {
        act.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                act.moveTaskToBack(true);
            }
        });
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
