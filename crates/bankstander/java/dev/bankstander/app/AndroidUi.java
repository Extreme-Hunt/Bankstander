package dev.bankstander.app;

import android.app.Activity;
import android.app.Application;
import android.app.Dialog;
import android.content.ClipData;
import android.content.ClipboardManager;
import android.content.Context;
import android.content.DialogInterface;
import android.content.Intent;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Paint;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.Typeface;
import android.graphics.drawable.BitmapDrawable;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.StateListDrawable;
import android.os.Build;
import android.os.Bundle;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
import android.text.InputFilter;
import android.text.InputType;
import android.text.SpannableStringBuilder;
import android.text.Spanned;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.util.TypedValue;
import android.view.DisplayCutout;
import android.view.Gravity;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;
import android.view.ViewGroup;
import android.view.ViewTreeObserver;
import android.view.Window;
import android.view.WindowInsets;
import android.view.WindowManager;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ScrollView;
import android.widget.TextView;

import java.io.File;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;

/**
 * Small native UI helpers for the Rust app (NativeActivity), loaded from an in-memory dex.
 * Rust calls the static methods through JNI and polls for results. The one call back into
 * native code is {@link #flushDraft}, when an activity pauses or stops.
 */
public final class AndroidUi {
    private static final ArrayDeque<String> RESULTS = new ArrayDeque<>();

    private AndroidUi() {}

    /**
     * Writes the draft of the app's unsaved edits (Rust registers it at start-up), so a
     * process the system ends while the app is in the background keeps them.
     */
    private static native void flushDraft();

    // The app's colours (docs/superpowers/specs/references/scim-design-tokens.md).
    private static final int PANEL = 0xff221c14;
    private static final int BORDER = 0xff3e3428;
    private static final int HEADING = 0xffe2cea3;
    private static final int INSET = 0xff0c0a06;
    private static final int TEXT = 0xffd3c2a3;
    private static final int MUTED = 0xff9c8768;
    private static final int ACCENT = 0xffcf8a3e;
    private static final int SURFACE = 0xff181410;
    private static final int LABEL = 0xffc3a777;
    private static final int HOVER_FILL = 0xff3e3828;
    private static final int SUCCESS = 0xff86b46e;
    private static final int WARNING = 0xffe0b04a;
    /** The border of buttons and fields (the app's EDGE_CONTROL); Rust sends it with the look. */
    private static final int EDGE_CONTROL = 0xff7a6a52;
    /** The primary button's fill (the app's PRIMARY_FILL); Rust sends it with the look. */
    private static final int PRIMARY_FILL = 0xff5a3d1c;
    /** The selection: the accent, see-through so the selected text stays readable. */
    private static final int SELECTION = 0x66cf8a3e;
    /** The dim when Rust sent none: the app's backdrop opacity (184 of 255). */
    private static final float DEFAULT_DIM = 0.72f;

    /** Keeps only the ASCII digits of what is typed or pasted (a number field). */
    private static final InputFilter DIGITS_ONLY = new InputFilter() {
        @Override
        public CharSequence filter(CharSequence source, int start, int end, Spanned dest, int dstart, int dend) {
            int i = start;
            while (i < end && isDigit(source.charAt(i))) {
                i++;
            }
            if (i == end) {
                return null; // all digits: keep the source as it is
            }
            // Delete the rest from a copy, so the kept text keeps its spans (e.g. the
            // keyboard's composing text), as the framework's own filters do.
            SpannableStringBuilder kept = new SpannableStringBuilder(source, start, end);
            for (int k = end - 1; k >= start; k--) {
                if (!isDigit(source.charAt(k))) {
                    kept.delete(k - start, k - start + 1);
                }
            }
            return kept;
        }

        private boolean isDigit(char c) {
            return c >= '0' && c <= '9';
        }
    };

    /**
     * Makes {@code edit} a private field: the keyboard suggests nothing (no autocorrect of
     * account names, tags and searches) and learns nothing of what is typed; a number
     * field stays numeric. Done closes the keyboard; {@code inPlace}: no full-screen
     * editor in landscape either, the field stays where it is.
     */
    static void privateInput(EditText edit, boolean numeric, boolean inPlace) {
        edit.setInputType(numeric ? InputType.TYPE_CLASS_NUMBER
                : InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS);
        int ime = EditorInfo.IME_ACTION_DONE | EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING;
        if (inPlace) {
            ime |= EditorInfo.IME_FLAG_NO_FULLSCREEN | EditorInfo.IME_FLAG_NO_EXTRACT_UI;
        }
        edit.setImeOptions(ime);
    }

    /** The native field being typed in, or null; touched on the UI thread only. */
    private static Inline INLINE;

    /** A native field laid over one of the app's text fields while it is typed in. */
    private static final class Inline {
        final Activity act;
        final long id;
        final boolean[] done = {false};
        FrameLayout root;
        LinearLayout box;
        EditText edit;
        View clear;
        WindowManager.LayoutParams lp;

        Inline(Activity act, long id) {
            this.act = act;
            this.id = id;
        }

        /** Ends typing, once: the text goes back as the result, then the field and keyboard go. */
        void end() {
            finish(done, id, edit.getText().toString());
            if (INLINE == this) {
                INLINE = null;
            }
            InputMethodManager imm = (InputMethodManager) act.getSystemService(Context.INPUT_METHOD_SERVICE);
            if (imm != null) {
                imm.hideSoftInputFromWindow(edit.getWindowToken(), 0);
            }
            try {
                act.getWindowManager().removeView(root);
            } catch (RuntimeException e) {
                // Already gone with the activity's window.
            }
        }

        /** Puts the window on {@code w} and the box at {@code f} within it (both in the app window's pixels). */
        void place(int[] w, int[] f) {
            lp.x = w[0];
            lp.y = w[1];
            lp.width = w[2] - w[0];
            lp.height = w[3] - w[1];
            FrameLayout.LayoutParams boxLp = new FrameLayout.LayoutParams(f[2] - f[0], f[3] - f[1]);
            // The box keeps its place and size when only part of it shows; the window cuts it.
            boxLp.leftMargin = f[0] - w[0];
            boxLp.topMargin = f[1] - w[1];
            box.setLayoutParams(boxLp);
        }
    }

