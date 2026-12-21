# bankstander UI/UX review: screenshot catalogue

Source: worktree `editor-design` @ 7304458 (= main). All rendered headless with egui_kittest + wgpu (no GUI app launched).
Fonts: `rs` = RuneScape fonts built in BANKSTANDER_FONTS (<job-tmp>/rsfonts); `noto` = bundled Noto Sans.
Phone shots are 412x915 dp (or 360x800 / 915x412) at 2.625 px/pt unless the size column says otherwise; desktop shots at 1.0 px/pt. `-ppp125` = 1536x864 pt at 1.25 (1920x1080 px, Windows 125 %); `-iface<N>` / `Interface size N%` = the app's own Interface size setting.
Item list and icons: read from this PC's existing cache (%LOCALAPPDATA%/bankstander/cache/items.json and item-icons/, copied to a temp folder, nothing downloaded). Items whose sprite is not in that cache show two-letter initials (e.g. `Rt`, `Ds`) instead of a sprite. The bank-full-tag scenes use the tests' small fixture item list, so their tag icons are `?` and items are `Ra`, and the account chip shows the temp folder path.
Accounts are in-memory fixtures (four accounts, two with deliberately long `Wwww…` names); the u0 fixture game files.
Names: `<screen>-<state>-<platform>-<WxH>-<font>`; `-takeN` = the same scene from a different test (see the test column). States tagged `legacy` come from older tests at 1000x720 / 420x900@2 (a folder session, not an account).
Tests: existing `#[ignore]` screenshot tests (run with `cargo test -p bankstander --lib -- --ignored`, written to the worktree's git-ignored .superpowers/shots), plus `scratch uxshots_tests`: a temporary test module compiled in a `git archive` copy of the repo outside version control (<job-tmp>/ux-review/scratch, deleted afterwards), using the repo's own test helpers with a size/ppp/font override. No tracked file was edited.

| file | screen | state | size | pixels | font | produced by |
|---|---|---|---|---|---|---|
| accounts-account-open-details-desktop-1280x800-rs.png | accounts | account-open-details | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| accounts-account-open-details-desktop-1536x864-rs.png | accounts | account-open-details | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| accounts-account-open-details-phone-412x915-rs.png | accounts | account-open-details | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| accounts-account-open-details-phone-landscape-915x412-rs.png | accounts | account-open-details | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| accounts-card-menu-desktop-1280x800-rs.png | accounts | card-menu | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-card-menu-desktop-1920x1080-noto.png | accounts | card-menu | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| accounts-card-menu-desktop-1920x1080-rs.png | accounts | card-menu | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-card-menu-phone-360x800-rs.png | accounts | card-menu | 360x800 | 945x2100px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-card-menu-phone-412x915-noto.png | accounts | card-menu | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| accounts-card-menu-phone-412x915-rs.png | accounts | card-menu | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-card-menu-phone-landscape-915x412-rs.png | accounts | card-menu | 915x412 | 2402x1082px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-delete-dialog-desktop-1920x1080-rs.png | accounts | delete-dialog | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-delete-dialog-phone-412x915-rs.png | accounts | delete-dialog | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-delete-dialog-ticked-desktop-1920x1080-rs.png | accounts | delete-dialog-ticked | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-delete-dialog-ticked-phone-412x915-rs.png | accounts | delete-dialog-ticked | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-empty-no-accounts-desktop-1920x1080-rs.png | accounts | empty-no-accounts | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-empty-no-accounts-phone-412x915-rs.png | accounts | empty-no-accounts | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-folder-session-after-results-scroll-legacy-desktop-1000x720-noto.png | accounts | folder-session-after-results-scroll-legacy | 1000x720 | 1000x720px | noto | app_ui_tests::screenshots |
| accounts-folder-session-legacy-desktop-1000x720-noto.png | accounts | folder-session-legacy | 1000x720 | 1000x720px | noto | app_ui_tests::screenshots |
| accounts-folder-session-legacy-desktop-1000x720-rs.png | accounts | folder-session-legacy | 1000x720 | 1000x720px | rs | app_ui_tests::font_shots_needs_env |
| accounts-folder-session-legacy-phone-420x900-noto.png | accounts | folder-session-legacy | 420x900 | 840x1800px | noto | app_ui_tests::screenshots |
| accounts-folder-session-legacy-phone-420x900-rs.png | accounts | folder-session-legacy | 420x900 | 840x1800px | rs | app_ui_tests::font_shots_needs_env |
| accounts-font-build-failed-legacy-desktop-1000x720-rs.png | accounts | font-build-failed-legacy | 1000x720 | 1000x720px | rs | app_ui_tests::font_shots_needs_env |
| accounts-font-build-failed-legacy-phone-420x900-rs.png | accounts | font-build-failed-legacy | 420x900 | 840x1800px | rs | app_ui_tests::font_shots_needs_env |
| accounts-home-cards-after-copy-iface110-phone-360x800-rs.png | accounts | home-cards-after-copy | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| accounts-home-cards-after-copy-iface110-phone-landscape-800x360-rs.png | accounts | home-cards-after-copy | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| accounts-home-cards-after-copy-iface125-phone-360x800-rs.png | accounts | home-cards-after-copy | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| accounts-home-cards-after-copy-phone-360x800-rs.png | accounts | home-cards-after-copy | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| accounts-home-four-accounts-desktop-1280x800-rs.png | accounts | home-four-accounts | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| accounts-home-four-accounts-desktop-1536x864-rs.png | accounts | home-four-accounts | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| accounts-home-four-accounts-fitcheck-phone-412x915-rs.png | accounts | home-four-accounts | 412x915 | 1082x2402px | rs | layout_tests::fit_screenshots |
| accounts-home-four-accounts-fitcheck-phone-landscape-915x412-rs.png | accounts | home-four-accounts | 915x412 | 2402x1082px | rs | layout_tests::fit_screenshots |
| accounts-home-four-accounts-phone-412x915-rs.png | accounts | home-four-accounts | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| accounts-home-four-accounts-phone-landscape-915x412-rs.png | accounts | home-four-accounts | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| accounts-home-four-long-names-phone-412x915-rs.png | accounts | home-four-long-names | 412x915 | 1082x2402px | rs | layout_tests::accounts_screenshots |
| accounts-home-open-account-iface110-phone-360x800-rs.png | accounts | home-open-account | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| accounts-home-open-account-iface110-phone-landscape-800x360-rs.png | accounts | home-open-account | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| accounts-home-open-account-iface125-phone-360x800-rs.png | accounts | home-open-account | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| accounts-home-open-account-phone-360x800-rs.png | accounts | home-open-account | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| accounts-home-several-desktop-1280x800-rs.png | accounts | home-several | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-home-several-desktop-1920x1080-noto.png | accounts | home-several | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| accounts-home-several-desktop-1920x1080-rs.png | accounts | home-several | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-home-several-phone-360x800-rs.png | accounts | home-several | 360x800 | 945x2100px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-home-several-phone-412x915-noto.png | accounts | home-several | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| accounts-home-several-phone-412x915-rs.png | accounts | home-several | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-home-several-phone-landscape-915x412-rs.png | accounts | home-several | 915x412 | 2402x1082px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-no-pc-client-desktop-1280x800-noto.png | accounts | no-pc-client | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| accounts-no-pc-client-desktop-1280x800-rs.png | accounts | no-pc-client | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-no-pc-client-desktop-1920x1080-noto.png | accounts | no-pc-client | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| accounts-no-pc-client-desktop-1920x1080-rs.png | accounts | no-pc-client | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-no-root-phone-360x800-rs.png | accounts | no-root | 360x800 | 945x2100px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-no-root-phone-412x915-rs.png | accounts | no-root | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-open-account-details-1change-desktop-1280x800-rs.png | accounts | open-account-details-1change | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-open-account-details-1change-desktop-1920x1080-rs.png | accounts | open-account-details-1change | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-open-account-details-1change-phone-412x915-rs.png | accounts | open-account-details-1change | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-opened-lands-on-swaps-desktop-1280x800-rs.png | accounts | opened-lands-on-swaps | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-opened-lands-on-swaps-desktop-1920x1080-rs.png | accounts | opened-lands-on-swaps | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-opened-lands-on-swaps-phone-412x915-rs.png | accounts | opened-lands-on-swaps | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-read-error-desktop-1920x1080-rs.png | accounts | read-error | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| accounts-read-error-phone-412x915-rs.png | accounts | read-error | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| backups-backups-list-backed-up-desktop-1920x1080-rs.png | backups | backups-list-backed-up | 1920x1080 | 1920x1080px | rs | backups_tests::snapshots_screenshots |
| backups-backups-list-backed-up-phone-412x915-rs.png | backups | backups-list-backed-up | 412x915 | 1082x2402px | rs | backups_tests::snapshots_screenshots |
| backups-backups-list-desktop-1920x1080-rs.png | backups | backups-list | 1920x1080 | 1920x1080px | rs | backups_tests::snapshots_screenshots |
| backups-backups-list-phone-412x915-rs.png | backups | backups-list | 412x915 | 1082x2402px | rs | backups_tests::snapshots_screenshots |
| backups-backups-list-running-desktop-1920x1080-rs.png | backups | backups-list-running | 1920x1080 | 1920x1080px | rs | backups_tests::snapshots_screenshots |
| backups-backups-list-running-phone-412x915-rs.png | backups | backups-list-running | 412x915 | 1082x2402px | rs | backups_tests::snapshots_screenshots |
| backups-restore-one-unticked-desktop-1920x1080-rs.png | backups | restore-one-unticked | 1920x1080 | 1920x1080px | rs | backups_tests::snapshots_screenshots |
| backups-restore-one-unticked-phone-412x915-rs.png | backups | restore-one-unticked | 412x915 | 1082x2402px | rs | backups_tests::snapshots_screenshots |
| backups-restore-ticks-desktop-1920x1080-rs.png | backups | restore-ticks | 1920x1080 | 1920x1080px | rs | backups_tests::snapshots_screenshots |
| backups-restore-ticks-phone-412x915-rs.png | backups | restore-ticks | 412x915 | 1082x2402px | rs | backups_tests::snapshots_screenshots |
| bank-add-items-picker-iface110-phone-360x800-rs.png | bank | add-items-picker | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| bank-add-items-picker-iface110-phone-landscape-800x360-rs.png | bank | add-items-picker | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| bank-add-items-picker-iface125-phone-360x800-rs.png | bank | add-items-picker | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| bank-add-items-picker-phone-360x800-rs.png | bank | add-items-picker | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| bank-add-items-picker-ranarr-fitcheck-phone-412x915-rs.png | bank | add-items-picker-ranarr | 412x915 | 1082x2402px | rs | layout_tests::fit_screenshots |
| bank-add-items-picker-ranarr-fitcheck-phone-landscape-915x412-rs.png | bank | add-items-picker-ranarr | 915x412 | 2402x1082px | rs | layout_tests::fit_screenshots |
| bank-add-items-picker-ranarr-legacy-phone-420x900-rs.png | bank | add-items-picker-ranarr-legacy | 420x900 | 840x1800px | rs | bank_tests::bank_screenshots |
| bank-add-picker-full-tag-phone-412x915-rs.png | bank | add-picker-full-tag | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-below-row-10-warning-desktop-1920x1080-rs.png | bank | below-row-10-warning | 1920x1080 | 1920x1080px | rs | bank_tests::below_row_10_screenshots |
| bank-below-row-10-warning-phone-412x915-rs.png | bank | below-row-10-warning | 412x915@2.0 | 824x1830px | rs | bank_tests::below_row_10_screenshots |
| bank-full-tag-80-items-desktop-1920x1080-rs.png | bank | full-tag-80-items | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-full-tag-80-items-phone-412x915-rs.png | bank | full-tag-80-items | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-full-tag-add-refused-desktop-1920x1080-rs.png | bank | full-tag-add-refused | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-full-tag-add-refused-phone-412x915-rs.png | bank | full-tag-add-refused | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-grid-desktop-1280x800-rs.png | bank | grid | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| bank-grid-desktop-1536x864-rs.png | bank | grid | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| bank-grid-desktop-1920x1080-noto.png | bank | grid | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| bank-grid-desktop-1920x1080-rs.png | bank | grid | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-grid-fitcheck-phone-412x915-rs.png | bank | grid | 412x915 | 1082x2402px | rs | layout_tests::fit_screenshots |
| bank-grid-fitcheck-phone-landscape-915x412-rs.png | bank | grid | 915x412 | 2402x1082px | rs | layout_tests::fit_screenshots |
| bank-grid-iface110-phone-360x800-rs.png | bank | grid | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| bank-grid-iface110-phone-landscape-800x360-rs.png | bank | grid | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| bank-grid-iface125-phone-360x800-rs.png | bank | grid | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| bank-grid-interface-100pct-desktop-1920x1080-noto.png | bank | grid-interface-100pct | 1920x1080 (Interface size 100%) | 1920x1080px | noto | adaptive_tests::followups_screenshots |
| bank-grid-interface-100pct-desktop-1920x1080-rs.png | bank | grid-interface-100pct | 1920x1080 (Interface size 100%) | 1920x1080px | rs | adaptive_tests::followups_screenshots |
| bank-grid-interface-100pct-desktop-2560x1440-noto.png | bank | grid-interface-100pct | 2560x1440 (Interface size 100%) | 2560x1440px | noto | adaptive_tests::followups_screenshots |
| bank-grid-interface-100pct-desktop-2560x1440-rs.png | bank | grid-interface-100pct | 2560x1440 (Interface size 100%) | 2560x1440px | rs | adaptive_tests::followups_screenshots |
| bank-grid-interface-125pct-desktop-1920x1080-noto.png | bank | grid-interface-125pct | 1920x1080 (Interface size 125%) | 1920x1080px | noto | adaptive_tests::followups_screenshots |
| bank-grid-interface-125pct-desktop-1920x1080-rs.png | bank | grid-interface-125pct | 1920x1080 (Interface size 125%) | 1920x1080px | rs | adaptive_tests::followups_screenshots |
| bank-grid-interface-125pct-desktop-2560x1440-noto.png | bank | grid-interface-125pct | 2560x1440 (Interface size 125%) | 2560x1440px | noto | adaptive_tests::followups_screenshots |
| bank-grid-interface-125pct-desktop-2560x1440-rs.png | bank | grid-interface-125pct | 2560x1440 (Interface size 125%) | 2560x1440px | rs | adaptive_tests::followups_screenshots |
| bank-grid-interface-150pct-desktop-1920x1080-noto.png | bank | grid-interface-150pct | 1920x1080 (Interface size 150%) | 1920x1080px | noto | adaptive_tests::followups_screenshots |
| bank-grid-interface-150pct-desktop-1920x1080-rs.png | bank | grid-interface-150pct | 1920x1080 (Interface size 150%) | 1920x1080px | rs | adaptive_tests::followups_screenshots |
| bank-grid-interface-150pct-desktop-2560x1440-noto.png | bank | grid-interface-150pct | 2560x1440 (Interface size 150%) | 2560x1440px | noto | adaptive_tests::followups_screenshots |
| bank-grid-interface-150pct-desktop-2560x1440-rs.png | bank | grid-interface-150pct | 2560x1440 (Interface size 150%) | 2560x1440px | rs | adaptive_tests::followups_screenshots |
| bank-grid-interface-200pct-desktop-1920x1080-noto.png | bank | grid-interface-200pct | 1920x1080 (Interface size 200%) | 1920x1080px | noto | adaptive_tests::followups_screenshots |
| bank-grid-interface-200pct-desktop-1920x1080-rs.png | bank | grid-interface-200pct | 1920x1080 (Interface size 200%) | 1920x1080px | rs | adaptive_tests::followups_screenshots |
| bank-grid-interface-200pct-desktop-2560x1440-noto.png | bank | grid-interface-200pct | 2560x1440 (Interface size 200%) | 2560x1440px | noto | adaptive_tests::followups_screenshots |
| bank-grid-interface-200pct-desktop-2560x1440-rs.png | bank | grid-interface-200pct | 2560x1440 (Interface size 200%) | 2560x1440px | rs | adaptive_tests::followups_screenshots |
| bank-grid-legacy-desktop-1000x720-rs.png | bank | grid-legacy | 1000x720 | 1000x720px | rs | bank_tests::bank_screenshots |
| bank-grid-legacy-phone-420x900-rs.png | bank | grid-legacy | 420x900 | 840x1800px | rs | bank_tests::bank_screenshots |
| bank-grid-medium-labels-desktop-1920x1080-ppp125-noto.png | bank | grid-medium-labels | 1536x864pt @1.25 = 1920x1080px (Windows 125%) | 1920x1080px | noto | adaptive_tests::fontfix_screenshots |
| bank-grid-medium-labels-desktop-1920x1080-ppp125-rs.png | bank | grid-medium-labels | 1536x864pt @1.25 = 1920x1080px (Windows 125%) | 1920x1080px | rs | adaptive_tests::fontfix_screenshots |
| bank-grid-medium-labels-phone-412x915-noto.png | bank | grid-medium-labels | 412x915 | 1082x2402px | noto | adaptive_tests::fontfix_screenshots |
| bank-grid-medium-labels-phone-412x915-rs.png | bank | grid-medium-labels | 412x915 | 1082x2402px | rs | adaptive_tests::fontfix_screenshots |
| bank-grid-phone-360x800-rs.png | bank | grid | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| bank-grid-phone-412x915-noto-take2.png | bank | grid | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| bank-grid-phone-412x915-noto.png | bank | grid | 412x915 | 1082x2402px | noto | adaptive_tests::followups_screenshots |
| bank-grid-phone-412x915-rs-take2.png | bank | grid | 412x915 | 1082x2402px | rs | adaptive_tests::followups_screenshots |
| bank-grid-phone-412x915-rs-take3.png | bank | grid | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-grid-phone-412x915-rs.png | bank | grid | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| bank-grid-phone-landscape-915x412-rs.png | bank | grid | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| bank-herb-labels-seeds-clean-grimy-phone-412x915-rs.png | bank | herb-labels-seeds-clean-grimy | 412x915 | 1082x2402px | rs | layout_tests::herb_label_screenshots |
| bank-herbs-and-saplings-tag-phone-412x915-rs.png | bank | herbs-and-saplings-tag | 412x915 | 1082x2402px | rs | layout_tests::density_screenshots |
| bank-inspector-add-search-ranarr-desktop-1280x800-rs.png | bank | inspector-add-search-ranarr | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| bank-inspector-add-search-ranarr-desktop-1536x864-rs.png | bank | inspector-add-search-ranarr | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| bank-item-context-menu-legacy-desktop-1000x720-rs.png | bank | item-context-menu-legacy | 1000x720 | 1000x720px | rs | bank_tests::bank_screenshots |
| bank-item-drag-in-progress-desktop-1920x1080-noto.png | bank | item-drag-in-progress | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| bank-item-drag-in-progress-desktop-1920x1080-rs.png | bank | item-drag-in-progress | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-item-drag-in-progress-phone-412x915-noto.png | bank | item-drag-in-progress | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| bank-item-drag-in-progress-phone-412x915-rs.png | bank | item-drag-in-progress | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-item-menu-desktop-1920x1080-noto.png | bank | item-menu | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| bank-item-menu-desktop-1920x1080-rs.png | bank | item-menu | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-item-menu-phone-412x915-noto.png | bank | item-menu | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| bank-item-menu-phone-412x915-rs.png | bank | item-menu | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-item-panel-bank-swap-editor-phone-412x915-rs.png | bank | item-panel-bank-swap-editor | 412x915 | 1082x2402px | rs | layout_tests::swap_editor_screenshots |
| bank-item-panel-bank-swap-editor-phone-landscape-915x412-rs.png | bank | item-panel-bank-swap-editor | 915x412 | 2402x1082px | rs | layout_tests::swap_editor_screenshots |
| bank-item-panel-new-bank-swap-legacy-phone-420x900-rs.png | bank | item-panel-new-bank-swap-legacy | 420x900 | 840x1800px | rs | bank_tests::bank_screenshots |
| bank-item-panel-new-bank-swap-phone-412x915-rs.png | bank | item-panel-new-bank-swap | 412x915 | 1082x2402px | rs | layout_tests::density_screenshots |
| bank-item-selected-swaps-panel-desktop-1280x800-rs.png | bank | item-selected-swaps-panel | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| bank-item-selected-swaps-panel-desktop-1536x864-rs.png | bank | item-selected-swaps-panel | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| bank-item-selected-swaps-panel-phone-412x915-rs.png | bank | item-selected-swaps-panel | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| bank-item-selected-swaps-panel-phone-landscape-915x412-rs.png | bank | item-selected-swaps-panel | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| bank-no-account-open-desktop-1920x1080-rs.png | bank | no-account-open | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| bank-no-account-open-phone-412x915-rs.png | bank | no-account-open | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| copy-settings-confirm-files-unfolded-phone-412x915-rs.png | copy-settings | confirm-files-unfolded | 412x915 | 1082x2402px | rs | layout_tests::accounts_screenshots |
| copy-settings-confirm-fitcheck-phone-412x915-rs.png | copy-settings | confirm | 412x915 | 1082x2402px | rs | layout_tests::fit_screenshots |
| copy-settings-confirm-fitcheck-phone-landscape-915x412-rs.png | copy-settings | confirm | 915x412 | 2402x1082px | rs | layout_tests::fit_screenshots |
| copy-settings-confirm-iface110-phone-360x800-rs.png | copy-settings | confirm | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| copy-settings-confirm-iface110-phone-landscape-800x360-rs.png | copy-settings | confirm | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| copy-settings-confirm-iface125-phone-360x800-rs.png | copy-settings | confirm | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| copy-settings-confirm-phone-360x800-rs.png | copy-settings | confirm | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| copy-settings-dialog-file-ticks-desktop-1920x1080-rs.png | copy-settings | dialog-file-ticks | 1920x1080 | 1920x1080px | rs | layout_tests::review2_task7_screenshots |
| copy-settings-dialog-file-ticks-iface125-phone-412x915-rs.png | copy-settings | dialog-file-ticks | 412x915 at Interface 125% | 1082x2402px | rs | layout_tests::review2_task7_screenshots |
| copy-settings-dialog-file-ticks-phone-412x915-rs.png | copy-settings | dialog-file-ticks | 412x915 | 1082x2402px | rs | layout_tests::review2_task7_screenshots |
| copy-settings-dialog-file-ticks-ppp125-desktop-1920x1080-rs.png | copy-settings | dialog-file-ticks | 1536x864pt @1.25 = 1920x1080px | 1920x1080px | rs | layout_tests::review2_task7_screenshots |
| copy-settings-dialog-from-copy-desktop-1920x1080-rs.png | copy-settings | dialog-from-a-copy | 1920x1080 | 1920x1080px | rs | accounts_tests::copy_from_copy_screenshots |
| copy-settings-dialog-from-copy-desktop-narrow-window-412x915-rs.png | copy-settings | dialog-from-a-copy | 412x915 desktop window @1.0 | 412x915px | rs | accounts_tests::copy_from_copy_screenshots |
| copy-settings-dialog-from-copy-phone-412x915-rs.png | copy-settings | dialog-from-a-copy | 412x915 | 1082x2402px | rs | accounts_tests::copy_from_copy_screenshots |
| copy-settings-dialog-iface110-phone-360x800-rs.png | copy-settings | dialog | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| copy-settings-dialog-iface110-phone-landscape-800x360-rs.png | copy-settings | dialog | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| copy-settings-dialog-iface125-phone-360x800-rs.png | copy-settings | dialog | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| copy-settings-dialog-phone-360x800-rs.png | copy-settings | dialog | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| copy-settings-dialog-phone-412x915-rs.png | copy-settings | dialog | 412x915 | 1082x2402px | rs | layout_tests::accounts_screenshots |
| dialog-discard-confirm-desktop-1920x1080-rs.png | dialog | discard-confirm | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| dialog-discard-confirm-phone-412x915-rs.png | dialog | discard-confirm | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| dialog-draft-restore-prompt-desktop-1920x1080-noto.png | dialog | draft-restore-prompt | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| dialog-draft-restore-prompt-desktop-1920x1080-rs.png | dialog | draft-restore-prompt | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| dialog-draft-restore-prompt-phone-412x915-noto.png | dialog | draft-restore-prompt | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| dialog-draft-restore-prompt-phone-412x915-rs.png | dialog | draft-restore-prompt | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| dialog-force-close-confirm-desktop-1920x1080-rs.png | dialog | force-close-confirm | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| dialog-force-close-confirm-phone-412x915-rs.png | dialog | force-close-confirm | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| dialog-save-conflict-desktop-1920x1080-rs.png | dialog | save-conflict | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| dialog-save-conflict-phone-412x915-rs.png | dialog | save-conflict | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| dialog-switch-account-unsaved-edits-desktop-1920x1080-rs.png | dialog | switch-account-unsaved-edits | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| dialog-switch-account-unsaved-edits-phone-412x915-rs.png | dialog | switch-account-unsaved-edits | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| first-start-fonts-build-offer-desktop-1920x1080-noto.png | first-start | fonts-build-offer | 1920x1080 | 1920x1080px | noto | layout_tests::review2_task7_screenshots |
| first-start-fonts-build-offer-iface125-phone-412x915-noto.png | first-start | fonts-build-offer | 412x915 at Interface 125% | 1081x2402px | noto | layout_tests::review2_task7_screenshots |
| first-start-fonts-build-offer-phone-412x915-noto.png | first-start | fonts-build-offer | 412x915 | 1082x2402px | noto | layout_tests::review2_task7_screenshots |
| first-start-fonts-build-offer-ppp125-desktop-1920x1080-noto.png | first-start | fonts-build-offer | 1536x864pt @1.25 = 1920x1080px | 1920x1080px | noto | layout_tests::review2_task7_screenshots |
| ground-add-dialog-iface110-phone-360x800-rs.png | ground | add-dialog | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| ground-add-dialog-iface110-phone-landscape-800x360-rs.png | ground | add-dialog | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| ground-add-dialog-iface125-phone-360x800-rs.png | ground | add-dialog | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| ground-add-dialog-phone-360x800-rs.png | ground | add-dialog | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| ground-add-dialog-ranarr-fitcheck-phone-412x915-rs.png | ground | add-dialog-ranarr | 412x915 | 1082x2402px | rs | layout_tests::fit_screenshots |
| ground-add-dialog-ranarr-fitcheck-phone-landscape-915x412-rs.png | ground | add-dialog-ranarr | 915x412 | 2402x1082px | rs | layout_tests::fit_screenshots |
| ground-add-dialog-ranarr-legacy-phone-420x900-rs.png | ground | add-dialog-ranarr-legacy | 420x900 | 840x1800px | rs | ground_tests::ground_screenshots |
| ground-hidden-items-desktop-1280x800-rs-take2.png | ground | hidden-items | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| ground-hidden-items-desktop-1280x800-rs.png | ground | hidden-items | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| ground-hidden-items-desktop-1536x864-rs.png | ground | hidden-items | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| ground-hidden-items-desktop-1920x1080-rs.png | ground | hidden-items | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| ground-hidden-items-iface110-phone-360x800-rs.png | ground | hidden-items | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| ground-hidden-items-iface110-phone-landscape-800x360-rs.png | ground | hidden-items | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| ground-hidden-items-iface125-phone-360x800-rs.png | ground | hidden-items | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| ground-hidden-items-legacy-desktop-1000x720-rs.png | ground | hidden-items-legacy | 1000x720 | 1000x720px | rs | ground_tests::ground_screenshots |
| ground-hidden-items-phone-360x800-rs.png | ground | hidden-items | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| ground-hidden-items-phone-412x915-rs-take2.png | ground | hidden-items | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| ground-hidden-items-phone-412x915-rs.png | ground | hidden-items | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| ground-hidden-items-phone-landscape-915x412-rs.png | ground | hidden-items | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| ground-no-account-open-desktop-1920x1080-rs.png | ground | no-account-open | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| ground-no-account-open-phone-412x915-rs.png | ground | no-account-open | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| sessionbar-account-menu-desktop-1280x800-rs.png | sessionbar | account-menu | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| sessionbar-account-menu-desktop-1920x1080-noto.png | sessionbar | account-menu | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| sessionbar-account-menu-desktop-1920x1080-rs.png | sessionbar | account-menu | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| sessionbar-account-menu-phone-412x915-noto.png | sessionbar | account-menu | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| sessionbar-account-menu-phone-412x915-rs.png | sessionbar | account-menu | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| sessionbar-account-menu-phone-landscape-915x412-rs.png | sessionbar | account-menu | 915x412 | 2402x1082px | rs | scratch uxshots_tests (temporary, deleted) |
| sessionbar-change-sheet-desktop-1920x1080-rs.png | sessionbar | change-sheet | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| sessionbar-change-sheet-fitcheck-phone-412x915-rs.png | sessionbar | change-sheet | 412x915 | 1082x2402px | rs | layout_tests::fit_screenshots |
| sessionbar-change-sheet-fitcheck-phone-landscape-915x412-rs.png | sessionbar | change-sheet | 915x412 | 2402x1082px | rs | layout_tests::fit_screenshots |
| sessionbar-change-sheet-iface110-phone-360x800-rs.png | sessionbar | change-sheet | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| sessionbar-change-sheet-iface110-phone-landscape-800x360-rs.png | sessionbar | change-sheet | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| sessionbar-change-sheet-iface125-phone-360x800-rs.png | sessionbar | change-sheet | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| sessionbar-change-sheet-phone-360x800-rs.png | sessionbar | change-sheet | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| sessionbar-change-sheet-phone-412x915-rs.png | sessionbar | change-sheet | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-display-interface-size-desktop-1280x800-rs.png | settings | display-interface-size | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-display-interface-size-desktop-1920x1080-rs-take2.png | settings | display-interface-size | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-display-interface-size-desktop-1920x1080-rs.png | settings | display-interface-size | 1920x1080 | 1920x1080px | rs | layout_tests::review2_task7_screenshots |
| settings-display-interface-size-iface125-phone-412x915-rs.png | settings | display-interface-size | 412x915 at Interface 125% | 1082x2402px | rs | layout_tests::review2_task7_screenshots |
| settings-display-interface-size-phone-412x915-rs-take2.png | settings | display-interface-size | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-display-interface-size-phone-412x915-rs.png | settings | display-interface-size | 412x915 | 1082x2402px | rs | layout_tests::review2_task7_screenshots |
| settings-display-interface-size-ppp125-desktop-1920x1080-rs.png | settings | display-interface-size | 1536x864pt @1.25 = 1920x1080px | 1920x1080px | rs | layout_tests::review2_task7_screenshots |
| settings-display-section-iface110-phone-360x800-rs.png | settings | display-section | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-display-section-iface110-phone-landscape-800x360-rs.png | settings | display-section | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| settings-display-section-iface125-phone-360x800-rs.png | settings | display-section | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-display-section-phone-360x800-rs.png | settings | display-section | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-display-section-phone-412x915-rs.png | settings | display-section | 412x915 | 1082x2402px | rs | layout_tests::density_screenshots |
| settings-game-folder-auto-found-desktop-1280x800-noto.png | settings | game-folder-auto-found | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| settings-game-folder-auto-found-desktop-1280x800-rs.png | settings | game-folder-auto-found | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-game-folder-auto-found-desktop-1920x1080-noto.png | settings | game-folder-auto-found | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| settings-game-folder-auto-found-desktop-1920x1080-rs.png | settings | game-folder-auto-found | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-game-folder-none-found-desktop-1280x800-noto.png | settings | game-folder-none-found | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| settings-game-folder-none-found-desktop-1280x800-rs.png | settings | game-folder-none-found | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-game-folder-none-found-desktop-1920x1080-noto.png | settings | game-folder-none-found | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| settings-game-folder-none-found-desktop-1920x1080-rs.png | settings | game-folder-none-found | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-item-list-fonts-menus-busy-desktop-1920x1080-noto.png | settings | item-list-fonts-menus-busy | 1920x1080 | 1920x1080px | noto | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-busy-desktop-1920x1080-rs.png | settings | item-list-fonts-menus-busy | 1920x1080 | 1920x1080px | rs | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-busy-phone-412x915-noto.png | settings | item-list-fonts-menus-busy | 412x915 | 1082x2402px | noto | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-busy-phone-412x915-rs.png | settings | item-list-fonts-menus-busy | 412x915 | 1082x2402px | rs | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-desktop-1920x1080-noto.png | settings | item-list-fonts-menus | 1920x1080 | 1920x1080px | noto | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-desktop-1920x1080-rs.png | settings | item-list-fonts-menus | 1920x1080 | 1920x1080px | rs | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-errors-desktop-1920x1080-noto.png | settings | item-list-fonts-menus-errors | 1920x1080 | 1920x1080px | noto | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-errors-desktop-1920x1080-rs.png | settings | item-list-fonts-menus-errors | 1920x1080 | 1920x1080px | rs | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-errors-phone-412x915-noto.png | settings | item-list-fonts-menus-errors | 412x915 | 1082x2402px | noto | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-errors-phone-412x915-rs.png | settings | item-list-fonts-menus-errors | 412x915 | 1082x2402px | rs | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-newer-menus-offered-desktop-1920x1080-noto.png | settings | item-list-fonts-menus-newer-menus-offered | 1920x1080 | 1920x1080px | noto | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-newer-menus-offered-desktop-1920x1080-rs.png | settings | item-list-fonts-menus-newer-menus-offered | 1920x1080 | 1920x1080px | rs | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-newer-menus-offered-phone-412x915-noto.png | settings | item-list-fonts-menus-newer-menus-offered | 412x915 | 1082x2402px | noto | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-newer-menus-offered-phone-412x915-rs.png | settings | item-list-fonts-menus-newer-menus-offered | 412x915 | 1082x2402px | rs | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-phone-412x915-noto.png | settings | item-list-fonts-menus | 412x915 | 1082x2402px | noto | layout_tests::settings_rows_screenshots |
| settings-item-list-fonts-menus-phone-412x915-rs.png | settings | item-list-fonts-menus | 412x915 | 1082x2402px | rs | layout_tests::settings_rows_screenshots |
| settings-keep-backups-desktop-1280x800-rs.png | settings | keep-backups | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-keep-backups-desktop-1920x1080-rs.png | settings | keep-backups | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-keep-backups-phone-412x915-rs.png | settings | keep-backups | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-label-length-and-holds-desktop-1920x1080-rs.png | settings | label-length-and-holds | 1920x1080 | 1920x1080px | rs | layout_tests::review2_task7_screenshots |
| settings-label-length-and-holds-iface125-phone-412x915-rs.png | settings | label-length-and-holds | 412x915 at Interface 125% | 1082x2402px | rs | layout_tests::review2_task7_screenshots |
| settings-label-length-and-holds-phone-412x915-rs.png | settings | label-length-and-holds | 412x915 | 1082x2402px | rs | layout_tests::review2_task7_screenshots |
| settings-label-length-and-holds-ppp125-desktop-1920x1080-rs.png | settings | label-length-and-holds | 1536x864pt @1.25 = 1920x1080px | 1920x1080px | rs | layout_tests::review2_task7_screenshots |
| settings-licences-iface110-phone-360x800-rs.png | settings | licences | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-licences-iface110-phone-landscape-800x360-rs.png | settings | licences | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| settings-licences-iface125-phone-360x800-rs.png | settings | licences | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-licences-phone-360x800-rs.png | settings | licences | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-licences-scrolled-iface110-phone-360x800-rs.png | settings | licences-scrolled | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-licences-scrolled-iface110-phone-landscape-800x360-rs.png | settings | licences-scrolled | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| settings-licences-scrolled-iface125-phone-360x800-rs.png | settings | licences-scrolled | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-licences-scrolled-phone-360x800-rs.png | settings | licences-scrolled | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-licences-section-desktop-1280x800-rs.png | settings | licences-section | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-licences-section-desktop-1920x1080-rs.png | settings | licences-section | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-licences-section-phone-412x915-rs.png | settings | licences-section | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-results-job-error-desktop-1920x1080-rs.png | settings | results-job-error | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-results-job-error-phone-412x915-rs.png | settings | results-job-error | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-results-refusal-force-close-desktop-1920x1080-rs.png | settings | results-refusal-force-close | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-results-refusal-force-close-phone-412x915-rs.png | settings | results-refusal-force-close | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-top-desktop-1280x800-rs-take2.png | settings | top | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-top-desktop-1280x800-rs.png | settings | top | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| settings-top-desktop-1536x864-rs.png | settings | top | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| settings-top-desktop-1920x1080-ppp125-noto.png | settings | top | 1536x864pt @1.25 = 1920x1080px (Windows 125%) | 1920x1080px | noto | adaptive_tests::fontfix_screenshots |
| settings-top-desktop-1920x1080-ppp125-rs.png | settings | top | 1536x864pt @1.25 = 1920x1080px (Windows 125%) | 1920x1080px | rs | adaptive_tests::fontfix_screenshots |
| settings-top-desktop-1920x1080-rs.png | settings | top | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-top-iface110-phone-360x800-rs.png | settings | top | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-top-iface110-phone-landscape-800x360-rs.png | settings | top | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| settings-top-iface125-phone-360x800-rs.png | settings | top | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-top-phone-360x800-rs.png | settings | top | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| settings-top-phone-412x915-noto.png | settings | top | 412x915 | 1082x2402px | noto | adaptive_tests::fontfix_screenshots |
| settings-top-phone-412x915-rs-take2.png | settings | top | 412x915 | 1082x2402px | rs | adaptive_tests::fontfix_screenshots |
| settings-top-phone-412x915-rs-take3.png | settings | top | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| settings-top-phone-412x915-rs.png | settings | top | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| settings-top-phone-landscape-915x412-rs.png | settings | top | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| swaps-chip-tooltip-legacy-desktop-1000x720-noto.png | swaps | chip-tooltip-legacy | 1000x720 | 1000x720px | noto | app_ui_tests::screenshots |
| swaps-filter-chips-expanded-desktop-1280x800-noto.png | swaps | filter-chips-expanded | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-chips-expanded-desktop-1280x800-rs.png | swaps | filter-chips-expanded | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-chips-expanded-desktop-1920x1080-noto.png | swaps | filter-chips-expanded | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-chips-expanded-desktop-1920x1080-rs.png | swaps | filter-chips-expanded | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-chips-expanded-iface110-phone-360x800-rs.png | swaps | filter-chips-expanded | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| swaps-filter-chips-expanded-iface110-phone-landscape-800x360-rs.png | swaps | filter-chips-expanded | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| swaps-filter-chips-expanded-iface125-phone-360x800-rs.png | swaps | filter-chips-expanded | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| swaps-filter-chips-expanded-phone-360x800-rs.png | swaps | filter-chips-expanded | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| swaps-filter-chips-expanded-phone-412x915-noto.png | swaps | filter-chips-expanded | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-chips-expanded-phone-412x915-rs.png | swaps | filter-chips-expanded | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-deposit-phone-412x915-rs.png | swaps | filter-deposit | 412x915 | 1082x2402px | rs | layout_tests::density_screenshots |
| swaps-filter-withdraw-desktop-1280x800-noto.png | swaps | filter-withdraw | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-withdraw-desktop-1280x800-rs.png | swaps | filter-withdraw | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-withdraw-desktop-1920x1080-noto.png | swaps | filter-withdraw | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-withdraw-desktop-1920x1080-rs.png | swaps | filter-withdraw | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-withdraw-phone-412x915-noto.png | swaps | filter-withdraw | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-filter-withdraw-phone-412x915-rs.png | swaps | filter-withdraw | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-first-line-open-desktop-1280x800-rs.png | swaps | first-line-open | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| swaps-first-line-open-desktop-1536x864-rs.png | swaps | first-line-open | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| swaps-first-line-open-phone-412x915-rs.png | swaps | first-line-open | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| swaps-first-line-open-phone-landscape-915x412-rs.png | swaps | first-line-open | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| swaps-item-editor-battlestaff-phone-412x915-rs-take2.png | swaps | item-editor-battlestaff | 412x915 | 1082x2402px | rs | layout_tests::density_screenshots |
| swaps-item-editor-battlestaff-phone-412x915-rs.png | swaps | item-editor-battlestaff | 412x915 | 1082x2402px | rs | layout_tests::swap_editor_screenshots |
| swaps-item-editor-battlestaff-phone-landscape-915x412-rs.png | swaps | item-editor-battlestaff | 915x412 | 2402x1082px | rs | layout_tests::swap_editor_screenshots |
| swaps-item-editor-iface110-phone-360x800-rs.png | swaps | item-editor | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| swaps-item-editor-iface110-phone-landscape-800x360-rs.png | swaps | item-editor | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| swaps-item-editor-iface125-phone-360x800-rs.png | swaps | item-editor | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| swaps-item-editor-more-menu-phone-412x915-rs.png | swaps | item-editor-more-menu | 412x915 | 1082x2402px | rs | layout_tests::density_screenshots |
| swaps-item-editor-phone-360x800-rs.png | swaps | item-editor | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| swaps-line-context-menu-legacy-desktop-1000x720-noto.png | swaps | line-context-menu-legacy | 1000x720 | 1000x720px | noto | app_ui_tests::screenshots |
| swaps-line-context-menu-legacy-desktop-1000x720-rs.png | swaps | line-context-menu-legacy | 1000x720 | 1000x720px | rs | app_ui_tests::font_shots_needs_env |
| swaps-line-context-menu-legacy-phone-420x900-noto.png | swaps | line-context-menu-legacy | 420x900 | 840x1800px | noto | app_ui_tests::screenshots |
| swaps-line-context-menu-legacy-phone-420x900-rs.png | swaps | line-context-menu-legacy | 420x900 | 840x1800px | rs | app_ui_tests::font_shots_needs_env |
| swaps-line-editor-open-desktop-1280x800-noto.png | swaps | line-editor-open | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-line-editor-open-desktop-1280x800-rs.png | swaps | line-editor-open | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-line-editor-open-desktop-1920x1080-noto.png | swaps | line-editor-open | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-line-editor-open-desktop-1920x1080-rs.png | swaps | line-editor-open | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-line-open-interface-100pct-desktop-1920x1080-noto.png | swaps | line-open-interface-100pct | 1920x1080 (Interface size 100%) | 1920x1080px | noto | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-100pct-desktop-1920x1080-rs.png | swaps | line-open-interface-100pct | 1920x1080 (Interface size 100%) | 1920x1080px | rs | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-100pct-desktop-2560x1440-noto.png | swaps | line-open-interface-100pct | 2560x1440 (Interface size 100%) | 2560x1440px | noto | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-100pct-desktop-2560x1440-rs.png | swaps | line-open-interface-100pct | 2560x1440 (Interface size 100%) | 2560x1440px | rs | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-125pct-desktop-1920x1080-noto.png | swaps | line-open-interface-125pct | 1920x1080 (Interface size 125%) | 1920x1080px | noto | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-125pct-desktop-1920x1080-rs.png | swaps | line-open-interface-125pct | 1920x1080 (Interface size 125%) | 1920x1080px | rs | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-125pct-desktop-2560x1440-noto.png | swaps | line-open-interface-125pct | 2560x1440 (Interface size 125%) | 2560x1440px | noto | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-125pct-desktop-2560x1440-rs.png | swaps | line-open-interface-125pct | 2560x1440 (Interface size 125%) | 2560x1440px | rs | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-150pct-desktop-1920x1080-noto.png | swaps | line-open-interface-150pct | 1920x1080 (Interface size 150%) | 1920x1080px | noto | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-150pct-desktop-1920x1080-rs.png | swaps | line-open-interface-150pct | 1920x1080 (Interface size 150%) | 1920x1080px | rs | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-150pct-desktop-2560x1440-noto.png | swaps | line-open-interface-150pct | 2560x1440 (Interface size 150%) | 2560x1440px | noto | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-150pct-desktop-2560x1440-rs.png | swaps | line-open-interface-150pct | 2560x1440 (Interface size 150%) | 2560x1440px | rs | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-200pct-desktop-1920x1080-noto.png | swaps | line-open-interface-200pct | 1920x1080 (Interface size 200%) | 1920x1080px | noto | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-200pct-desktop-1920x1080-rs.png | swaps | line-open-interface-200pct | 1920x1080 (Interface size 200%) | 1920x1080px | rs | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-200pct-desktop-2560x1440-noto.png | swaps | line-open-interface-200pct | 2560x1440 (Interface size 200%) | 2560x1440px | noto | adaptive_tests::followups_screenshots |
| swaps-line-open-interface-200pct-desktop-2560x1440-rs.png | swaps | line-open-interface-200pct | 2560x1440 (Interface size 200%) | 2560x1440px | rs | adaptive_tests::followups_screenshots |
| swaps-line-open-phone-412x915-noto.png | swaps | line-open | 412x915 | 1082x2402px | noto | adaptive_tests::followups_screenshots |
| swaps-line-open-phone-412x915-rs.png | swaps | line-open | 412x915 | 1082x2402px | rs | adaptive_tests::followups_screenshots |
| swaps-list-3-changes-touch-density-phone-412x915-rs.png | swaps | list-3-changes-touch-density | 412x915 | 1082x2402px | rs | layout_tests::density_screenshots |
| swaps-list-desktop-1280x800-noto.png | swaps | list | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-list-desktop-1280x800-rs-take2.png | swaps | list | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-list-desktop-1280x800-rs.png | swaps | list | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| swaps-list-desktop-1536x864-rs.png | swaps | list | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| swaps-list-desktop-1920x1080-noto.png | swaps | list | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-list-desktop-1920x1080-ppp125-noto.png | swaps | list | 1536x864pt @1.25 = 1920x1080px (Windows 125%) | 1920x1080px | noto | adaptive_tests::fontfix_screenshots |
| swaps-list-desktop-1920x1080-ppp125-rs.png | swaps | list | 1536x864pt @1.25 = 1920x1080px (Windows 125%) | 1920x1080px | rs | adaptive_tests::fontfix_screenshots |
| swaps-list-desktop-1920x1080-rs.png | swaps | list | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-list-fitcheck-phone-412x915-rs.png | swaps | list | 412x915 | 1082x2402px | rs | layout_tests::fit_screenshots |
| swaps-list-fitcheck-phone-landscape-915x412-rs.png | swaps | list | 915x412 | 2402x1082px | rs | layout_tests::fit_screenshots |
| swaps-list-folder-session-legacy-desktop-1000x720-noto.png | swaps | list-folder-session-legacy | 1000x720 | 1000x720px | noto | app_ui_tests::screenshots |
| swaps-list-folder-session-legacy-phone-420x900-noto.png | swaps | list-folder-session-legacy | 420x900 | 840x1800px | noto | app_ui_tests::screenshots |
| swaps-list-iface110-phone-360x800-rs.png | swaps | list | 360x800dp at Interface 110% (327x727pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| swaps-list-iface110-phone-landscape-800x360-rs.png | swaps | list | 800x360dp at 110% (727x327pt) | 2099x944px | rs | layout_tests::compact_288_screenshots |
| swaps-list-iface125-phone-360x800-rs.png | swaps | list | 360x800dp at Interface 125% (288x640pt) | 945x2100px | rs | layout_tests::compact_288_screenshots |
| swaps-list-phone-360x800-rs.png | swaps | list | 360x800dp at 100% | 945x2100px | rs | layout_tests::compact_288_screenshots |
| swaps-list-phone-412x915-noto-take2.png | swaps | list | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-list-phone-412x915-noto.png | swaps | list | 412x915 | 1082x2402px | noto | adaptive_tests::fontfix_screenshots |
| swaps-list-phone-412x915-rs-take2.png | swaps | list | 412x915 | 1082x2402px | rs | adaptive_tests::fontfix_screenshots |
| swaps-list-phone-412x915-rs-take3.png | swaps | list | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-list-phone-412x915-rs.png | swaps | list | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| swaps-list-phone-landscape-915x412-rs.png | swaps | list | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| swaps-new-swap-dialog-ranarr-fitcheck-phone-412x915-rs.png | swaps | new-swap-dialog-ranarr | 412x915 | 1082x2402px | rs | layout_tests::fit_screenshots |
| swaps-new-swap-dialog-ranarr-fitcheck-phone-landscape-915x412-rs.png | swaps | new-swap-dialog-ranarr | 915x412 | 2402x1082px | rs | layout_tests::fit_screenshots |
| swaps-new-swap-guided-add-ardougne-cloak-phone-412x915-rs.png | swaps | new-swap-guided-add-ardougne-cloak | 412x915 | 1082x2402px | rs | layout_tests::swap_editor_screenshots |
| swaps-new-swap-guided-add-ardougne-cloak-phone-landscape-915x412-rs.png | swaps | new-swap-guided-add-ardougne-cloak | 915x412 | 2402x1082px | rs | layout_tests::swap_editor_screenshots |
| swaps-no-account-open-desktop-1920x1080-rs.png | swaps | no-account-open | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-no-account-open-phone-412x915-rs.png | swaps | no-account-open | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-option-drag-in-progress-desktop-1280x800-noto.png | swaps | option-drag-in-progress | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-option-drag-in-progress-desktop-1280x800-rs.png | swaps | option-drag-in-progress | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-option-drag-in-progress-desktop-1920x1080-noto.png | swaps | option-drag-in-progress | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-option-drag-in-progress-desktop-1920x1080-rs.png | swaps | option-drag-in-progress | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-option-row-menu-desktop-1920x1080-rs.png | swaps | option-row-menu | 1920x1080 | 1920x1080px | rs | layout_tests::review2_task7_screenshots |
| swaps-option-row-menu-iface125-phone-412x915-rs.png | swaps | option-row-menu | 412x915 at Interface 125% | 1082x2402px | rs | layout_tests::review2_task7_screenshots |
| swaps-option-row-menu-phone-412x915-rs.png | swaps | option-row-menu | 412x915 | 1082x2402px | rs | layout_tests::review2_task7_screenshots |
| swaps-option-row-menu-ppp125-desktop-1920x1080-rs.png | swaps | option-row-menu | 1536x864pt @1.25 = 1920x1080px | 1920x1080px | rs | layout_tests::review2_task7_screenshots |
| swaps-search-battlestaff-desktop-1280x800-noto.png | swaps | search-battlestaff | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-search-battlestaff-desktop-1280x800-rs.png | swaps | search-battlestaff | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-search-battlestaff-desktop-1920x1080-noto.png | swaps | search-battlestaff | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-search-battlestaff-desktop-1920x1080-rs.png | swaps | search-battlestaff | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-search-battlestaff-phone-412x915-noto.png | swaps | search-battlestaff | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-search-battlestaff-phone-412x915-rs.png | swaps | search-battlestaff | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-search-no-results-desktop-1280x800-noto.png | swaps | search-no-results | 1280x800 | 1280x800px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-search-no-results-desktop-1280x800-rs.png | swaps | search-no-results | 1280x800 | 1280x800px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-search-no-results-desktop-1920x1080-noto.png | swaps | search-no-results | 1920x1080 | 1920x1080px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-search-no-results-desktop-1920x1080-rs.png | swaps | search-no-results | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| swaps-search-no-results-phone-412x915-noto.png | swaps | search-no-results | 412x915 | 1082x2402px | noto | scratch uxshots_tests (temporary, deleted) |
| swaps-search-no-results-phone-412x915-rs.png | swaps | search-no-results | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| toast-failed-with-action-force-close-desktop-1920x1080-rs.png | toast | failed-with-action-force-close | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| toast-failed-with-action-force-close-phone-412x915-rs.png | toast | failed-with-action-force-close | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| toast-failed-with-retry-and-close-desktop-1920x1080-rs.png | toast | failed-with-retry-and-close | 1920x1080 | 1920x1080px | rs | session_bar_tests::toast_close_screenshots |
| toast-failed-with-retry-and-close-phone-412x915-rs.png | toast | failed-with-retry-and-close | 412x915 | 1082x2402px | rs | session_bar_tests::toast_close_screenshots |
| toast-job-error-desktop-1920x1080-rs.png | toast | job-error | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| toast-job-error-phone-412x915-rs.png | toast | job-error | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| toast-ok-removed-from-list-desktop-1920x1080-rs.png | toast | ok-removed-from-list | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| toast-ok-removed-from-list-phone-412x915-rs.png | toast | ok-removed-from-list | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| toast-ok-saved-over-bank-desktop-1280x800-rs.png | toast | ok-saved-over-bank | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| toast-ok-saved-over-bank-desktop-1536x864-rs.png | toast | ok-saved-over-bank | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| toast-ok-saved-over-bank-phone-412x915-rs.png | toast | ok-saved-over-bank | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| toast-ok-saved-over-bank-phone-landscape-915x412-rs.png | toast | ok-saved-over-bank | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| toast-ok-saved-swaps-over-swaps-desktop-1280x800-rs.png | toast | ok-saved-swaps-over-swaps | 1280x800 | 1280x800px | rs | adaptive_tests::adaptive_screenshots |
| toast-ok-saved-swaps-over-swaps-desktop-1536x864-rs.png | toast | ok-saved-swaps-over-swaps | 1536x864 | 1536x864px | rs | adaptive_tests::adaptive_screenshots |
| toast-ok-saved-swaps-over-swaps-phone-412x915-rs.png | toast | ok-saved-swaps-over-swaps | 412x915 | 1082x2402px | rs | adaptive_tests::adaptive_screenshots |
| toast-ok-saved-swaps-over-swaps-phone-landscape-915x412-rs.png | toast | ok-saved-swaps-over-swaps | 915x412 | 2402x1082px | rs | adaptive_tests::adaptive_screenshots |
| toast-stack-failed-and-ok-synthetic-desktop-1920x1080-rs.png | toast | stack-failed-and-ok-synthetic | 1920x1080 | 1920x1080px | rs | scratch uxshots_tests (temporary, deleted) |
| toast-stack-failed-and-ok-synthetic-phone-412x915-rs.png | toast | stack-failed-and-ok-synthetic | 412x915 | 1082x2402px | rs | scratch uxshots_tests (temporary, deleted) |
| version-prompt-ask-desktop-1920x1080-noto.png | version-prompt | ask | 1920x1080 | 1920x1080px | noto | versions_tests::versions_screenshots |
| version-prompt-ask-desktop-1920x1080-rs.png | version-prompt | ask | 1920x1080 | 1920x1080px | rs | versions_tests::versions_screenshots |
| version-prompt-ask-phone-412x915-noto.png | version-prompt | ask | 412x915 | 1082x2402px | noto | versions_tests::versions_screenshots |
| version-prompt-ask-phone-412x915-rs.png | version-prompt | ask | 412x915 | 1082x2402px | rs | versions_tests::versions_screenshots |
| version-prompt-read-only-desktop-1920x1080-noto.png | version-prompt | read-only | 1920x1080 | 1920x1080px | noto | versions_tests::versions_screenshots |
| version-prompt-read-only-desktop-1920x1080-rs.png | version-prompt | read-only | 1920x1080 | 1920x1080px | rs | versions_tests::versions_screenshots |
| version-prompt-read-only-phone-412x915-noto.png | version-prompt | read-only | 412x915 | 1082x2402px | noto | versions_tests::versions_screenshots |
| version-prompt-read-only-phone-412x915-rs.png | version-prompt | read-only | 412x915 | 1082x2402px | rs | versions_tests::versions_screenshots |

Total: 419 PNGs.

## Not covered

- Real Android device chrome: status/navigation bar insets, the soft keyboard over fields, Android-native dialogs (AndroidUi.java), and the root manager prompt cannot be rendered by kittest on desktop.
- Desktop OS file dialogs (Choose game folder…, Open folder…, Choose… for Backups folder): native rfd dialogs, not egui.
- Backups: no per-backup Delete exists in the Backups list; deleting backups is only through an account's ⋯ > Delete dialog (captured as accounts-delete-dialog*). The restore confirm that asks when the open account has unsaved edits was not captured (restore ticks and one-unticked are).
- Swaps drag on the phone: a long press on a chip opens its menu instead of dragging; only the desktop handle drag of an option in the open line was captured mid-drag (swaps-option-drag-in-progress-desktop-*).
- Account details on the phone: there is no separate details view on Compact (tapping a card opens the account on Swaps); details beside the cards only exist at Expanded widths (accounts-open-account-details-1change-desktop-*).
- First start of menus: no dedicated first-start screen for the menus build; covered only by the fonts build offer (first-start-fonts-build-offer-*) and Settings' busy/newer/error rows.
- Job strip (a running save/copy above the action bar) was not captured on its own; only the Backups list with a backup running (backups-backups-list-running-*).
- Landscape and 360-wide: only a subset (accounts, card menu, session-bar menu, the r3-288 compact set, fit/12c/step5 landscape); the scratch scenes are mostly 412x915 + 1920x1080 (+1280x800).
- Toast stack failed+ok (toast-stack-failed-and-ok-synthetic-*) is pushed directly with made-up text, not from a real failure.
- Some legacy shots (task-10b/10c/11/12 at 1000x720 and 420x900@2) show a folder session (chip = temp folder path); the task-10b "-results" shot shows Accounts, not a Results section.
