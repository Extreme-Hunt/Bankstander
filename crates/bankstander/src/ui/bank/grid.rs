//! The tag strip, the grid, and dragging in them.

use eframe::egui::{self, vec2, Align2, Id, Rect, RichText, Sense, Ui, WidgetInfo, WidgetType};
use osrs_formats::{LAYOUT_ROWS, MAX_TAGS};

use super::{item_menu, tag_menu, BankView, Drag, Grid, InspectorTab, ItemAction, Op, PickFor, Reach, Side, Source, TagAction, GAP};

/// Padding between the bank frame's edge and the cells: 5 pt, off the scale (the game's
/// inventory border, kept so the cells' rows line up with GAP).
const FRAME: f32 = 5.0;
/// How fast a drag held at the very edge of the grid or the tag strip scrolls it, in
/// points a second (slower nearer the band's inner side).
const EDGE_SPEED: f32 = 900.0;
/// The cells of a tag the game shows.
const CELLS: usize = (LAYOUT_ROWS * GRID_COLS) as usize;
use crate::app::count_label;
use crate::bank_state::{placements, BankState, Refusal, GRID_COLS};
use crate::text_input;
use crate::ui::picker::Items;
use crate::ui::theme;
use crate::ui::widgets::{self, DragGesture};

impl BankView {
    // ---- Tag strip ----------------------------------------------------------------

