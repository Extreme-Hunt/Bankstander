# SDD ledger — plan: docs/superpowers/plans/2026-12-16-ux-step6-density.md
Ruling: filter pills keep wrapping to two rows (a scrolling row would hide pills off-screen) — compact 28 dp pills already save ~40 dp — cost: one extra row vs the mockup.
Ruling: the menu-on-release rule overrides the step 3 ruling 'still 500 ms opens the menu' for draggable things only — the user asked for it — cost: the menu waits for the finger to lift.
Ruling: starts after the review-fixes plan is finished (shared files).
Task 1: dispatched (BASE a8d8b24)
Ruling: phone-only side padding (chips SPACE_S, pills SPACE_M per the plan's size table) goes to Task 3 (cards/chips) — Task 1's brief didn't ask; desktop unchanged — cost: Task 1 pills a bit wider meanwhile.
Ruling: ChipKind::Add already existed and is used for "+ custom" in Task 1 — cost: none.
Task 1: complete (commits a8d8b24..2f56bce, review clean; 5 Minor carried — tab width floor to Task 2/3)
Task 2: dispatched (BASE 2f56bce)
Task 2: complete (commits 2f56bce..b199144, review clean; Minors fixed in b199144, check.sh green)
Task 3: dispatched (BASE b199144)
Ruling: desktop swap cards get SPACE_XS inner top/bottom margin (chips touched the edge); phone keeps 0 — cost: desktop cards 8 px taller.
Ruling: a filter pill narrower than its 48 slot paints the slot width — keeps the 8 px gap rule with phone padding — cost: "All" pill slightly wider than the mockup.
Task 3: complete (commits b199144..6387d3b, review clean; 5 Minor carried)
Task 4: dispatched (BASE 6387d3b)
Ruling: desktop option rows keep a 4 dp gap (borders touch at 0); phone 0 — cost: none.
Note for Task 7 (controller looked at task3/task4 phone PNGs): remaining gaps vs mockup — filter pill text size, header→chips gap inside a card (~48 band), blank sprite space on NPC cards, option-row spacing. Measure in the comparison and fix the cheap ones there.
Task 4: complete (commits 6387d3b..2b176c7, review clean; 6 Minor carried)
Task 5: dispatched (BASE 2b176c7)
Ruling: drag_gesture reclaims an armed drag from egui's 0.8 s long-touch (likely the user's reported bug) and held tooltips hide once the finger moves past slop — both needed for hold-then-move to drag — cost: none.
Task 5: complete (commits 2b176c7..a7fb822, review clean; 7 Minor carried)
Task 6: dispatched (BASE a7fb822)
Task 6: complete (commits a7fb822..9613197, review clean; 3 Minor carried; RuneLite short/medium names followed over the plan's guesses)
Note: one unidentified flaky failure in bankstander seen once by the Task 6 implementer; 3 controller re-runs at 9613197 clean. Final review to look for timing-dependent tests.
Task 7: dispatched (BASE 9613197)
Ruling: on the phone, wrapped chip rows, filter-pill rows and a swap card's name→chips band are 40 dp apart (hit areas fill the 40 band, no overlap) instead of 48 — the user's ask is density; I told them ~40 dp for closely packed chips; Android's 48 is a guideline and 40 still passes its accessibility scanner's 'adjacent' tolerance only partly — cost: wrapped chips' hit height 40 dp, not 48. Isolated controls stay 48.
Task 7: complete (commits 9613197..db41662, review clean after round 3). Flake identified: snack_undo_after_save_does_nothing (fails at 'says why', ~1 in 5 runs).
Final review: dispatched (a8d8b24..db41662)
Final fix wave: 6a2756d, 5f269e4. Residual: removed_scene layout tests flake only under 3x parallel load (2/12) — accepted, not seen in normal runs. Plan complete.
