# Device checklist

The checks no automated test here can make: the rooted phone (mksh, toybox, the root
manager, the Android lifecycle) and the real Windows window. Carry them out once per
release candidate, fill in the boxes, and record the outcome (see the end).

Before you start:

- Build the APK with `scripts/build-apk.sh`: it runs `scripts/check.sh --strict` first
  and stops if that fails (`--skip-check` leaves the gate out, only right after a green
  strict run of the same tree).
- Write the root scripts with `cargo test -p osrs-sync -- --ignored dump_root_scripts`
  (they land in `target/root-scripts/`).
- Write the review PNGs with `cargo test -p bankstander screenshots -- --ignored`
  (they land in `.superpowers/shots/`, git-ignored).

| | |
|---|---|
| Device | |
| Android version | |
| Root manager and version | |
| Date | |
| APK `BUILD_LABEL` (Settings, bottom) | |
| Desktop: Windows version, monitors | |

Each item says what to do, then what you should see. Tick the box when it matches; when
it doesn't, write what you saw under the item.

## Phone

1. **The APK starts with 16 KB pages.** Install the APK on a 16 KB-page device, or on a
   phone with the developer option "16 KB page size" turned on, and start it. Then
   install it on your own phone and start it there.
   *Expected:* both start to the Accounts screen; no "not 16 KB compatible" warning.
   - [ ] 16 KB-page device or option: ________
   - [ ] Your own phone

   Then roll back once: install the previous build's copy from `dist/` (README ›
   Install: `adb install -r -d dist/bankstander-<version>-<commit>.apk`), start it, then
   install this build again.
   *Expected:* both installs succeed (same key); Settings' build label names each
   build's version and commit; accounts, settings and drafts are kept.
   - [ ] Rolled back and forward: ________

2. **The root scripts parse under mksh.**
   `adb shell rm -rf /data/local/tmp/osrs-scripts` (a second push would nest the folder),
   `adb push target/root-scripts /data/local/tmp/osrs-scripts`, then
   `adb shell 'for f in /data/local/tmp/osrs-scripts/*.sh; do sh -n "$f" || echo BAD "$f"; done'`.
   *Expected:* it prints nothing.
   - [ ] Nothing printed

3. **stat speaks as the app expects.**
   `adb shell su -c 'touch /data/local/tmp/e; stat -c %F /data/local/tmp/e; stat -c %F /data/local/tmp/none'`.
   *Expected:* "regular file" or "regular empty file", then a line ending in
   "No such file or directory" (in English).
   - [ ] As expected. Exact lines: ________

4. **The flush is found once per run.** `adb logcat | grep "root writes flush with"`,
   then save one file in the app.
   *Expected:* one line per app run (and again after Check again), "root writes flush
   with …" naming a per-file method (an `fsync` or `dd`), not "sync (no per-file flush
   found)". The same line appears in Settings › Results ›
   Copy log. After the rename each write also flushes its folder (an `fsync` opens a
   folder; with `dd` or none, `sync`): no line "written, but its folder could not be
   flushed" in the log.
   - [ ] One line, method: ________
   - [ ] No "could not be flushed" line.

5. **Drafts flush on pause.** Open an account, make an edit, press Home, then
   `adb shell am kill dev.bankstander.app` and reopen the app.
   *Expected:* the draft of the edit is offered.
   - [ ] Offered

6. **A hung root command times out.** Clear the app's root grant in the root manager,
   start a job (Check again), and leave the root manager's prompt unanswered.
   *Expected:* the job ends with the timeout text, and the app stays usable.
   - [ ] Timeout text shown: ________
   - [ ] One grant prompt only: with the grant cleared, start the app and leave the root
     manager's prompt for more than 15 s before granting. The first shell is retried once
     then (A2), so a second prompt may stack on the first (final review M-6). Note
     whether it does: ________

7. **The listing works under mksh and toybox.** Open Accounts.
   *Expected:* both profiles (u0 and u10) are listed, with their accounts' names.
   - [ ] Both profiles listed