    /// The tag strip, its slots `side` square (see [`rail_side`]); returns the tag to open,
    /// if one was tapped, and the edit asked for (Delete in a tag's menu deletes at once:
    /// its snack's Undo brings it back).
    pub(super) fn strip(&mut self, ui: &mut Ui, items: &mut Items, st: &BankState, side: f32) -> (Option<usize>, Option<Op>) {
        let mut open = None;
        let mut op = None;
        // Each slot is centred in a row as wide as the rail; the rows meet, so their hit
        // areas do (as the grid's cells'), and on the phone each is at least 48 square
        // (ruling C3: slots are smaller, their gaps take the rest).
        let row = vec2(rail_width(side), (side + theme::SPACE_XS).max(widgets::min_touch()));
        let slot = |hit: Rect| Rect::from_center_size(hit.center(), vec2(side, side));
        let dragged = match self.drag {
            Some(Drag { src: Source::Tag(i), .. }) => Some(i),
            _ => None,
        };
        let target = dragged.and_then(|_| self.tag_drop_index());
        let scrolled = widgets::hold_bars(ui, crate::herb_labels::current(ui.ctx()).bank_drag_hold, |ui| egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            #[cfg(test)]
            {
                self.strip_clip = ui.clip_rect();
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            // A tag held near the top or bottom edge scrolls the strip (the band: one slot).
            if let (Some(_), Some(p)) = (target, self.drag.and_then(|d| d.pos)) {
                self.edge_scroll_drag(ui, p.y, row.y, self.strip_reach);
            }
            let mut rows = Vec::with_capacity(st.tags.len());
            #[cfg(test)]
            self.strip_slots.clear();
            let n = st.tags.len();
            for (i, t) in st.tags.iter().enumerate() {
                let (hit, resp) = ui.allocate_exact_size(row, widgets::drag_sense(ui, Sense::click_and_drag()));
                let rect = slot(hit);
                let name = t.name.trim_end();
                resp.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, i == st.open, name));
                rows.push(hit);
                #[cfg(test)]
                self.strip_slots.push(rect);
                let hovered = resp.hovered() || (target == Some(i) && dragged != Some(i));
                widgets::paint_bank_cell(ui, rect, hovered, i == st.open, |p, r| {
                    // Into the whole slot, as the grid's cells: a sprite at 2x from 72 px.
                    if dragged != Some(i) {
                        items.paint(ui.ctx(), p, r, t.icon);
                    }
                });
                widgets::focus_ring(ui, &resp, rect);
                if let Some(k) = widgets::choose_option_on_release(&resp, || tag_menu(t, i, n).into_iter().map(|(_, e)| e).collect()) {
                    match tag_menu(t, i, n)[k].0 {
                        TagAction::Rename if self.may_edit() => {
                            open = Some(i);
                            self.open_rename(i, &t.name);
                        }
                        TagAction::Icon if self.may_edit() => {
                            self.set_side(Side::Picker(PickFor::Icon(i)));
                            self.picker.focus = true;
                        }
                        TagAction::Move(to) if self.may_edit() => op = Some(Op::MoveTag(i, to)),
                        TagAction::Rename | TagAction::Icon | TagAction::Move(_) => {}
                        TagAction::Delete => op = Some(Op::DeleteTag(i)),
                    }
                }
                let resp = widgets::game_tooltip(resp, name, &count_label(t.items.len(), "item"));
                if widgets::drag_gesture_held(ui, &resp, crate::herb_labels::current(ui.ctx()).bank_drag_hold) == DragGesture::Started {
                    if self.may_edit() {
                        self.drag = Some(Drag { src: Source::Tag(i), pos: resp.interact_pointer_pos() });
                    }
                } else if widgets::tapped(&resp) {
                    open = Some(i);
                }
            }
            self.strip = rows;
            if st.tags.len() < MAX_TAGS {
                let (hit, resp) = ui.allocate_exact_size(row, Sense::click());
                let rect = slot(hit);
                resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, "New tag"));
                // Not a tag: a dashed control edge (a hovered fill, the edge brighter).
                // Read only it looks inactive; a tap on it says why.
                if ui.is_rect_visible(rect) {
                    let mut p = ui.painter().clone();
                    if self.read_only {
                        p.multiply_opacity(ui.visuals().disabled_alpha());
                    }
                    let hovered = resp.hovered();
                    if hovered {
                        p.rect_filled(rect, 0.0, theme::HOVER_FILL);
                    }
                    widgets::dashed_edge(&p, rect, if hovered { theme::LABEL } else { theme::EDGE_CONTROL });
                    let font = egui::FontId::proportional(theme::TITLE_SIZE);
                    p.text(rect.center(), Align2::CENTER_CENTER, "+", font, theme::LABEL);
                }
                widgets::focus_ring(ui, &resp, rect);
                if widgets::tooltip(resp, "New tag", "").clicked() && self.may_edit() {
                    self.open_new_tag_picker();
                }
            }
        }));
        self.strip_reach = Reach::of(&scrolled);
        (open, op)
    }

    /// The strip position the dragged tag would drop at.
    pub(super) fn tag_drop_index(&self) -> Option<usize> {
        let p = self.drag?.pos?;
        let first = self.strip.first()?;
        if p.x < first.left() - 24.0 || p.x > first.right() + 24.0 {
            return None;
        }
        let i = self.strip.iter().position(|r| p.y < r.bottom()).unwrap_or(self.strip.len() - 1);
        Some(i)
    }

    // ---- Grid ---------------------------------------------------------------------

    /// The open tag's header, notes and grid, its cells `step` apart (see [`cell_step`]);
    /// `expanded`: the inspector is shown (a tapped empty cell aims its search, not the add
    /// dialog).
    pub(super) fn grid(&mut self, ui: &mut Ui, items: &mut Items, st: &BankState, step: f32, expanded: bool) -> Option<Op> {
        let mut op = None;
        let Some(tag) = st.open_tag() else {
            self.grid = None;
            self.below = None;
            ui.label(RichText::new(format!("No bank tags in this file. {} + in the strip to add one.", widgets::tap_word())).color(theme::MUTED));
            return None;
        };
        ui.horizontal(|ui| {
            let font = theme::game_style().resolve(ui.style());
            let whole = tag.name.trim_end();
            // The count keeps its room beside the name; a name too long for the rest is cut.
            let used = CELLS - st.room();
            let count = egui::WidgetText::from(RichText::new(used_label(used)).color(theme::MUTED));
            let count = count.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Body);
            let room = ui.available_width() - count.size().x - ui.spacing().item_spacing.x;
            let name = egui::text::LayoutJob::simple_singleline(whole.to_owned(), font, theme::HEADING);
            let (name, cut) = widgets::one_row(ui, name, room);
            let resp = ui.add(egui::Label::new(name).selectable(false).sense(egui::Sense::hover()));
            // Read out whole, also when it is cut; cut, the whole name is in its tooltip.
            resp.widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, whole));
            if cut {
                widgets::game_tooltip(resp, whole, "");
            }
            let spoken = format!("{used} of {CELLS} cells used");
            ui.add(egui::Label::new(count)).widget_info(|| WidgetInfo::labeled(WidgetType::Label, true, &spoken));
        });
        if let Some(o) = self.rename_row(ui) {
            op = Some(o);
        }
        // The New tag panel shows its own error, beside the field to fix.
        // A full tag's is under the inspector's search field while that shows.
        if !matches!(self.side, Side::Picker(PickFor::NewTag)) {
            if let Some(e) = self.error.as_ref().filter(|e| !(self.find_shown && **e == Refusal::Full)) {
                error_label(ui, e);
            }
        }
        // The screen's only instruction: at Body size.
        ui.label(RichText::new(grid_hint()).text_style(egui::TextStyle::Body).color(theme::MUTED));
        // A tap on an empty cell adds there: said, as the gold "+" shows only once hovered
        // (on the phone, pressed). Not on a full tag, nor read only.
        if st.room() > 0 && !self.read_only {
            widgets::muted(ui, format!("{} an empty cell to add an item there.", widgets::tap_word()));
        }
        // A tag from a file reaching below the game's rows: said, with the fix.
        let below = st.below();
        if !below.is_empty() {
            let (n, left) = (below.len(), below.len().saturating_sub(st.room()));
            ui.label(RichText::new(below_note(n, left)).color(theme::WARNING));
            if left < n {
                let text = if n == 1 { "Move it up" } else { "Move them up" };
                if ui.add_enabled(!self.read_only, |ui: &mut egui::Ui| widgets::button(ui, text)).clicked() {
                    op = Some(Op::MoveUp);
                }
            }
        }
        ui.add_space(theme::SPACE_XS);

        let cells = placements(&tag.items);
        let hold = crate::herb_labels::current(ui.ctx()).bank_drag_hold;
        let cell = step - GAP;
        let drop_cell = match self.drag {
            Some(Drag { src: Source::Item(_) | Source::New(_), pos: Some(p) }) => self.grid.and_then(|g| g.cell_at(p)),
            _ => None,
        };
        let dragged = match self.drag {
            Some(Drag { src: Source::Item(i), .. }) => Some(i),
            _ => None,
        };
        // What the cells are sized to fit next pass (see [`cell_step`]).
        self.grid_room = Some(ui.available_height());
        let scrolled = widgets::hold_bars(ui, hold, |ui| egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            // An item held near the top or bottom edge scrolls the grid and the list
            // under it (the band: one cell).
            if let Some(Drag { src: Source::Item(_) | Source::New(_), pos: Some(p) }) = self.drag {
                if ui.clip_rect().x_range().contains(p.x) {
                    self.edge_scroll_drag(ui, p.y, step, self.grid_reach);
                }
            }
            // The game's rows, no more: drops land only in them.
            let rows = LAYOUT_ROWS;
            let size = vec2(frame_width(step), step * rows as f32 - GAP + 2.0 * FRAME);
            let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
            // The bank frame: the cells sit in a bordered panel.
            ui.painter().rect(outer, theme::RADIUS, theme::PANEL, egui::Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Inside);
            let area = outer.shrink(FRAME);
            let grid = Grid { origin: area.min, step, cell, rows, clip: ui.clip_rect() };
            // Only the rows in view are drawn, and only their items take part.
            let shown = grid.visible_rows();
            let taken: std::collections::HashSet<(i32, i32)> = cells.iter().copied().filter(|c| shown.contains(&c.1)).collect();
            let mut aim = None;
            for r in shown.clone() {
                for c in 0..GRID_COLS {
                    if !taken.contains(&(c, r)) && self.empty_cell(ui, st, grid.cell_rect(c, r), (c, r), drop_cell == Some((c, r))) {
                        aim = Some((c, r));
                    }
                }
            }
            if let Some(cell) = aim {
                self.aim_add(ui.ctx(), items, st, cell, expanded);
            }
            for (idx, &(c, r)) in cells.iter().enumerate().filter(|(_, c)| c.1 < LAYOUT_ROWS) {
                if let Some(o) = self.item_cell(ui, items, st, idx, grid.cell_rect(c, r), drop_cell == Some((c, r))) {
                    op = Some(o);
                }
            }
            self.grid = Some(grid);
            // One just added or duplicated: scrolled into view.
            if let Some(&(c, r)) = self.reveal.take().and_then(|i| cells.get(i)).filter(|c| c.1 < LAYOUT_ROWS) {
                ui.scroll_to_rect(grid.cell_rect(c, r), None);
            }
            // Those below the game's rows, listed under the grid in item order: they can
            // be dragged up or removed, but nothing is dropped among them.
            self.below = None;
            if below.is_empty() {
                return;
            }
            ui.add_space(theme::SPACE_S);
            widgets::muted(ui, "Below row 10:");
            let rows = (below.len() as i32 + GRID_COLS - 1) / GRID_COLS;
            let size = vec2(step * GRID_COLS as f32 - GAP, step * rows as f32 - GAP) + vec2(2.0 * FRAME, 2.0 * FRAME);
            let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
            ui.painter().rect(outer, theme::RADIUS, theme::PANEL, egui::Stroke::new(1.0, theme::BORDER), egui::StrokeKind::Inside);
            let list = Grid { origin: outer.shrink(FRAME).min, step, cell, rows, clip: ui.clip_rect() };
            for r in list.visible_rows() {
                for c in 0..GRID_COLS {
                    let Some(&idx) = below.get((r * GRID_COLS + c) as usize) else { break };
                    if let Some(o) = self.item_cell(ui, items, st, idx, list.cell_rect(c, r), false) {
                        op = Some(o);
                    }
                }
            }
            // The dragged item keeps its widget wherever it is.
            if let Some(k) = dragged.and_then(|d| below.iter().position(|&i| i == d)) {
                let (c, r) = (k as i32 % GRID_COLS, k as i32 / GRID_COLS);
                if !list.visible_rows().contains(&r) {
                    if let Some(o) = self.item_cell(ui, items, st, below[k], list.cell_rect(c, r), false) {
                        op = Some(o);
                    }
                }
            }
            self.below = Some(list);
        }));
        // The focused cell's ring reaches into the gaps round it: painted over its
        // neighbours, after every cell, in the scroll area's clip.
        if let Some(r) = self.ring.take() {
            widgets::paint_focus_ring(&ui.painter().with_clip_rect(scrolled.inner_rect.intersect(ui.clip_rect())), r, theme::RADIUS);
        }
        self.grid_reach = Reach::of(&scrolled);
        op
    }

    /// Scrolls the scroll area `ui` is in by this frame's [`edge_scroll`] for a drag at
    /// height `y`, and keeps frames coming while it does; nothing once it can't move that
    /// way (`reach`: last frame's), so a drag held over a grid shown whole costs no frames.
    fn edge_scroll_drag(&self, ui: &Ui, y: f32, band: f32, reach: Reach) {
        let d = edge_scroll(y, ui.clip_rect(), band, EDGE_SPEED, ui.input(|i| i.stable_dt));
        if reach.can_move(d) {
            // Each frame's own step, not eased: the speed is already the one wanted.
            ui.scroll_with_delta_animation(vec2(0.0, d), egui::style::ScrollAnimation::none());
            ui.ctx().request_repaint();
        }
    }

    /// Empty cell `cell` (column, row) at `rect` (`hovered`: a drop would land on it): a
    /// button named by its place, a gold "+" while hovered, focused or pressed and on the
    /// cell picks are aimed at. True when tapped.
    fn empty_cell(&mut self, ui: &mut Ui, st: &BankState, rect: Rect, (c, r): (i32, i32), hovered: bool) -> bool {
        // Hit areas meet, as the items' do.
        let hit = rect.expand(GAP / 2.0);
        if !ui.is_rect_visible(hit) {
            return false;
        }
        let resp = ui.interact(hit, Id::new(("bank-empty", st.open, c, r)), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(WidgetType::Button, !self.read_only, format!("Add to row {}, column {}", r + 1, c + 1)));
        let hot = self.drag.is_none() && (resp.hovered() || resp.has_focus() || resp.is_pointer_button_down_on());
        let aimed = self.add_at == Some((c, r)) && (self.add.is_open() || self.find_shown);
        let plus = !self.read_only && (hot || aimed);
        widgets::paint_bank_cell(ui, rect, hovered || (hot && !self.read_only), false, |p, cell| {
            if plus {
                p.text(cell.center(), Align2::CENTER_CENTER, "+", egui::FontId::proportional(theme::TITLE_SIZE), theme::GOLD_INK);
            }
        });
        if resp.has_focus() {
            self.ring = Some(rect);
        }
        resp.clicked()
    }

    /// Item `idx` of the open tag in its cell `rect` (`hovered`: a drop would land on
    /// it), with its menu, tap and drag; returns the edit asked for. Off screen it takes
    /// no part, unless it is the one dragged.
    fn item_cell(&mut self, ui: &mut Ui, items: &mut Items, st: &BankState, idx: usize, rect: Rect, hovered: bool) -> Option<Op> {
        let it = st.open_tag()?.items.get(idx)?;
        let dragged = match self.drag {
            Some(Drag { src: Source::Item(i), .. }) => Some(i),
            _ => None,
        };
        let mut op = None;
        // Hit areas meet, so the cells are as easy to hit as the grid allows.
        let hit = rect.expand(GAP / 2.0);
        // The dragged item keeps its widget wherever it is.
        if dragged != Some(idx) && !ui.is_rect_visible(hit) {
            return None;
        }
        let resp = ui.interact(hit, item_id(st.open, idx), widgets::drag_sense(ui, Sense::click_and_drag()));
        let label = items.label(it.id);
        resp.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, self.selected == Some(idx), &label));
        let hovered = resp.hovered() || hovered;
        widgets::paint_bank_cell(ui, rect, hovered, self.selected == Some(idx), |p, cell| {
            if dragged != Some(idx) {
                items.paint(ui.ctx(), p, cell, it.id);
            }
        });
        if resp.has_focus() {
            self.ring = Some(rect);
        }
        if let Some(k) = widgets::choose_option_on_release(&resp, || item_menu(&label).into_iter().map(|(_, e)| e).collect()) {
            match item_menu(&label)[k].0 {
                ItemAction::Swaps => self.open_swaps(idx, it.id),
                ItemAction::Icon => op = Some(Op::SetIcon(st.open, it.id)),
                // A copy in the first free cell (selected once added).
                ItemAction::Duplicate => op = Some(Op::AddItem(it.id)),
                ItemAction::Remove => op = Some(self.remove(idx, it.id)),
            }
        }
        let body = if items.name(it.id).is_some() { format!("Item {}", it.id) } else { "Not in the item list".to_owned() };
        let resp = widgets::item_tooltip(resp, &label, &body);
        if widgets::drag_gesture_held(ui, &resp, crate::herb_labels::current(ui.ctx()).bank_drag_hold) == DragGesture::Started {
            if self.may_edit() {
                self.drag = Some(Drag { src: Source::Item(idx), pos: resp.interact_pointer_pos() });
            }
        } else if widgets::tapped(&resp) {
            self.open_swaps(idx, it.id);
        }
        op
    }

    /// Removes item `idx` (id `id`): the selection goes (the indices after it shift), and
    /// its bank swaps panel with it.
    fn remove(&mut self, idx: usize, id: i32) -> Op {
        self.selected = None;
        if self.side == Side::Swaps(id) {
            self.set_side(Side::None);
        }
        Op::RemoveItem(idx)
    }

    /// Desktop keys for the selected item, while nothing else takes them (a field, a
    /// dialog, a menu, a drag, or the focus on another widget): Delete removes it (as its
    /// menu's Remove does), an arrow selects the next item that way (← → in reading
    /// order) and Alt+arrow moves it one cell within the game's rows (as a drop there
    /// would). Returns the edit.
    pub(super) fn keys(&mut self, ctx: &egui::Context, st: &BankState) -> Option<Op> {
        use egui::{Key, Modifiers};
        if widgets::android_like() || self.drag.is_some() || ctx.text_edit_focused() || ctx.memory(|m| m.top_modal_layer().is_some()) || egui::Popup::is_any_open(ctx) {
            return None;
        }
        let idx = self.selected?;
        let items = &st.open_tag()?.items;
        let id = items.get(idx)?.id;
        // The selected item, or nothing, has the focus: an arrow is then not egui's to
        // move the focus with.
        let own = item_id(st.open, idx);
        let focused = ctx.memory(|m| m.focused());
        if focused.is_some_and(|f| f != own) {
            return None;
        }
        const ARROWS: [(Key, (i32, i32)); 4] = [(Key::ArrowLeft, (-1, 0)), (Key::ArrowRight, (1, 0)), (Key::ArrowUp, (0, -1)), (Key::ArrowDown, (0, 1))];
        let (delete, moved, step) = ctx.input_mut(|i| {
            let delete = i.consume_key(Modifiers::NONE, Key::Delete);
            // Alt first: a plain arrow's check ignores Alt.
            let moved = ARROWS.iter().find(|(k, _)| i.consume_key(Modifiers::ALT, *k)).map(|a| a.1);
            let step = ARROWS.iter().find(|(k, _)| i.consume_key(Modifiers::NONE, *k)).map(|a| a.1);
            (delete, moved, step)
        });
        let cells = placements(items);
        let from = cells[idx];
        if delete {
            return self.may_edit().then(|| self.remove(idx, id));
        }
        if let Some((dc, dr)) = moved {
            let (c, r) = (from.0 + dc, from.1 + dr);
            if (0..GRID_COLS).contains(&c) && (0..LAYOUT_ROWS).contains(&r) && self.may_edit() {
                self.reveal = Some(idx);
                return Some(Op::Place(idx, c, r));
            }
            return None;
        }
        let next = step.and_then(|d| next_item(&cells, from, d))?;
        self.open_swaps(next, items[next].id);
        self.reveal = Some(next);
        if focused.is_some() {
            // The focus goes with the selection, and egui's own move of it is called off.
            ctx.memory_mut(|m| {
                m.move_focus(egui::FocusDirection::None);
                m.request_focus(item_id(st.open, next));
            });
        }
        None
    }

    /// Selects item `idx` (id `id`) and shows its bank swaps (the inspector's Bank swaps
    /// tab at Expanded).
    pub(super) fn open_swaps(&mut self, idx: usize, id: i32) {
        self.selected = Some(idx);
        self.tab = InspectorTab::BankSwaps;
        if self.side != Side::Swaps(id) {
            self.set_side(Side::Swaps(id));
            self.lines.reset();
            self.new_swap = false;
        }
    }

    pub(super) fn rename_row(&mut self, ui: &mut Ui) -> Option<Op> {
        let (i, text) = self.renaming.as_mut()?;
        let i = *i;
        let (mut save, mut cancel) = (false, false);
        let mut field = None;
        ui.horizontal_wrapped(|ui| {
            field = Some(text_input::field(ui, "bank-rename", text, "Tag name", 200.0).id);
            save = ui.add_enabled(!text.trim().is_empty(), |ui: &mut egui::Ui| widgets::primary_button(ui, "Rename")).clicked();
            cancel = widgets::button(ui, "Cancel").clicked();
        });
        self.rename_field = field;
        if cancel {
            self.drop_rename();
        }
        if save {
            // Closed by `commit` once the name is accepted.
            let name = self.renaming.as_ref()?.1.clone();
            return Some(Op::Rename(i, name));
        }
        None
    }

    /// Ends a drag once the pointer is up, dropping at the last position seen.
    pub(super) fn finish_drag(&mut self, ctx: &egui::Context, st: &BankState) -> Option<Op> {
        let d = self.drag.as_mut()?;
        if let Some(p) = ctx.input(|i| i.pointer.latest_pos()) {
            d.pos = Some(p);
        }
        if ctx.input(|i| i.pointer.any_down()) {
            ctx.request_repaint();
            return None;
        }
        let d = self.drag.take()?;
        match d.src {
            Source::Item(idx) => {
                let (c, r) = self.grid?.cell_at(d.pos?)?;
                Some(Op::Place(idx, c, r))
            }
            Source::New(id) => {
                let (c, r) = self.grid?.cell_at(d.pos?)?;
                Some(Op::AddItemAt(id, c, r))
            }
            Source::Tag(i) => {
                self.drag = Some(d); // tag_drop_index reads it
                let to = self.tag_drop_index();
                self.drag = None;
                to.filter(|&t| t != i && t < st.tags.len()).map(|t| Op::MoveTag(i, t))
            }
        }
    }

    /// The dragged icon follows the finger/pointer on top of everything: above the finger
    /// on touch (the cell under the finger keeps its gold edge, where it drops).
    pub(super) fn drag_overlay(&self, ctx: &egui::Context, items: &mut Items, st: &BankState) {
        let Some(Drag { src, pos: Some(p) }) = self.drag else { return };
        let id = match src {
            Source::Item(i) => st.open_tag().and_then(|t| t.items.get(i)).map(|it| it.id),
            Source::Tag(i) => st.tags.get(i).map(|t| t.icon),
            Source::New(id) => Some(id),
        };
        let Some(id) = id else { return };
        let size = self.grid.map_or(theme::TOUCH, |g| g.cell).max(36.0);
        let rect = drag_sprite_rect(p, size, widgets::finger_sized());
        let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, Id::new("bank-drag")));
        widgets::paint_slot(&painter, rect, false, true);
        items.paint(ctx, &painter, rect, id);
    }
}

