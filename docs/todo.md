# Todo

Active plan: [Review fixes (2026-12-09)](superpowers/plans/2026-12-09-review-fixes.md).
The per-task ledgers (reviews, rulings, parked minors) are in `.superpowers/sdd/`, which
git ignores.

## Review fixes (2026-12-09)

- [x] R1 Safe file writes and root file access
- [x] R2 Sync operations correctness
- [x] R3 Editor session safety and app robustness
- [x] R4 One root shell per operation
- [x] R5 Performance and resource use
- [x] R6 Platform and supply chain
- [x] R7 Maintainability, dead code, docs, UX polish
- [ ] R8 Drafts of unsaved edits
- [ ] R9 Backup retention
- [ ] R10 Clean the git history (controller, after all merges)

## Bankstander (2026-12-02), done

[Plan](superpowers/plans/2026-12-02-bankstander.md). Tasks 1 to 13 and the added
tasks 12a to 12ab are complete and reviewed; the tag writes were checked in the game
(Task 13). The specs in `superpowers/specs/` describe the app as built.

## Review

R7: the editor's modules are crate-private (rustc reports dead code), `ui/sync.rs` and
`text_input.rs` are split, report wording has one owner, test seams are test-only, and
the README, `sync-folder.md` and this file match the app. Device checks still pending from
earlier tasks are listed in the ledgers (root shell under Magisk, IME insets).