8. **Keep my edits after playing.** Open an account, make an edit, play the game
   (change a setting there too), quit it, come back and press Save; choose "Keep my
   edits".
   *Expected:* the toast "The game changed … too. Your edits are kept; the game's other
   changes are kept as well.", and the game file holds both the game's change and your
   edit.
   - [ ] Merged toast; file correct

9. **Save, Copy settings and Restore on the root listing.** Save one account. Copy its
   settings to another (untick one of the files under "Copy:"). Restore a backup.
   *Expected:* Settings › Results shows each run with the files it wrote; a backup was
   taken before each write (Backups list); the unticked file was not copied.
   - [ ] Save
   - [ ] Copy settings, per-file ticks honoured
   - [ ] Restore

9b. **Back up now and a partial restore.** On an account's card, ⋯ › Back up now; then
    open its Backups list, press Back up now at the top, tap the newest time, untick
    `entryswaps.dat` and Restore. Try Back up now once with the game running.
    *Expected:* "Backed up (N files)" each time (N = the files the account has): a toast
    from ⋯; in the list, which stays open, under the button, with the new set at the top; the restore puts back only the ticked files (Results
    lists them) after a set of all the game files; with the game running, "Not backed up:
    the game is running" and no new set.
    - [ ] Back up now (⋯ and list)
    - [ ] Restore of the ticked files only
    - [ ] Refused while running

10. **Copy log.** Settings › Results › Copy log, then paste into a messenger or a notes
    app.
    *Expected:* the button says "Copied the last N lines." and the paste holds the log's
    last lines, newest last.
    - [ ] Pasted; note said: ________

11. **The phone's log file.** After a run, `adb shell su -c 'ls -l /data/user/0/dev.bankstander.app/no_backup/log.txt'`
    and `adb logcat | grep -i osrs`; then Clear cache (as in 12) and list it again.
    *Expected:* `log.txt` exists and grows, and is still there after Clear cache; logcat
    still shows the app's lines.
    - [ ] log.txt there, and kept by Clear cache
    - [ ] logcat still works

12. **Settings survive "Clear cache" and a reinstall.** With a removed account, Keep
    backups set, a font and an Interface size picked, install this APK over the last one
    and start it once. Then
    `adb shell su -c 'cat /storage/emulated/0/Documents/bankstander/settings.txt; ls /data/user/0/dev.bankstander.app/no_backup'`.
    Change the font, wait two seconds, then Android Settings › Apps › Bankstander ›
    Storage › Clear cache, and reopen. Then uninstall the app, install the APK again and
    open it (grant root).
    *Expected:* `settings.txt` holds `keep_backups`, the `removed_account` lines and the
    `phone.` Display keys; `no_backup/settings-start.txt` (the start-up copy) holds only
    the `phone.` Display keys. After Clear cache the very first
    frame already has your font and Interface size (Clear cache keeps the start-up copy);
    only after the reinstall may the first frame show the default font for a moment,
    until the accounts are read. Afterwards the font, the Interface size, Keep backups
    and the removed accounts are as you set them, and the last account opens.
    - [ ] In settings.txt
    - [ ] Start-up copy present, `phone.` Display keys only
    - [ ] Kept by Clear cache, no flash of the default font
    - [ ] Kept by a reinstall
    - [ ] Exit timing: change the font, then within one second swipe the app away from
      Recents. No "isn't responding" dialog; reopened, the new font is in use (the pause
      started the write, which finishes after the window is gone).

13. **Interface size 125 % on the phone.** Settings › Display › Interface size 125 %,
    then visit Accounts, Swaps (a line open), Bank, Ground items and Settings.
    *Expected:* no clipped or overlapping controls; every button reachable. Interface
    size offers 100, 110 and 125 % (the steps that leave at least 320 pt wide). Turned to
    landscape it offers the same (no step that leaves under 270 pt tall: 150 % would
    leave about 245 pt under the status and navigation bars), and 125 % stays: the size
    never jumps on turning or at start, not even for a moment. On the open account's card
    the name is whole ("editing" and the change pill under it when there is no room).
    - [ ] No clipping
    - [ ] Landscape offers the same steps and keeps 125 %, no jump while turning
    - [ ] Licences (Settings, at the foot) opens without a visible stall (under 0.5 s)
      and scrolls smoothly to the end