    /**
     * Lays the phone's own text field over one of the app's text fields, on the UI
     * thread, and brings up the keyboard: typing in place. Any other field being typed in
     * ends first. Positions are in the app window's pixels: the window {@code wl..wb} is
     * the part of the box that shows on screen, the box {@code fl..fb} is the whole field
     * (cut to the window). The box is drawn like the app's field (its fill, ink, text size
     * and margin, in the system sans like the app's field text) with the focused edge, and
     * with text a "×" in the last {@code clearPx} that empties it and keeps typing going.
     * With {@code numeric} it brings up the number keyboard and takes ASCII digits only,
     * typed or pasted, at most {@code maxDigits} of them; otherwise it is a text field.
     * Each call makes a new field, so a text field never keeps a number field's type.
     *
     * Events are queued for {@link #poll}: "id:2text" for every change, then exactly one
     * "id:1text" when typing ends: the keyboard's Done, Back, a tap anywhere outside the
     * box (which also reaches the app: the window is not touch-modal), or
     * {@link #hideInline}; "id:0" only if it could not be shown.
     */
    public static void showInline(final Activity act, final long id, final int wl, final int wt, final int wr,
            final int wb, final int fl, final int ft, final int fr, final int fb, final String text,
            final String hint, final String fontsDir, final float ppp, final float textPx, final int padPx,
            final int clearPx, final int fill, final int ink, final int hintInk, final int edge,
            final boolean numeric, final int maxDigits) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                if (INLINE != null) {
                    INLINE.end();
                }
                final Inline st = new Inline(act, id);
                final Look look = new Look(act, fontsDir, ppp, 0, 0, textPx, 0, 0, 0, 0);
                // The window: watches for taps outside it, ends typing on Back.
                st.root = new FrameLayout(act) {
                    @Override
                    public boolean dispatchTouchEvent(MotionEvent ev) {
                        if (ev.getActionMasked() == MotionEvent.ACTION_OUTSIDE) {
                            // The tap itself goes on to the app below.
                            st.end();
                            return true;
                        }
                        return super.dispatchTouchEvent(ev);
                    }

                    @Override
                    public boolean dispatchKeyEvent(KeyEvent ev) {
                        if (ev.getKeyCode() == KeyEvent.KEYCODE_BACK) {
                            if (ev.getAction() == KeyEvent.ACTION_UP) {
                                st.end();
                            }
                            return true;
                        }
                        return super.dispatchKeyEvent(ev);
                    }
                };
                st.box = new LinearLayout(act);
                st.box.setOrientation(LinearLayout.HORIZONTAL);
                st.box.setBackground(box(fill, edge, look.line, look.corner));
                st.root.addView(st.box);

