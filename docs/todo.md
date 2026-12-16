# Todo

Active plan: [Whole-codebase review fixes (2026-12-16)](superpowers/plans/2026-12-16-review-fixes.md).
The findings are in [`reviews/2026-12-16-full-review.md`](reviews/2026-12-16-full-review.md);
the UX overhaul's decisions are in `superpowers/rulings/`. The per-task ledgers (reviews,
reports) are in `.superpowers/sdd/`, which git ignores.

## Review fixes (2026-12-16)

- [x] T1 Data safety: three-way Keep my edits, damage check, small data fixes
- [x] T2 One entry point for model edits; lighter drafts
- [x] T3 AccountsScreen split into a controller and the UI
- [x] T4 Check script and hook, tests, portability (Linux and macOS data folders)
- [x] T5 Docs match the app; clearer errors; data attribution

## Open

- [ ] Device checks on the phone (KernelSU Next): the APK starts from
  `bankstander-android`; drafts flush on pause; a hung root command ends the job with a
  timeout; the folder listing under mksh and toybox; Keep my edits after playing; Save,
  Copy settings and Restore on the root listing.
- [ ] R10 Clean the git history (the controller, after all merges).

## Done

Earlier plans, all complete (their plans are in `superpowers/plans/`): Bankstander
(2026-12-02), review fixes 2026-12-09 (R1 to R9) and 2026-12-14 (T1 to T15), and the UX
overhaul in six steps (2026-12-15 and 2026-12-16; specs in `superpowers/specs/`, decisions
in `superpowers/rulings/`). The specs describe the app as built.