/// The widget id of item `idx` of tag `open` in the grid.
fn item_id(open: usize, idx: usize) -> Id {
    Id::new(("bank-item", open, idx))
}

/// The item the selection goes to from cell `from` one step `(dc, dr)` away: ← and →
/// the one before or after it in reading order, ↑ and ↓ the nearest in its column that
/// way. `cells`: each item's cell ([`placements`]).
fn next_item(cells: &[(i32, i32)], from: (i32, i32), (dc, dr): (i32, i32)) -> Option<usize> {
    let order = |c: (i32, i32)| (c.1, c.0);
    let ahead = |c: (i32, i32)| match (dc, dr) {
        (1, 0) => order(c) > order(from),
        (-1, 0) => order(c) < order(from),
        (_, 1) => c.0 == from.0 && c.1 > from.1,
        _ => c.0 == from.0 && c.1 < from.1,
    };
    let near = |&i: &usize| {
        let c = cells[i];
        if dc == 0 { (c.1 - from.1).abs() } else { ((c.1 - from.1) * GRID_COLS + c.0 - from.0).abs() }
    };
    (0..cells.len()).filter(|&i| ahead(cells[i])).min_by_key(near)
}

/// Where the dragged item is drawn for a drag at `p`, `size` square: centred on the
/// pointer with a mouse; on `touch` wholly above the finger (its bottom edge SPACE_S over
/// it), so the finger never hides what it carries. The drop still goes where the finger is.
pub(super) fn drag_sprite_rect(p: egui::Pos2, size: f32, touch: bool) -> Rect {
    if touch {
        Rect::from_min_size(egui::pos2(p.x - size / 2.0, p.y - theme::SPACE_S - size), vec2(size, size))
    } else {
        Rect::from_center_size(p, vec2(size, size))
    }
}