                // Back while the keyboard is up ends typing at once (not only the keyboard).
                final EditText edit = new EditText(act) {
                    @Override
                    public boolean onKeyPreIme(int keyCode, KeyEvent ev) {
                        if (keyCode == KeyEvent.KEYCODE_BACK) {
                            if (ev.getAction() == KeyEvent.ACTION_UP) {
                                st.end();
                            }
                            return true;
                        }
                        return super.onKeyPreIme(keyCode, ev);
                    }
                };
                st.edit = edit;
                edit.setSingleLine(true);
                privateInput(edit, numeric, true);
                edit.setText(text);
                edit.setSelection(edit.getText().length());
                if (numeric) {
                    // After setText: filters apply to what is typed or pasted from now on.
                    edit.setFilters(new InputFilter[] {DIGITS_ONLY, new InputFilter.LengthFilter(maxDigits)});
                }
                edit.setHint(hint);
                edit.setTextColor(ink);
                edit.setHintTextColor(hintInk);
                edit.setHighlightColor(SELECTION);
                // The sans at the size of the text it covers: typing keeps face and size.
                edit.setTypeface(look.sans);
                edit.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.sansSize);
                edit.setIncludeFontPadding(false);
                edit.setGravity(Gravity.CENTER_VERTICAL | Gravity.START);
                edit.setMinHeight(0);
                edit.setMinimumHeight(0);
                edit.setBackground(null);
                edit.setPadding(padPx > 0 ? padPx : Math.round(12 * look.pt), 0, 0, 0);
                look.cursor(edit);
                st.box.addView(edit, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.MATCH_PARENT, 1f));

                // The "×", drawn like the app's: empties the box, typing goes on.
                st.clear = new View(act) {
                    final Paint p = new Paint(Paint.ANTI_ALIAS_FLAG);

                    @Override
                    protected void onDraw(Canvas c) {
                        p.setColor(MUTED);
                        p.setStrokeWidth(2 * look.pt);
                        float x = getWidth() / 2f;
                        float y = getHeight() / 2f;
                        float d = 4.5f * look.pt;
                        c.drawLine(x - d, y - d, x + d, y + d, p);
                        c.drawLine(x - d, y + d, x + d, y - d, p);
                    }
                };
                st.clear.setOnClickListener(new View.OnClickListener() {
                    @Override
                    public void onClick(View v) {
                        edit.setText("");
                    }
                });
                st.clear.setVisibility(text.isEmpty() ? View.GONE : View.VISIBLE);
                st.box.addView(st.clear, new LinearLayout.LayoutParams(
                        clearPx > 0 ? clearPx : Math.round(32 * look.pt), ViewGroup.LayoutParams.MATCH_PARENT));

                // Added after setText(text), so only the user's changes are sent.
                edit.addTextChangedListener(new Watcher() {
                    @Override
                    public void afterTextChanged(Editable s) {
                        st.clear.setVisibility(s.length() == 0 ? View.GONE : View.VISIBLE);
                        live(st.done, id, s.toString());
                    }
                });
                edit.setOnEditorActionListener(new TextView.OnEditorActionListener() {
                    @Override
                    public boolean onEditorAction(TextView v, int actionId, KeyEvent event) {
                        st.end();
                        return true;
                    }
                });

                // A panel over the app's window, in its coordinates: focusable (it takes the
                // keyboard), not touch-modal (touches outside it reach the app), told about
                // them, and placed exactly: not moved for the bars, the cutout or the keyboard.
                WindowManager.LayoutParams lp = new WindowManager.LayoutParams(
                        WindowManager.LayoutParams.TYPE_APPLICATION_PANEL);
                lp.token = act.getWindow().getDecorView().getWindowToken();
                lp.gravity = Gravity.TOP | Gravity.LEFT;
                lp.format = PixelFormat.TRANSLUCENT;
                lp.flags = WindowManager.LayoutParams.FLAG_NOT_TOUCH_MODAL
                        | WindowManager.LayoutParams.FLAG_WATCH_OUTSIDE_TOUCH
                        | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS;
                lp.softInputMode = WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE
                        | WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING;
                lp.windowAnimations = 0;
                if (Build.VERSION.SDK_INT >= 30) {
                    lp.setFitInsetsTypes(0);
                    lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_ALWAYS;
                } else if (Build.VERSION.SDK_INT >= 28) {
                    lp.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES;
                }
                st.lp = lp;
                st.place(new int[] {wl, wt, wr, wb}, new int[] {fl, ft, fr, fb});
                try {
                    act.getWindowManager().addView(st.root, lp);
                } catch (RuntimeException e) {
                    // e.g. WindowManager.BadTokenException while the activity is finishing.
                    finish(st.done, id, null);
                    return;
                }
                INLINE = st;
                edit.requestFocus();
                edit.post(new Runnable() {
                    @Override
                    public void run() {
                        InputMethodManager imm = (InputMethodManager) act.getSystemService(Context.INPUT_METHOD_SERVICE);
                        if (imm != null && INLINE == st) {
                            imm.showSoftInput(edit, InputMethodManager.SHOW_IMPLICIT);
                        }
                    }
                });
            }
        });
    }

    /** Moves the native field of {@code id} (see {@link #showInline} for the rects). */
    public static void moveInline(final long id, final int wl, final int wt, final int wr, final int wb,
            final int fl, final int ft, final int fr, final int fb) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                Inline st = INLINE;
                if (st == null || st.id != id) {
                    return;
                }
                st.place(new int[] {wl, wt, wr, wb}, new int[] {fl, ft, fr, fb});
                try {
                    st.act.getWindowManager().updateViewLayout(st.root, st.lp);
                } catch (RuntimeException e) {
                    st.end();
                }
            }
        });
    }

    /** Replaces the text of the native field of {@code id} (the app's "×" emptied it). */
    public static void setInlineText(final long id, final String text) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                Inline st = INLINE;
                if (st != null && st.id == id && !st.edit.getText().toString().equals(text)) {
                    st.edit.setText(text);
                    st.edit.setSelection(st.edit.getText().length());
                }
            }
        });
    }

    /** Ends typing in field {@code id}: its native field goes and sends its text as the result. */
    public static void hideInline(final long id) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                Inline st = INLINE;
                if (st != null && st.id == id) {
                    st.end();
                }
            }
        });
    }

    /** The keyboard's height over the app's window in pixels; written on the UI thread. */
    private static volatile int KEYBOARD;

    /**
     * The window's system bar and cutout insets (see {@link #insets}), or null before the
     * window has any; written on the UI thread, a new array each time.
     */
    private static volatile int[] INSETS;

    /**
     * Once at start-up, on the UI thread: sets the app window's keyboard mode, keeps
     * {@link #keyboard} and {@link #insets} up to date and ends typing when the activity
     * pauses.
     *
     * The app's window must never be moved or resized for the keyboard: the native field
     * is laid over a box at a place Rust worked out from it, so a shifted window would
     * leave it beside the box. From Android 11 the window is told to do nothing
     * (ADJUST_NOTHING) and the keyboard's height comes from its IME insets, which are
     * reported whatever that mode. Before Android 11 the height can only be read from the
     * window's visible frame, which ignores the keyboard under ADJUST_NOTHING, so the
     * window pans instead (ADJUST_PAN): a pan only scrolls the window's view tree, and
     * NativeActivity draws into its surface and reads touches from its own queue, past
     * that tree, so nothing on screen moves.
     */
    public static void init(final Activity act) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                final View decor = act.getWindow().getDecorView();
                decor.setOnApplyWindowInsetsListener(new View.OnApplyWindowInsetsListener() {
                    @Override
                    public WindowInsets onApplyWindowInsets(View v, WindowInsets wi) {
                        INSETS = systemInsets(wi);
                        if (Build.VERSION.SDK_INT >= 30) {
                            KEYBOARD = wi.isVisible(WindowInsets.Type.ime())
                                    ? wi.getInsets(WindowInsets.Type.ime()).bottom : 0;
                        }
                        return v.onApplyWindowInsets(wi);
                    }
                });
                // The insets the window already has, if it is attached.
                WindowInsets now = decor.getRootWindowInsets();
                if (now != null) {
                    INSETS = systemInsets(now);
                }
                if (Build.VERSION.SDK_INT >= 30) {
                    act.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_NOTHING);
                } else {
                    act.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_ADJUST_PAN);
                    decor.getViewTreeObserver().addOnGlobalLayoutListener(new ViewTreeObserver.OnGlobalLayoutListener() {
                        @Override
                        public void onGlobalLayout() {
                            Rect visible = new Rect();
                            decor.getWindowVisibleDisplayFrame(visible);
                            int[] at = new int[2];
                            decor.getLocationOnScreen(at);
                            int below = at[1] + decor.getHeight() - visible.bottom;
                            // Less than a sixth of the window is the navigation bar, not a keyboard.
                            KEYBOARD = below > decor.getHeight() / 6 ? below : 0;
                        }
                    });
                }
                act.getApplication().registerActivityLifecycleCallbacks(new Lifecycle());
            }
        });
    }

    /**
     * Ends typing when its activity pauses or goes (the native field holds the activity),
     * and closes the add dialogs of an activity that goes.
     */
    private static final class Lifecycle implements Application.ActivityLifecycleCallbacks {
        private static void end(Activity a) {
            if (INLINE != null && INLINE.act == a) {
                INLINE.end();
            }
        }

        /** Drafts the unsaved edits; the app may lose its process from here on. */
        private static void draft() {
            try {
                flushDraft();
            } catch (UnsatisfiedLinkError e) {
                // Not registered (the bridge failed to load): nothing to write with.
            }
        }

        @Override
        public void onActivityPaused(Activity a) {
            end(a);
            draft();
        }

        @Override
        public void onActivityStopped(Activity a) {
            end(a);
            draft();
        }

        @Override
        public void onActivityDestroyed(Activity a) {
            end(a);
            // Each reports "id:4" (closed), so Rust stops waiting for it, and the map no
            // longer keeps the dead activity.
            for (AddDialog st : new ArrayList<>(ADD.values())) {
                if (st.act != a) {
                    continue;
                }
                try {
                    if (st.dialog != null) {
                        st.dialog.dismiss();
                    }
                } catch (RuntimeException e) {
                    // Its window went with the activity.
                }
                st.close();
            }
        }

        @Override
        public void onActivityCreated(Activity a, Bundle b) {}

        @Override
        public void onActivityStarted(Activity a) {}

        @Override
        public void onActivityResumed(Activity a) {}

        @Override
        public void onActivitySaveInstanceState(Activity a, Bundle b) {}
    }

    /**
     * How far up from the bottom of the app's window the keyboard reaches, in pixels (0
     * while it is down); see {@link #init}. Safe from any thread.
     */
    public static int keyboard() {
        return KEYBOARD;
    }

    /** The id {@link #setAddRows} gets for a row that isn't an item. */
    private static final int NO_ID = Integer.MIN_VALUE;

    /** The open add dialogs by id; touched on the UI thread only. */
    private static final HashMap<Long, AddDialog> ADD = new HashMap<>();

    /** An open add dialog: its views, and the sprites read so far by file. */
    private static final class AddDialog {
        final Activity act;
        final Look look;
        final long id;
        final boolean[] done = {false};
        Dialog dialog;
        /** The labels last shown (a change scrolls the list to the top). */
        String[] labels;
        EditText edit;
        ScrollView scroll;
        LinearLayout list;
        TextView title;
        TextView hint;
        /** The "first 50 matches" note under the results; empty text hides it. */
        TextView note;
        final HashMap<String, Bitmap> sprites = new HashMap<>();

        AddDialog(Activity act, Look look, long id) {
            this.act = act;
            this.look = look;
            this.id = id;
        }

        /** Its close button (Done or Cancel), Back and a tap outside: "id:4", once. What was added stays added. */
        void close() {
            if (!done[0]) {
                done[0] = true;
                synchronized (RESULTS) {
                    RESULTS.add(id + ":4");
                }
            }
            if (ADD.get(id) == this) {
                ADD.remove(id);
            }
        }

        /** With an empty box the hint shows instead of the results. */
        void showHintOrList() {
            boolean empty = edit.getText().toString().trim().isEmpty();
            hint.setVisibility(empty ? View.VISIBLE : View.GONE);
            scroll.setVisibility(empty ? View.GONE : View.VISIBLE);
            note.setVisibility(empty || note.getText().length() == 0 ? View.GONE : View.VISIBLE);
        }

        /** The sprite in {@code path}, read once; null if there is none. */
        Bitmap sprite(String path) {
            if (path == null) {
                return null;
            }
            if (!sprites.containsKey(path)) {
                Bitmap b = null;
                try {
                    b = BitmapFactory.decodeFile(path);
                } catch (RuntimeException e) {
                    // Unreadable: no sprite.
                }
                sprites.put(path, b);
            }
            return sprites.get(path);
        }
    }

    /**
     * Opens an add dialog on the UI thread: a title, a text box with live typing and the
     * results under it (pushed by {@link #setAddRows}), filling the room from below the
     * status bar to above the keyboard, then Clear and {@code closeLabel} ("Done", the
     * primary button, where taps add; else a plain button, as Swaps' "Cancel", where a tap
     * picks and closes it); the app behind is dimmed.
     * With an empty box {@code hintText} shows instead of the results. Events
     * are queued for {@link #poll}: "id:2text" for every change of the box,
     * "id:3itemId:label" when a row is tapped (itemId empty for a row without one; the
     * dialog stays open), then exactly one "id:4" when its close button, Back or a tap outside closes
     * it, or "id:0" if it could not be opened. The keyboard's own Done only hides the
     * keyboard, so more of the results show; tapping the box brings it back.
     *
     * Sizes are in pixels, worked out by Rust from the app's scale: {@code ppp} is one
     * point, the text sizes are the app's ({@code textPx} the buttons' game face,
     * {@code bodyPx} the sans of the box, rows, hint and note), {@code widthPx} is the screen less the app's
     * side margin, {@code dim} is the backdrop's opacity, {@code edgeControl} and
     * {@code primaryFill} are the app's button border and primary fill (ARGB). A zero picks a default.
     * {@code fontsDir} holds the RuneScape fonts; empty, or a missing file, uses the
     * default typeface.
     */
    public static void showAddDialog(final Activity act, final long id, final String title, final String hintText,
            final String query, final String closeLabel, final String fontsDir, final float ppp, final float titlePx, final float textPx,
            final float bodyPx, final int widthPx, final int padPx, final int touchPx, final float dim, final int edgeControl,
            final int primaryFill) {
        act.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                // Typing in a field under it ends (keeping its text).
                if (INLINE != null) {
                    INLINE.end();
                }
                final Look look = new Look(act, fontsDir, ppp, titlePx, textPx, bodyPx, padPx, touchPx, edgeControl, primaryFill);
                final AddDialog st = new AddDialog(act, look, id);
                final LinearLayout panel = look.panel(act);
                final Dialog dialog = new Dialog(act) {
                    // A tap outside closes it like its close button; the app behind never gets it.
                    @Override
                    public boolean onTouchEvent(MotionEvent ev) {
                        if (ev.getAction() == MotionEvent.ACTION_DOWN && outside(panel, ev)) {
                            st.close();
                            dismiss();
                            return true;
                        }
                        return super.onTouchEvent(ev);
                    }
                };
                dialog.requestWindowFeature(Window.FEATURE_NO_TITLE);
                dialog.setCanceledOnTouchOutside(false);

                st.title = look.title(act, title);
                panel.addView(st.title, new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
                final EditText edit = look.field(act, query, title);
                st.edit = edit;
                LinearLayout.LayoutParams editLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                editLp.topMargin = look.gap;
                panel.addView(edit, editLp);

                // The results (or the hint) take all the height left above the buttons.
                FrameLayout body = new FrameLayout(act);
                LinearLayout.LayoutParams bodyLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f);
                bodyLp.topMargin = Math.round(8 * look.pt);
                panel.addView(body, bodyLp);
                st.scroll = new ScrollView(act);
                st.list = new LinearLayout(act);
                st.list.setOrientation(LinearLayout.VERTICAL);
                st.scroll.addView(st.list, new FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
                body.addView(st.scroll, new FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
                st.hint = new TextView(act);
                st.hint.setText(hintText);
                st.hint.setTextColor(MUTED);
                st.hint.setTypeface(look.sans);
                st.hint.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.sansSmall);
                body.addView(st.hint, new FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP));
                st.note = new TextView(act);
                st.note.setTextColor(MUTED);
                st.note.setTypeface(look.sans);
                st.note.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.sansSmall);
                LinearLayout.LayoutParams noteLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                noteLp.topMargin = look.gap;
                panel.addView(st.note, noteLp);
                st.showHintOrList();

                LinearLayout buttons = new LinearLayout(act);
                buttons.setOrientation(LinearLayout.HORIZONTAL);
                TextView clear = look.button(act, "Clear search", false);
                TextView closeButton = look.button(act, closeLabel, "Done".equals(closeLabel));
                // Clear at the start, the close button at the end.
                buttons.addView(clear);
                buttons.addView(new View(act), new LinearLayout.LayoutParams(0, 0, 1f));
                buttons.addView(closeButton);
                LinearLayout.LayoutParams rowLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                rowLp.topMargin = look.gap;
                panel.addView(buttons, rowLp);

                // A gap above and below the panel, within the window that fills the height.
                FrameLayout root = new FrameLayout(act);
                FrameLayout.LayoutParams panelLp = new FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
                panelLp.topMargin = look.gap;
                panelLp.bottomMargin = look.gap;
                root.addView(panel, panelLp);
                dialog.setContentView(root);

                clear.setOnClickListener(new View.OnClickListener() {
                    @Override
                    public void onClick(View v) {
                        // Stays open; the watcher sends the empty text.
                        edit.setText("");
                    }
                });
                closeButton.setOnClickListener(new View.OnClickListener() {
                    @Override
                    public void onClick(View v) {
                        st.close();
                        dialog.dismiss();
                    }
                });
                // Back ends here (its close button and a tap outside have already closed it).
                dialog.setOnDismissListener(new DialogInterface.OnDismissListener() {
                    @Override
                    public void onDismiss(DialogInterface d) {
                        st.close();
                    }
                });
                // Added after setText(query), so only the user's changes are sent.
                edit.addTextChangedListener(new Watcher() {
                    @Override
                    public void afterTextChanged(Editable s) {
                        st.showHintOrList();
                        live(st.done, id, s.toString());
                    }
                });
                edit.setOnEditorActionListener(new TextView.OnEditorActionListener() {
                    @Override
                    public boolean onEditorAction(TextView v, int actionId, KeyEvent event) {
                        // Only the keyboard goes, so more of the results show. The window
                        // no longer asks for it to be always shown (that would bring it back
                        // whenever the window regains focus); a tap on the box shows it.
                        dialog.getWindow().setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_UNCHANGED
                                | WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
                        InputMethodManager imm = (InputMethodManager) act.getSystemService(Context.INPUT_METHOD_SERVICE);
                        if (imm != null) {
                            imm.hideSoftInputFromWindow(edit.getWindowToken(), 0);
                        }
                        return true;
                    }
                });
                atTop(dialog, dim);
                st.dialog = dialog;
                ADD.put(id, st);
                try {
                    dialog.show();
                } catch (RuntimeException e) {
                    // e.g. WindowManager.BadTokenException while the activity is finishing:
                    // report it as never opened.
                    ADD.remove(id);
                    finish(st.done, id, null);
                    return;
                }
                dialog.getWindow().setLayout(
                        widthPx > 0 ? widthPx : ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT);
                edit.requestFocus();
            }
        });
    }

    /**
     * Replaces the rows of add dialog {@code id} (ignored once it closed): each row's
     * label, item id ({@link #NO_ID} for none), sprite file (null for none), whether it
     * shows a ✓ and its warning line under the label (null for none). Runs on the UI thread, after the dialog's own opening (both are posted
     * to the main looper in call order).
     *
     * The rows are updated in place, position by position, and views are only added or
     * removed when the count changes: an icon arriving or a ✓ never replaces the view
     * under a finger, so a tap in progress is not lost. {@code noteText} (Rust's, empty for
     * none) shows under the list while the box has text. When the labels change (a new
     * query) the list goes back to the top.
     */
    public static void setAddRows(final long id, final String[] labels, final int[] ids, final String[] icons,
            final String[] letters, final boolean[] ticked, final String[] notes, final String noteText) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                AddDialog st = ADD.get(id);
                if (st == null) {
                    return;
                }
                boolean newLabels = !Arrays.equals(st.labels, labels);
                st.labels = labels;
                // Rust's text, when the list is cut short at its limit; empty otherwise.
                st.note.setText(noteText == null ? "" : noteText);
                st.showHintOrList();
                while (st.list.getChildCount() > labels.length) {
                    st.list.removeViewAt(st.list.getChildCount() - 1);
                }
                while (st.list.getChildCount() < labels.length) {
                    st.list.addView(newRow(st));
                }
                for (int i = 0; i < labels.length; i++) {
                    bindRow(st, st.list.getChildAt(i), labels[i], ids[i], icons[i], letters[i], ticked[i], notes[i]);
                }
                if (newLabels) {
                    st.scroll.scrollTo(0, 0);
                }
            }
        });
    }

    /**
     * Replaces the title (also the box's hint, as at opening) and the empty-box hint of
     * add dialog {@code id} (ignored once it closed).
     */
    public static void setAddHeading(final long id, final String title, final String hintText) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                AddDialog st = ADD.get(id);
                if (st == null) {
                    return;
                }
                st.title.setText(title);
                st.edit.setHint(title);
                st.hint.setText(hintText);
            }
        });
    }

    /**
     * Closes add dialog {@code id} without reporting back: Rust dropped it (and forgot
     * its key, so anything it already queued reaches nothing).
     */
    public static void closeAddDialog(final long id) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                AddDialog st = ADD.get(id);
                if (st == null) {
                    return;
                }
                st.done[0] = true;
                ADD.remove(id);
                // The activity may be going away (its windows go with it).
                if (st.act.isDestroyed() || st.act.isFinishing() || st.dialog == null) {
                    return;
                }
                try {
                    st.dialog.dismiss();
                } catch (RuntimeException e) {
                    // e.g. IllegalArgumentException: the window is no longer attached.
                }
            }
        });
    }

    /** A result row's views and what it shows now (read by its click listener). */
    private static final class RowViews {
        ImageView sprite;
        /** The name's first letters, over the sprite's box while there is no sprite. */
        TextView letters;
        TextView name;
        /** A warning under the name (gone while the row has none). */
        TextView note;
        TextView tick;
        TextView id;
        String label;
        int itemId;
        String icon;
    }

    /**
     * An empty result row: the sprite (36x32 points, scaled without smoothing), the
     * name with its warning line under it, a ✓ and the id in muted text; at least 40 points (and a touch target) tall.
     * A tap queues "id:3itemId:label" for what the row shows at that moment, so a tap on
     * rows Rust has since replaced still finds its row there (or none).
     */
    private static View newRow(final AddDialog st) {
        Activity act = st.act;
        Look look = st.look;
        final RowViews rv = new RowViews();
        LinearLayout row = new LinearLayout(act);
        row.setTag(rv);
        row.setOrientation(LinearLayout.HORIZONTAL);
        row.setGravity(Gravity.CENTER_VERTICAL);
        row.setMinimumHeight(Math.max(look.touch, Math.round(40 * look.pt)));
        row.setPadding(0, 0, Math.round(6 * look.pt), 0);
        StateListDrawable bg = new StateListDrawable();
        bg.addState(new int[] {android.R.attr.state_pressed}, box(HOVER_FILL, HOVER_FILL, look.line, look.corner));
        bg.addState(new int[] {}, new ColorDrawable(Color.TRANSPARENT));
        row.setBackground(bg);
        row.setClickable(true);

        FrameLayout spriteBox = new FrameLayout(act);
        rv.sprite = new ImageView(act);
        rv.sprite.setScaleType(ImageView.ScaleType.FIT_CENTER);
        spriteBox.addView(rv.sprite, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        rv.letters = new TextView(act);
        rv.letters.setTextColor(MUTED);
        rv.letters.setTypeface(look.overlay);
        rv.letters.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.smallSize);
        rv.letters.setIncludeFontPadding(false);
        rv.letters.setGravity(Gravity.CENTER);
        spriteBox.addView(rv.letters, new FrameLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT));
        LinearLayout.LayoutParams spriteLp = new LinearLayout.LayoutParams(
                Math.round(36 * look.pt), Math.round(32 * look.pt));
        spriteLp.leftMargin = Math.round(4 * look.pt);
        spriteLp.rightMargin = Math.round(10 * look.pt);
        row.addView(spriteBox, spriteLp);

        rv.name = new TextView(act);
        rv.name.setTextColor(TEXT);
        rv.name.setTypeface(look.sans);
        rv.name.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.sansSize);
        rv.name.setIncludeFontPadding(false);
        rv.name.setSingleLine(true);
        rv.name.setEllipsize(TextUtils.TruncateAt.END);
        rv.note = new TextView(act);
        rv.note.setTextColor(WARNING);
        rv.note.setTypeface(look.sans);
        rv.note.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.sansSmall);
        rv.note.setIncludeFontPadding(false);
        rv.note.setSingleLine(true);
        rv.note.setEllipsize(TextUtils.TruncateAt.END);
        rv.note.setVisibility(View.GONE);
        LinearLayout text = new LinearLayout(act);
        text.setOrientation(LinearLayout.VERTICAL);
        text.setPadding(0, Math.round(4 * look.pt), 0, Math.round(4 * look.pt));
        text.addView(rv.name);
        LinearLayout.LayoutParams noteLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        noteLp.topMargin = Math.round(4 * look.pt);
        text.addView(rv.note, noteLp);
        row.addView(text, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        rv.tick = new TextView(act);
        // The default face: the RuneScape fonts have no ✓.
        rv.tick.setText("\u2713");
        rv.tick.setTextColor(SUCCESS);
        rv.tick.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.sansSize);
        LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        tLp.leftMargin = Math.round(8 * look.pt);
        row.addView(rv.tick, tLp);

        rv.id = new TextView(act);
        rv.id.setTextColor(MUTED);
        rv.id.setTypeface(look.sans);
        rv.id.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.sansSmall);
        rv.id.setIncludeFontPadding(false);
        LinearLayout.LayoutParams idLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        idLp.leftMargin = Math.round(8 * look.pt);
        row.addView(rv.id, idLp);

        row.setOnClickListener(new View.OnClickListener() {
            @Override
            public void onClick(View v) {
                RowViews now = (RowViews) v.getTag();
                if (st.done[0] || now.label == null) {
                    return;
                }
                String item = now.itemId == NO_ID ? "" : Integer.toString(now.itemId);
                synchronized (RESULTS) {
                    RESULTS.add(st.id + ":3" + item + ":" + now.label);
                }
            }
        });
        return row;
    }

    /**
     * Shows one row's label, id, ✓, note and sprite in {@code row}'s views (only what changed);
     * an item row without a sprite shows {@code letters} (Rust's, null for a row that
     * isn't an item) in its place.
     */
    private static void bindRow(AddDialog st, View row, String label, int itemId, String icon, String letters,
            boolean tick, String note) {
        RowViews rv = (RowViews) row.getTag();
        String noteShown = note == null ? "" : note;
        if (!noteShown.contentEquals(rv.note.getText())) {
            rv.note.setText(noteShown);
        }
        rv.note.setVisibility(note == null ? View.GONE : View.VISIBLE);
        if (!label.equals(rv.label)) {
            rv.name.setText(label);
        }
        if (itemId != rv.itemId || rv.label == null) {
            rv.id.setText(itemId == NO_ID ? "" : Integer.toString(itemId));
            rv.id.setVisibility(itemId == NO_ID ? View.GONE : View.VISIBLE);
        }
        rv.tick.setVisibility(tick ? View.VISIBLE : View.GONE);
        boolean sameIcon = icon == null ? rv.icon == null : icon.equals(rv.icon);
        if (!sameIcon || rv.label == null) {
            Bitmap b = st.sprite(icon);
            if (b != null) {
                BitmapDrawable d = new BitmapDrawable(st.act.getResources(), b);
                // Pixel art: scaled without smoothing.
                d.setFilterBitmap(false);
                rv.sprite.setImageDrawable(d);
            } else {
                rv.sprite.setImageDrawable(null);
            }
        }
        String shown = letters == null ? "" : letters;
        if (!shown.contentEquals(rv.letters.getText())) {
            rv.letters.setText(shown);
        }
        rv.letters.setVisibility(rv.sprite.getDrawable() == null ? View.VISIBLE : View.GONE);
        rv.label = label;
        rv.itemId = itemId;
        rv.icon = icon;
    }

    /**
     * Places {@code d} at the top of the screen, within the system bars and the cutout,
     * in the app's look: no Material card, the keyboard up, the app behind dimmed by
     * {@code dim} (the backdrop's opacity; Android dims in black, and the backdrop is
     * within a few levels of black). The window takes the whole height down to the
     * keyboard (its content keeps the gaps).
     */
    private static void atTop(Dialog d, float dim) {
        Window w = d.getWindow();
        w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
        w.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        w.setDimAmount(dim > 0 ? dim : DEFAULT_DIM);
        w.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE
                | WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE);
        WindowManager.LayoutParams lp = w.getAttributes();
        lp.gravity = Gravity.TOP | Gravity.CENTER_HORIZONTAL;
        lp.y = 0;
        if (Build.VERSION.SDK_INT >= 30) {
            // Laid out above the keyboard, so the list ends where the keyboard starts.
            lp.setFitInsetsTypes(WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout()
                    | WindowInsets.Type.ime());
        }
        w.setAttributes(lp);
        // Before API 30 a floating window is laid out within the status bar as
        // long as it isn't laid out in (or beyond) the screen.
        w.clearFlags(WindowManager.LayoutParams.FLAG_LAYOUT_IN_SCREEN
                | WindowManager.LayoutParams.FLAG_LAYOUT_NO_LIMITS);
    }

    /**
     * Whether {@code ev} (in the dialog window's coordinates) is outside {@code panel}. A
     * modal dialog window receives the taps around it, at coordinates past its bounds,
     * and those on its own margins around the panel.
     */
    private static boolean outside(View panel, MotionEvent ev) {
        int slop = ViewConfiguration.get(panel.getContext()).getScaledWindowTouchSlop();
        int[] at = new int[2];
        panel.getLocationInWindow(at);
        int x = (int) ev.getX();
        int y = (int) ev.getY();
        return x < at[0] - slop || y < at[1] - slop
                || x > at[0] + panel.getWidth() + slop || y > at[1] + panel.getHeight() + slop;
    }

    /** A {@link TextWatcher} that only needs {@code afterTextChanged}. */
    private abstract static class Watcher implements TextWatcher {
        @Override
        public void beforeTextChanged(CharSequence s, int start, int count, int after) {}

        @Override
        public void onTextChanged(CharSequence s, int start, int before, int count) {}
    }

    /** The app's look at the app's scale, in pixels (see {@link #showAddDialog}). */
    private static final class Look {
        final float pt;
        final int line;
        final float corner;
        final int pad;
        final int touch;
        final int gap;
        final float titleSize;
        /** The game words (buttons): RuneScape Plain's crisp size. */
        final float bodySize;
        /** The game face's small text (12 to the body's 15): item letters. */
        final float smallSize;
        /** Data and prose (fields, item names and ids, hints): the app's sans body size. */
        final float sansSize;
        /** The app's small sans (13 to the body's 15). */
        final float sansSmall;
        final Typeface bold;
        final Typeface plain;
        /** Data and prose: the system sans (the app's sans role). */
        final Typeface sans = Typeface.SANS_SERIF;
        /** Item overlays (a sprite's stand-in letters): the game's small face. */
        final Typeface overlay;
        /** The border of buttons and fields. */
        final int edgeControl;
        /** The primary button's fill. */
        final int primaryFill;

        Look(Activity act, String fontsDir, float ppp, float titlePx, float textPx, float bodyPx, int padPx, int touchPx,
                int edgeControlArgb, int primaryFillArgb) {
            edgeControl = edgeControlArgb != 0 ? edgeControlArgb : EDGE_CONTROL;
            primaryFill = primaryFillArgb != 0 ? primaryFillArgb : PRIMARY_FILL;
            pt = ppp > 0 ? ppp : act.getResources().getDisplayMetrics().density;
            line = Math.max(1, Math.round(pt));
            corner = 2 * pt;
            pad = padPx > 0 ? padPx : Math.round(16 * pt);
            touch = touchPx > 0 ? touchPx : Math.round(44 * pt);
            titleSize = titlePx > 0 ? titlePx : 16 * pt;
            bodySize = textPx > 0 ? textPx : 15 * pt;
            smallSize = bodySize * 12f / 15f;
            sansSize = bodyPx > 0 ? bodyPx : 15 * pt;
            sansSmall = sansSize * 13f / 15f;
            gap = Math.round(12 * pt);
            bold = font(fontsDir, "RuneScape-Bold-12.ttf", Typeface.DEFAULT_BOLD);
            plain = font(fontsDir, "RuneScape-Plain-12.ttf", Typeface.DEFAULT);
            overlay = font(fontsDir, "RuneScape-Plain-11.ttf", plain);
        }

        /** The dialog's panel: the app's panel fill and border, its inner margin. */
        LinearLayout panel(Activity act) {
            LinearLayout panel = new LinearLayout(act);
            panel.setOrientation(LinearLayout.VERTICAL);
            panel.setBackground(box(PANEL, BORDER, line, corner));
            panel.setPadding(pad, pad, pad, pad);
            return panel;
        }

        /** The title, with the app's hard 1px black shadow under titles. */
        TextView title(Activity act, String text) {
            TextView head = new TextView(act);
            head.setText(text);
            head.setTextColor(HEADING);
            head.setTypeface(bold);
            head.setTextSize(TypedValue.COMPLEX_UNIT_PX, titleSize);
            head.setIncludeFontPadding(false);
            head.setShadowLayer(0.01f, line, line, Color.BLACK);
            return head;
        }

        /** The text box: an inset well whose border turns accent while focused. */
        EditText field(Activity act, String initial, String hint) {
            EditText edit = new EditText(act);
            edit.setSingleLine(true);
            privateInput(edit, false, false);
            edit.setText(initial);
            edit.setSelection(edit.getText().length());
            edit.setHint(hint);
            edit.setTextColor(TEXT);
            edit.setHintTextColor(MUTED);
            edit.setHighlightColor(SELECTION);
            edit.setTypeface(sans);
            edit.setTextSize(TypedValue.COMPLEX_UNIT_PX, sansSize);
            edit.setIncludeFontPadding(false);
            edit.setMinHeight(touch);
            int inner = Math.round(8 * pt);
            edit.setPadding(inner, 0, inner, 0);
            StateListDrawable well = new StateListDrawable();
            well.addState(new int[] {android.R.attr.state_focused}, box(INSET, ACCENT, line, corner));
            well.addState(new int[] {}, box(INSET, edgeControl, line, corner));
            edit.setBackground(well);
            cursor(edit);
            return edit;
        }

        /** The app's text cursor: the accent, two lines wide, as tall as the text. */
        void cursor(EditText edit) {
            if (Build.VERSION.SDK_INT >= 29) {
                GradientDrawable cursor = new GradientDrawable();
                cursor.setColor(ACCENT);
                cursor.setSize(Math.max(2, 2 * line), Math.round(sansSize));
                edit.setTextCursorDrawable(cursor);
            }
        }

        /** A button: plain, or {@code primary} (the accent border, the heading ink). */
        TextView button(Activity act, String text, boolean primary) {
            return primary
                    ? AndroidUi.button(act, text, primaryFill, ACCENT, HEADING, plain, bodySize, line, corner, touch, pt)
                    : AndroidUi.button(act, text, SURFACE, edgeControl, LABEL, plain, bodySize, line, corner, touch, pt);
        }
    }

    /** The fonts read so far, by file; touched on the UI thread only. */
    private static final HashMap<String, Typeface> FONTS = new HashMap<>();

    /**
     * The font file {@code name} in {@code dir}, or {@code fallback} if it can't be
     * loaded. Read once: every tap on a field builds a {@link Look}.
     */
    private static Typeface font(String dir, String name, Typeface fallback) {
        if (dir == null || dir.isEmpty()) {
            return fallback;
        }
        File f = new File(dir, name);
        String path = f.getPath();
        Typeface cached = FONTS.get(path);
        if (cached != null) {
            return cached;
        }
        if (!f.isFile()) {
            return fallback;
        }
        try {
            Typeface t = Typeface.createFromFile(f);
            FONTS.put(path, t);
            return t;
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

    /** Queues the one result of field or dialog {@code id}: "id:1text", or "id:0" for null. */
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
     * Queues "id:2text" while field or dialog {@code id} is open, replacing its live text still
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

    /** The oldest queued event of a field or dialog, or null. */
    public static String poll() {
        synchronized (RESULTS) {
            return RESULTS.poll();
        }
    }

    /**
     * Puts {@code text} on the phone's clipboard (Settings' "Copy log"), on the UI thread,
     * then queues "id:5" (copied) or "id:6why" (not). Nothing it throws escapes: a
     * clipboard that refuses (a SecurityException on some builds, a binder failure) is an
     * answer, never a crash.
     */
    public static void copyText(final Activity act, final long id, final String text) {
        act.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                String why = null;
                try {
                    ClipboardManager cm = (ClipboardManager) act.getSystemService(Context.CLIPBOARD_SERVICE);
                    if (cm == null) {
                        why = "no clipboard";
                    } else {
                        cm.setPrimaryClip(ClipData.newPlainText("bankstander log", text));
                    }
                } catch (Throwable t) {
                    why = String.valueOf(t);
                }
                synchronized (RESULTS) {
                    RESULTS.add(why == null ? id + ":5" : id + ":6" + why);
                }
            }
        });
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
     * System bar + display cutout insets in pixels as {left, top, right, bottom}, or null
     * while the window has none yet. Safe from any thread: it returns a copy of what the
     * UI thread last read (see {@link #init}); View state is never touched here.
     */
    public static int[] insets() {
        int[] i = INSETS;
        return i == null ? null : i.clone();
    }

    /**
     * Starts the app afresh: a new Activity in a process that already ran one can't get a
     * window (the first one's event loop can't be made twice), so the launcher's activity
     * is started as a new task and this process ends; Android starts it in a new process.
     * Does not return.
     */
    public static void restart(Activity act) {
        Intent launch = act.getPackageManager().getLaunchIntentForPackage(act.getPackageName());
        if (launch != null && launch.getComponent() != null) {
            act.startActivity(Intent.makeRestartActivityTask(launch.getComponent()));
        }
        Runtime.getRuntime().exit(0);
    }

    /** The system bar + display cutout insets of {@code wi} (see {@link #insets}). */
    private static int[] systemInsets(WindowInsets wi) {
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