14. **A drag on the ≡ handle.** Open a swap line's editor, hold an option's ≡ still for
    a moment (the default hold, 250 ms; the handles have no setting of their own), then
    move it.
    *Expected:* the row lifts once the hold is reached and follows the finger at once,
    with no further delay; moving before the hold scrolls instead; held and let go
    without moving, it opens the option's menu; a quick tap only closes a menu that is
    open.
    - [ ] Drag starts once held: ________

15. **The keyboard suggests and learns nothing.** Type a misspelt word in Swaps' search,
    a tag name and a dialog's field (with Gboard's suggestions and personalisation on).
    *Expected:* no suggestion strip words and no autocorrect; the hold-before-dragging
    field keeps the number keyboard; the word is not offered later in other apps.
    - [ ] No suggestions or autocorrect
    - [ ] Number field numeric

## Desktop (Windows)

16. **Default interface size and resizing** (egui-winit's monitor size; see `Display`
    and `Display::ui_scale` in `app.rs`). With Interface size never picked (no
    `pc.ui_scale=` line in the backups folder's `settings.txt`):
    - [ ] On a 2560 px wide monitor at Windows scale 100 %: the default is 125 %.
    - [ ] The same monitor at 125 %: the default is 100 %.
    - [ ] Start maximized: the default is the same as above (not decided from the
      restored size).
    - [ ] Drag the window's width across 2200 pt both ways: the size doesn't change, and
      no black band appears.
    - [ ] Maximize and restore: no black band; the size doesn't change.
    - [ ] Move the window to a second monitor (another scale if you have one): it redraws
      cleanly; the size doesn't change.

17. **Look at the review PNGs** in `.superpowers/shots/` (written as in "Before you
    start"). No test compares them: colours, fonts and icons are checked here only.
    *Expected:* nothing clipped, text in the chosen font, icons in place, colours as in
    the app.
    - [ ] Looked at; anything odd: ________

18. **Game folder on Windows** (Settings › Game folder). *Expected:* "Auto:" names
    `%LOCALAPPDATA%\Jagex\Old School Runescape`; the PC accounts are listed.
    - [ ] Auto names the client's folder; PC accounts listed
    - [ ] Choose game folder… on an empty folder: refused, says why; nothing changes
    - [ ] Choose game folder… on `users\<id>`: the client's folder is used; Use Auto goes back

## Desktop (Linux, macOS)

Not yet run on either (the builds are checked on Windows only). On each:

19. **Build and start.** `cargo run -p bankstander` (README › Desktop › Linux / macOS).
    *Expected:* the window opens and draws; Choose… opens the desktop's folder picker.
    - [ ] Linux (X11 or Wayland: ________)
    - [ ] macOS

20. **Game folder found.** With the official client installed and logged in once
    (Linux: Steam/Proton, Wine, Lutris or Bolt: ________). *Expected:* Settings › Game
    folder "Auto:" names it and the PC accounts are listed; if not, Choose game folder…
    on it works. Write down the real path for README › Where the app finds the game.
    - [ ] Linux: found by Auto / chosen (path: ________)
    - [ ] macOS: found by Auto / chosen (path: ________)

21. **Writes refused while the client runs.** Start the client, then Back up now and
    Save on a PC account. *Expected:* "Refused: The game is running; close it first".
    Write down the process name (`ps -eo comm,args | grep -i osclient` on Linux,
    `ps -axo comm,args` on macOS) if it is not refused.
    - [ ] Linux refused (process name: ________)
    - [ ] macOS refused (process name: ________)

## Record the outcome

Record the outcome in README › Known limits (device, Android, root manager, date).
