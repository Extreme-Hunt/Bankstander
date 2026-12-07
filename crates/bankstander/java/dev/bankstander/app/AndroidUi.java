package dev.bankstander.app;

import android.app.Activity;
import android.app.Dialog;
import android.content.Context;
import android.content.DialogInterface;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Color;
import android.graphics.Insets;
import android.graphics.Typeface;
import android.graphics.drawable.BitmapDrawable;
import android.graphics.drawable.ColorDrawable;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.StateListDrawable;
import android.os.Build;
import android.os.Handler;
import android.os.Looper;
import android.text.Editable;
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
import java.util.Arrays;
import java.util.HashMap;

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
    private static final int HOVER_FILL = 0xff3e3828;
    private static final int SUCCESS = 0xff86b46e;
    /** The primary button's fill (the app's PRIMARY_FILL). */
    private static final int PRIMARY_FILL = 0xff312920;
    /** The selection: the accent, see-through so the selected text stays readable. */
    private static final int SELECTION = 0x66cf8a3e;
    /** The dim when Rust sent none: the app's backdrop opacity (184 of 255). */
    private static final float DEFAULT_DIM = 0.72f;

    /**
     * Opens a text-input dialog on the UI thread, drawn in the app's look, at the top of
     * the screen below the status bar, dimming the app behind it like the app's own
     * dialogs (the results behind stay readable through the dim). Events are queued for
     * {@link #poll}: "id:2text" for every change while it is open (Clear included; a run
     * of them not yet polled keeps only the latest), then exactly one result: "id:1text"
     * with the box's text on OK, the keyboard's Done or a tap outside (the results behind
     * it show the typed text, so tapping away keeps it), or with the text from before it
     * opened on Cancel or Back; "id:0" only if it could not be opened.
     *
     * Sizes are in pixels, worked out by Rust from the app's scale: {@code ppp} is one
     * point, the text sizes are the app's, {@code widthPx} is the screen less the app's
     * side margin, {@code dim} is the backdrop's opacity. A zero picks a default.
     * {@code fontsDir} holds the RuneScape fonts; empty, or a missing file, uses the
     * default typeface.
     */
    public static void showTextInput(final Activity act, final long id, final String title, final String initial,
            final String fontsDir, final float ppp, final float titlePx, final float textPx,
            final int widthPx, final int padPx, final int touchPx, final float dim) {
        act.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                final boolean[] done = {false};
                final Look look = new Look(act, fontsDir, ppp, titlePx, textPx, padPx, touchPx);
                final LinearLayout panel = look.panel(act);
                final EditText[] box = {null};
                final Dialog dialog = new Dialog(act) {
                    // A tap outside keeps the typed text, like OK; Back still cancels.
                    // The tap only closes the dialog: the app behind never gets it.
                    @Override
                    public boolean onTouchEvent(MotionEvent ev) {
                        if (ev.getAction() == MotionEvent.ACTION_DOWN && outside(panel, ev) && box[0] != null) {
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

                panel.addView(look.title(act, title), new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT));
                final EditText edit = look.field(act, initial, title);
                box[0] = edit;
                LinearLayout.LayoutParams editLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                editLp.topMargin = look.gap;
                panel.addView(edit, editLp);

                LinearLayout buttons = new LinearLayout(act);
                buttons.setOrientation(LinearLayout.HORIZONTAL);
                buttons.setGravity(Gravity.END);
                TextView clear = look.button(act, "Clear", false);
                TextView cancel = look.button(act, "Cancel", false);
                TextView ok = look.button(act, "OK", true);
                // Clear on its own at the start; Cancel and OK together at the end.
                buttons.addView(clear);
                buttons.addView(new View(act), new LinearLayout.LayoutParams(0, 0, 1f));
                buttons.addView(cancel);
                LinearLayout.LayoutParams okLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                okLp.leftMargin = Math.round(8 * look.pt);
                buttons.addView(ok, okLp);
                LinearLayout.LayoutParams rowLp = new LinearLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT);
                rowLp.topMargin = look.gap;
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
                edit.addTextChangedListener(new Watcher() {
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
                atTop(dialog, look, dim, false);
                try {
                    dialog.show();
                } catch (RuntimeException e) {
                    // e.g. WindowManager.BadTokenException while the activity is finishing:
                    // no dialog, so report the request as cancelled instead of leaving it open.
                    finish(done, id, null);
                    return;
                }
                if (widthPx > 0) {
                    dialog.getWindow().setLayout(widthPx, ViewGroup.LayoutParams.WRAP_CONTENT);
                }
                edit.requestFocus();
            }
        });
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
        TextView hint;
        final HashMap<String, Bitmap> sprites = new HashMap<>();

        AddDialog(Activity act, Look look, long id) {
            this.act = act;
            this.look = look;
            this.id = id;
        }

        /** Done, Back and a tap outside: "id:4", once. What was added stays added. */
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
     * status bar to above the keyboard, then Clear and Done; the app behind is dimmed.
     * With an empty box a one-line {@code hintText} shows instead of the results. Events
     * are queued for {@link #poll}: "id:2text" for every change of the box,
     * "id:3itemId:label" when a row is tapped (itemId empty for a row without one; the
     * dialog stays open), then exactly one "id:4" when Done, Back or a tap outside closes
     * it, or "id:0" if it could not be opened. The keyboard's own Done only hides the
     * keyboard, so more of the results show; tapping the box brings it back. The look's
     * arguments are as for {@link #showTextInput}.
     */
    public static void showAddDialog(final Activity act, final long id, final String title, final String hintText,
            final String query, final String fontsDir, final float ppp, final float titlePx, final float textPx,
            final int widthPx, final int padPx, final int touchPx, final float dim) {
        act.runOnUiThread(new Runnable() {
            @Override
            public void run() {
                final Look look = new Look(act, fontsDir, ppp, titlePx, textPx, padPx, touchPx);
                final AddDialog st = new AddDialog(act, look, id);
                final LinearLayout panel = look.panel(act);
                final Dialog dialog = new Dialog(act) {
                    // A tap outside closes it like Done; the app behind never gets it.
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

                panel.addView(look.title(act, title), new LinearLayout.LayoutParams(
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
                st.hint.setTypeface(look.plain);
                st.hint.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.smallSize);
                st.hint.setSingleLine(true);
                st.hint.setEllipsize(TextUtils.TruncateAt.END);
                body.addView(st.hint, new FrameLayout.LayoutParams(
                        ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.TOP));
                st.showHintOrList();

                LinearLayout buttons = new LinearLayout(act);
                buttons.setOrientation(LinearLayout.HORIZONTAL);
                TextView clear = look.button(act, "Clear", false);
                TextView doneButton = look.button(act, "Done", true);
                // Clear at the start, Done at the end.
                buttons.addView(clear);
                buttons.addView(new View(act), new LinearLayout.LayoutParams(0, 0, 1f));
                buttons.addView(doneButton);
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
                doneButton.setOnClickListener(new View.OnClickListener() {
                    @Override
                    public void onClick(View v) {
                        st.close();
                        dialog.dismiss();
                    }
                });
                // Back ends here (Done and a tap outside have already closed it).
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
                atTop(dialog, look, dim, true);
                st.dialog = dialog;
                ADD.put(id, st);
                try {
                    dialog.show();
                } catch (RuntimeException e) {
                    // As for the text dialog: report it as never opened.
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
     * label, item id ({@link #NO_ID} for none), sprite file (null for none) and whether it
     * shows a ✓. Runs on the UI thread, after the dialog's own opening (both are posted
     * to the main looper in call order).
     *
     * The rows are updated in place, position by position, and views are only added or
     * removed when the count changes: an icon arriving or a ✓ never replaces the view
     * under a finger, so a tap in progress is not lost. When the labels change (a new
     * query) the list goes back to the top.
     */
    public static void setAddRows(final long id, final String[] labels, final int[] ids, final String[] icons,
            final boolean[] ticked) {
        new Handler(Looper.getMainLooper()).post(new Runnable() {
            @Override
            public void run() {
                AddDialog st = ADD.get(id);
                if (st == null) {
                    return;
                }
                boolean newLabels = !Arrays.equals(st.labels, labels);
                st.labels = labels;
                while (st.list.getChildCount() > labels.length) {
                    st.list.removeViewAt(st.list.getChildCount() - 1);
                }
                while (st.list.getChildCount() < labels.length) {
                    st.list.addView(newRow(st));
                }
                for (int i = 0; i < labels.length; i++) {
                    bindRow(st, st.list.getChildAt(i), labels[i], ids[i], icons[i], ticked[i]);
                }
                if (newLabels) {
                    st.scroll.scrollTo(0, 0);
                }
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
        TextView name;
        TextView tick;
        TextView id;
        String label;
        int itemId;
        String icon;
    }

    /**
     * An empty result row: the sprite (36x32 points, scaled without smoothing), the
     * name, a ✓ and the id in muted text; at least 40 points (and a touch target) tall.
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

        rv.sprite = new ImageView(act);
        rv.sprite.setScaleType(ImageView.ScaleType.FIT_CENTER);
        LinearLayout.LayoutParams spriteLp = new LinearLayout.LayoutParams(
                Math.round(36 * look.pt), Math.round(32 * look.pt));
        spriteLp.leftMargin = Math.round(4 * look.pt);
        spriteLp.rightMargin = Math.round(10 * look.pt);
        row.addView(rv.sprite, spriteLp);

        rv.name = new TextView(act);
        rv.name.setTextColor(TEXT);
        rv.name.setTypeface(look.plain);
        rv.name.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.bodySize);
        rv.name.setIncludeFontPadding(false);
        rv.name.setSingleLine(true);
        rv.name.setEllipsize(TextUtils.TruncateAt.END);
        row.addView(rv.name, new LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f));

        rv.tick = new TextView(act);
        // The default face: the RuneScape fonts have no ✓.
        rv.tick.setText("\u2713");
        rv.tick.setTextColor(SUCCESS);
        rv.tick.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.bodySize);
        LinearLayout.LayoutParams tLp = new LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
        tLp.leftMargin = Math.round(8 * look.pt);
        row.addView(rv.tick, tLp);

        rv.id = new TextView(act);
        rv.id.setTextColor(MUTED);
        rv.id.setTypeface(look.plain);
        rv.id.setTextSize(TypedValue.COMPLEX_UNIT_PX, look.smallSize);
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

    /** Shows one row's label, id, ✓ and sprite in {@code row}'s views (only what changed). */
    private static void bindRow(AddDialog st, View row, String label, int itemId, String icon, boolean tick) {
        RowViews rv = (RowViews) row.getTag();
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
        rv.label = label;
        rv.itemId = itemId;
        rv.icon = icon;
    }

    /**
     * Places {@code d} at the top of the screen, within the system bars and the cutout,
     * in the app's look: no Material card, the keyboard up, the app behind dimmed by
     * {@code dim} (the backdrop's opacity; Android dims in black, and the backdrop is
     * within a few levels of black). The text dialog sits a gap below the status bar and
     * the keyboard comes up below it; with {@code fill} the window takes the whole height
     * down to the keyboard (its content keeps the gaps).
     */
    private static void atTop(Dialog d, Look look, float dim, boolean fill) {
        Window w = d.getWindow();
        w.setBackgroundDrawable(new ColorDrawable(Color.TRANSPARENT));
        w.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND);
        w.setDimAmount(dim > 0 ? dim : DEFAULT_DIM);
        int soft = WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE;
        if (fill) {
            soft |= WindowManager.LayoutParams.SOFT_INPUT_ADJUST_RESIZE;
        }
        w.setSoftInputMode(soft);
        WindowManager.LayoutParams lp = w.getAttributes();
        lp.gravity = Gravity.TOP | Gravity.CENTER_HORIZONTAL;
        lp.y = fill ? 0 : look.gap;
        if (Build.VERSION.SDK_INT >= 30) {
            int fit = WindowInsets.Type.systemBars() | WindowInsets.Type.displayCutout();
            if (fill) {
                // Laid out above the keyboard, so the list ends where the keyboard starts.
                fit |= WindowInsets.Type.ime();
            }
            lp.setFitInsetsTypes(fit);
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

    /** The app's look at the app's scale, in pixels (see {@link #showTextInput}). */
    private static final class Look {
        final float pt;
        final int line;
        final float corner;
        final int pad;
        final int touch;
        final int gap;
        final float titleSize;
        final float bodySize;
        /** The app's small text (12 to the body's 15). */
        final float smallSize;
        final Typeface bold;
        final Typeface plain;

        Look(Activity act, String fontsDir, float ppp, float titlePx, float textPx, int padPx, int touchPx) {
            pt = ppp > 0 ? ppp : act.getResources().getDisplayMetrics().density;
            line = Math.max(1, Math.round(pt));
            corner = 2 * pt;
            pad = padPx > 0 ? padPx : Math.round(16 * pt);
            touch = touchPx > 0 ? touchPx : Math.round(44 * pt);
            titleSize = titlePx > 0 ? titlePx : 16 * pt;
            bodySize = textPx > 0 ? textPx : 15 * pt;
            smallSize = bodySize * 12f / 15f;
            gap = Math.round(12 * pt);
            bold = font(fontsDir, "RuneScape-Bold-12.ttf", Typeface.DEFAULT_BOLD);
            plain = font(fontsDir, "RuneScape-Plain-12.ttf", Typeface.DEFAULT);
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
            edit.setImeOptions(EditorInfo.IME_ACTION_DONE);
            edit.setText(initial);
            edit.setSelection(edit.getText().length());
            edit.setHint(hint);
            edit.setTextColor(TEXT);
            edit.setHintTextColor(MUTED);
            edit.setHighlightColor(SELECTION);
            edit.setTypeface(plain);
            edit.setTextSize(TypedValue.COMPLEX_UNIT_PX, bodySize);
            edit.setIncludeFontPadding(false);
            edit.setMinHeight(touch);
            int inner = Math.round(8 * pt);
            edit.setPadding(inner, 0, inner, 0);
            StateListDrawable well = new StateListDrawable();
            well.addState(new int[] {android.R.attr.state_focused}, box(INSET, ACCENT, line, corner));
            well.addState(new int[] {}, box(INSET, BORDER, line, corner));
            edit.setBackground(well);
            if (Build.VERSION.SDK_INT >= 29) {
                GradientDrawable cursor = new GradientDrawable();
                cursor.setColor(ACCENT);
                cursor.setSize(Math.max(2, 2 * line), Math.round(bodySize));
                edit.setTextCursorDrawable(cursor);
            }
            return edit;
        }

        /** A button: plain, or {@code primary} (the accent border and ink). */
        TextView button(Activity act, String text, boolean primary) {
            return primary
                    ? AndroidUi.button(act, text, PRIMARY_FILL, ACCENT, ACCENT_INK, plain, bodySize, line, corner, touch, pt)
                    : AndroidUi.button(act, text, SURFACE, BORDER, LABEL, plain, bodySize, line, corner, touch, pt);
        }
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