/// The smallest tag slot: 40 on the phone (cells there can be smaller), 28 with a mouse.
fn rail_min(touch: bool) -> f32 {
    if touch {
        40.0
    } else {
        28.0
    }
}

/// The grid's step (a cell and the GAP after it) for the tag rail and the grid sharing
/// `width` (the bank's panels at their margins): the rail's slot is a cell, so the width
/// is cut in nine columns (ruling C2); where that slot would be under the rail's floor
/// (`touch`: the phone's 40), the floored rail is taken first and the rest cut in eight.
/// 20 to 80 (a cell of 77 holds a sprite at 2x). With a `height` (the desktop: the height
/// left under the header lines) it is also cut so the game's 10 rows fit it, but never
/// below 40 (or the width's step, if smaller): below that the grid scrolls.
pub(super) fn cell_step(width: f32, height: Option<f32>, touch: bool) -> f32 {
    // The central panel's margins and the bank frame around the cells.
    let central = 2.0 * theme::SPACE_S + 2.0 * FRAME;
    let cols = GRID_COLS as f32;
    let step = ((width - 2.0 * theme::SPACE_XS - central + 2.0 * GAP) / (cols + 1.0)).floor();
    let step = if step - GAP < rail_min(touch) { ((width - rail_width(rail_min(touch)) - central + GAP) / cols).floor() } else { step };
    let step = step.clamp(20.0, 80.0);
    match height {
        Some(h) => step.min(((h - 2.0 * FRAME + GAP) / LAYOUT_ROWS as f32).floor()).max(step.min(40.0)),
        None => step,
    }
}

