# UI/UX review brief — bankstander

## The product
`bankstander` is a settings editor for the Old School RuneScape (OSRS) game client. It reads and
writes the game's own settings files for each Jagex account:
- `entryswaps.dat` / `entryswapsalt.dat`: **menu entry swaps** (which right-click option becomes
  the left-click default for an item/NPC/object; "Swaps" screen),
- `preferences2.dat`: **bank tags / tag tab layouts** ("Bank" screen) and **ground item**
  highlight/hide lists ("Ground items" screen).
The **Sync** screen manages where those files come from and go to: one "open for editing" copy,
Save/Discard of unsaved edits, accounts (Game folder, "Copy in current/", Remove…, Delete…),
backups and retention, and on the phone Pull / Push between the game's folder and a sync folder.

It was built **mobile first**: the main user runs it on an Android phone (rooted, editing the
game's files directly), and the same egui (Rust immediate-mode GUI, egui 0.35) app runs on
Windows desktop, where it edits a folder (no Pull/Push; "Open Folder…" instead). The user is
an OSRS player who knows the game well; RuneScape look-and-feel (brown/gold theme, RuneScape
pixel fonts built from the game cache) is intentional.

The user's question: review the UI and UX; where things could be designed better, come with
different proposals; the app was made mobile first — should desktop be displayed differently,
or does that depend on a ground-up redesign?

## Material
- Screenshots (rendered by the app's own headless test harness with generic test data):
  a scratch folder outside the repo (not committed: they contain game art). They were rendered by a
  temporary `ux_review_screenshots` test built on `app_layout_tests.rs` helpers.
  Names: `<size>-<nn>-<scene>.png`, sizes:
  `phone` (412x915 dp at 2.625x, the user's phone, portrait),
  `phone-landscape` (915x412 dp), `laptop` (1280x800 at 1x), `desktop` (1536x864 dp at 1.25x).
  Scenes: 01 sync, 01b sync scrolled (phone), 02 save confirm, 03 push dialog (phone),
  04 push confirm (phone), 05 swaps, 06 swaps edit mode, 07 swaps guided add, 08 bank,
  09 bank item panel, 10 bank add items, 11 ground items, 12 ground add.
  Caveats: grey cells showing a **number** are items whose icons the test environment did not
  download (in the real app, icons load); account names like "Wwwwwwwwwwww Wwwwwwww 6789" are
  deliberately long test names; a mouse cursor may appear in desktop shots.
- Code (read freely, do NOT modify anything): `crates/bankstander/src/` — `app.rs` (screens,
  top bar, layout per screen), `ui/` (`sync/`, `swaps.rs`, `bank/`, `ground.rs`, `picker.rs`,
  `widgets.rs`, `theme.rs`, `insets.rs`), `add_dialog.rs`, `text_input.rs`.
  Paths are relative to the repo root.
- Design intent: `docs/superpowers/specs/2026-12-02-bankstander-design.md`,
  `...-theme-design.md`, `...-accounts-design.md`.

## Rules
- Read-only: no code edits, no commits, never launch the GUI app, no OS-level input.
- Ground every finding in a screenshot (name it) or code (`file:line`).
- Rate each finding: **High** (users get confused, make mistakes or lose time), **Medium**,
  **Low** (polish).
- Proposals: concrete enough to picture (a short ASCII sketch is welcome), with trade-offs and
  rough effort (S/M/L) in this egui codebase.