/// The bank frame's width around the 8 columns of cells `step` apart.
pub(super) fn frame_width(step: f32) -> f32 {
    GRID_COLS as f32 * step - GAP + 2.0 * FRAME
}

/// The side of a tag slot in the rail for the grid's `step`: a cell, never under the
/// rail's floor.
pub(super) fn rail_side(step: f32, touch: bool) -> f32 {
    (step - GAP).max(rail_min(touch))
}

/// The tag rail's width for slots `side` square: SPACE_XS either side.
pub(super) fn rail_width(side: f32) -> f32 {
    side + 2.0 * theme::SPACE_XS
}

/// The grid's hint, in the platform's words. The phone's names moving too (a hold that
/// moves drags), on one line at 360 dp.
fn grid_hint() -> String {
    let (tap, more) = (widgets::tap_word(), widgets::more_word());
    if widgets::finger_sized() {
        let more = widgets::capitalised(more);
        format!("{tap}: bank swaps. {more} and move: drag. {more}: more.")
    } else {
        format!("{tap} an item for its bank swaps; {more} a tag or item for more.")
    }
}

/// The header's count: `used` cells of the game's rows ("49 / 80").
pub(super) fn used_label(used: usize) -> String {
    format!("{used} / {CELLS}")
}

/// Why the last edit was not made: a full tag is a warning (nothing went wrong), the
/// rest are errors.
pub(super) fn error_label(ui: &mut Ui, e: &Refusal) {
    let color = if *e == Refusal::Full { theme::WARNING } else { theme::DANGER };
    ui.label(RichText::new(e.to_string()).color(color));
}

/// How far to scroll this frame (`dt` seconds) for a drag at height `pointer_y` in a scroll
/// area showing `clip`: nothing outside the `band` along its top and bottom edges; inside
/// one, growing linearly to `max_speed * dt` at the edge and past it. Positive reveals what
/// is above (as `Ui::scroll_with_delta` takes it). In a view under two bands high each
/// band is half of it, so the two never overlap.
pub(super) fn edge_scroll(pointer_y: f32, clip: Rect, band: f32, max_speed: f32, dt: f32) -> f32 {
    let band = band.min(clip.height() / 2.0);
    if band <= 0.0 {
        return 0.0;
    }
    let depth = if pointer_y < clip.top() + band {
        clip.top() + band - pointer_y
    } else if pointer_y > clip.bottom() - band {
        -(pointer_y - (clip.bottom() - band))
    } else {
        return 0.0;
    };
    depth.clamp(-band, band) / band * max_speed * dt
}

/// What the warning above the grid says: `n` items below the game's rows, `left` of
/// them with no free cell to go to.
fn below_note(n: usize, left: usize) -> String {
    let (items, them) = if n == 1 { ("1 item is".to_owned(), "it") } else { (format!("{n} items are"), "them") };
    let head = format!("{items} below row 10, where the game can't show {them}");
    match left {
        0 => format!("{head}."),
        _ if left == n => format!("{head}; {} fit: remove some items first.", if n == 1 { "it doesn't" } else { "they don't" }),
        1 => format!("{head}; 1 still doesn't fit: remove some items first."),
        _ => format!("{head}; {left} still don't fit: remove some items first."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing outside the bands; inside one it grows to the full speed at the edge (and
    /// past it); the bottom band scrolls down (a negative delta), the top one up.
    #[test]
    fn edge_scroll_grows_toward_the_edge() {
        let clip = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(300.0, 400.0));
        let at = |y: f32| edge_scroll(y, clip, 40.0, 900.0, 0.1);
        assert_eq!(at(200.0), 0.0);
        assert_eq!(at(40.0), 0.0);
        assert_eq!(at(360.0), 0.0);
        assert!((at(380.0) + 45.0).abs() < 1e-3, "{}", at(380.0));
        assert!((at(400.0) + 90.0).abs() < 1e-3, "{}", at(400.0));
        assert!((at(420.0) + 90.0).abs() < 1e-3, "{}", at(420.0));
        assert!((at(20.0) - 45.0).abs() < 1e-3, "{}", at(20.0));
        assert!((at(-20.0) - 90.0).abs() < 1e-3, "{}", at(-20.0));
    }

    /// On touch the lifted item is drawn wholly above the finger (its bottom edge SPACE_S
    /// over it), centred across, so the finger never hides it.
    #[test]
    fn drag_sprite_is_above_the_finger_on_touch() {
        let p = egui::pos2(200.0, 300.0);
        let r = drag_sprite_rect(p, 40.0, true);
        assert!(r.bottom() < p.y, "{r:?}");
        assert_eq!(r.bottom(), p.y - theme::SPACE_S);
        assert_eq!(r.center().x, p.x);
        assert_eq!(r.size(), vec2(40.0, 40.0));
    }

    /// With a mouse the pointer sits on the item it carries.
    #[test]
    fn drag_sprite_is_centred_on_desktop() {
        let p = egui::pos2(200.0, 300.0);
        assert_eq!(drag_sprite_rect(p, 40.0, false), Rect::from_center_size(p, vec2(40.0, 40.0)));
    }

    /// The tag rail and the grid share the width: the rail's slot is a cell (never under
    /// its floor), and rail, the central panel's margins and the eight columns fit the
    /// phone's widths whole (ruling C2: no overflow at 360 and 412).
    #[test]
    fn cell_step_shares_the_width_with_the_rail() {
        for (w, touch, cell) in [(360.0, true, 33.0), (412.0, true, 39.0), (412.0, false, 39.0), (420.0, false, 40.0), (1000.0, false, 77.0)] {
            let step = cell_step(w, None, touch);
            let side = rail_side(step, touch);
            assert_eq!(step - GAP, cell, "{w} {touch}: the cell");
            assert!(side >= if touch { 40.0 } else { 28.0 }, "{w} {touch}: rail slot {side}");
            assert!(side >= step - GAP, "{w} {touch}: the slot is at least a cell");
            let used = rail_width(side) + 2.0 * theme::SPACE_S + 2.0 * FRAME + GRID_COLS as f32 * step - GAP;
            assert!(used <= w, "{w} {touch}: {used} wide");
        }
    }

    /// On the desktop the step is also capped so the game's 10 rows fit the height under
    /// the header lines (the bank frame's padding inside it), but never under 40 (below that
    /// the grid scrolls) nor over the width's step.
    #[test]
    fn cell_step_caps_to_the_height() {
        let wide = cell_step(1000.0, None, false);
        assert_eq!(wide, 80.0);
        // (600 - 2 * FRAME + GAP) / 10 = 59.3: 59.
        assert_eq!(cell_step(1000.0, Some(600.0), false), 59.0);
        let step = cell_step(1000.0, Some(600.0), false);
        assert!(LAYOUT_ROWS as f32 * step - GAP + 2.0 * FRAME <= 600.0, "the 10 rows fit");
        assert_eq!(cell_step(1000.0, Some(2000.0), false), wide, "room to spare: the width's step");
        assert_eq!(cell_step(1000.0, Some(200.0), false), 40.0, "too low: 40, and it scrolls");
        // A width's step already under 40 is kept.
        let narrow = cell_step(360.0, None, false);
        assert!(narrow < 40.0, "{narrow}");
        assert_eq!(cell_step(360.0, Some(200.0), false), narrow);
    }

    /// A view shorter than two bands (a phone in landscape): each band is half of it, so
    /// the bottom half scrolls down and the top half up, still from 0 at the middle.
    #[test]
    fn edge_scroll_halves_the_bands_in_a_short_view() {
        let clip = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(300.0, 60.0));
        let at = |y: f32| edge_scroll(y, clip, 40.0, 900.0, 0.1);
        assert_eq!(at(30.0), 0.0);
        assert!((at(45.0) + 45.0).abs() < 1e-3, "{}", at(45.0));
        assert!((at(60.0) + 90.0).abs() < 1e-3, "{}", at(60.0));
        assert!((at(15.0) - 45.0).abs() < 1e-3, "{}", at(15.0));
    }
}
