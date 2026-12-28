//! The mod table and its toolbar. What it shows is decided in [`crate::visible_mods`].

use std::rc::Rc;

use egui_widgets::{
    HoverMarkdown as _,
    glass::{Button, Checkbox, ComboBox, Icon, Palette, TableHead, TextEdit},
};
use gui_shared::{
    i18n::I18nKey,
    patch::UserPatchAsk,
    settings::{
        DataMode,
        pages::patch::{mod_item, mod_list::SortColumn},
    },
};
use mod_info::ModType;

use super::{
    PatchView,
    table_body::{Links, RowConflicts, TableBody, before_glob, paint_links},
};
use crate::{
    user_patch_deps::OffMod,
    visible_mods::{self, is_dnd_allowed},
};

impl PatchView<'_> {
    /// The central panel with the toolbar and the table.
    pub(super) fn ui_mod_list(&mut self, ui: &mut egui::Ui) {
        let rows = self.read_only_rows();

        {
            let settings = &*self.ctx.settings;
            let user_patch =
                crate::run::uses_user_patch(settings).then(|| crate::run::user_patch_priority(settings.mod_list()));
            self.page.conflicts.refresh_marks(settings.mod_list(), user_patch, settings.behavior.apply_user_patch);
        }
        self.page.conflicts.refresh_relations();
        self.page.user_patch_deps.refresh(self.ctx.settings);

        egui::CentralPanel::default().frame(self.ctx.panel_frame).show(ui, |ui| {
            ui.add_space(10.0);
            self.render_toolbar(ui, rows.as_deref());
            self.render_table(ui, rows.as_deref());
        });
    }

    /// The rows of the read-only view, or `None` while the table is the draggable list itself.
    fn read_only_rows(&mut self) -> Option<Rc<[u32]>> {
        let settings = &*self.ctx.settings;
        if is_dnd_allowed(&settings.view_state) {
            self.page.visible.invalidate(); // a drag may reorder the list
            return None;
        }
        Some(self.page.visible.rows(settings.mod_list(), settings.behavior.mode, &settings.view_state))
    }

    /// `rows`: of the read-only view, in which the list is locked.
    fn render_toolbar(&mut self, ui: &mut egui::Ui, rows: Option<&[u32]>) {
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(40.0);
            let heading = egui::RichText::new(self.ctx.i18n.t(I18nKey::ModsListTitle))
                .color(Palette::get(ui.ctx()).text)
                .size(24.0)
                .strong();
            ui.label(heading).on_hover_markdown(self.ctx.i18n.t(I18nKey::ModsListTitleHover));
            self.selected_label(ui, rows);

            ui.separator();
            self.ui_search_bar(ui);

            ui.separator();

            // -- Normalize Button
            if ui
                .add(
                    Button::new(self.ctx.i18n.t(I18nKey::NormalizeButton))
                        .glyph(Icon::TextAlignJustify)
                        .min_size(egui::vec2(100.0, 40.0)),
                )
                .on_hover_markdown(self.ctx.i18n.t(I18nKey::NormalizeHover))
                .clicked()
            {
                mod_item::reorder_mods_priorities(self.ctx.settings.mod_list_mut());
                if matches!(self.ctx.settings.behavior.mode, DataMode::Manual) {
                    mod_item::dedup_mods_by_id(self.ctx.settings.mod_list_mut());
                }
                self.page.visible.invalidate();
            }

            // -- Lock Button
            if rows.is_some() {
                let button = Button::new(self.ctx.i18n.t(I18nKey::LockButton))
                    .glyph(Icon::Lock)
                    .min_size(egui::vec2(90.0, 40.0))
                    .danger();
                let hover_text = self.ctx.i18n.t(I18nKey::LockButtonHover);

                if ui.add(button).on_hover_markdown(hover_text).clicked() {
                    visible_mods::unlock(&mut self.ctx.settings.view_state);
                }
            }

            ui.separator();
            if self.reload_button(ui) {
                ui.add(egui::Spinner::new());
            }
            ui.colored_label(self.page.list_message.color.resolve(ui.visuals()), &self.page.list_message.message);
            let user_patch = Button::new(self.ctx.i18n.t(I18nKey::UserPatchTitle)).min_size(egui::vec2(0.0, 36.0));
            let scan =
                Button::new(self.ctx.i18n.t(I18nKey::ConflictScan)).glyph(Icon::Layers).min_size(egui::vec2(0.0, 36.0));
            let mut required = user_patch.desired_size(ui).x + scan.desired_size(ui).x + ui.spacing().item_spacing.x;
            if self.page.conflicts.is_scanning() || self.page.conflicts.is_stale() {
                required += ui.spacing().interact_size.x;
            }
            if self.user_patch_has_off_mods() {
                required += ui.spacing().interact_size.x;
            }
            if ui.available_size_before_wrap().x < required {
                ui.end_row();
                ui.set_row_height(36.0);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.conflict_button(ui, user_patch, scan);
            });
        });
    }

    /// `Check conflicts`, which runs the merge up to what each mod changes.
    fn conflict_button(&mut self, ui: &mut egui::Ui, user_patch: Button, scan: Button) {
        let i18n = self.ctx.i18n;
        let busy = self.page.conflicts.is_scanning() || self.page.run.is_running();
        if busy && self.page.conflicts.is_scanning() {
            ui.add(egui::Spinner::new());
        }
        if ui.add(user_patch).on_hover_text(i18n.t(I18nKey::UserPatchHover)).clicked() {
            self.page.user_patch_ask = Some(UserPatchAsk::Toggle);
        }
        self.user_patch_warning(ui);
        if ui.add_enabled(!busy, scan).on_hover_markdown(i18n.t(I18nKey::ConflictScanHover)).clicked() {
            self.page.scan_conflicts(ui.ctx(), self.ctx.settings, self.ctx.runtime);
        }
        if self.page.conflicts.is_stale() {
            ui.colored_label(ui.visuals().warn_fg_color, "⚠").on_hover_text(i18n.t(I18nKey::ConflictStale));
        }
    }

    fn user_patch_has_off_mods(&self) -> bool {
        self.page.user_patch_deps.off(self.ctx.settings.mod_list()).next().is_some()
    }

    /// `⚠` next to the user patch while mods it was made with are off. A click shows where it uses them. The
    /// tooltip names them:
    ///
    /// ```text
    /// - The Ultimate Dodge Mod (tudm)
    /// - zcbe                              <- not in the list
    /// ```
    fn user_patch_warning(&mut self, ui: &mut egui::Ui) {
        if !self.user_patch_has_off_mods() {
            return;
        }
        let mark = egui::RichText::new("⚠").color(ui.visuals().warn_fg_color);
        let mark = ui.add(egui::Label::new(mark).sense(egui::Sense::click()));
        let mark = mark.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_ui(|ui| {
            ui.label(self.ctx.i18n.t(I18nKey::UserPatchModsOff));
            for OffMod { code, name } in self.page.user_patch_deps.off(self.ctx.settings.mod_list()) {
                match name {
                    Some(name) => ui.label(format!("- {name} ({code})")),
                    None => ui.label(format!("- {code}")),
                };
            }
        });
        if mark.clicked() {
            self.page.user_patch_ask = Some(UserPatchAsk::ShowProblems);
        }
    }

    /// Shows `<selected> / <total>`, and `<hits> hits` while searching.
    fn selected_label(&self, ui: &mut egui::Ui, rows: Option<&[u32]>) {
        let selected_count = self.ctx.settings.mod_list().iter().filter(|item| item.enabled).count();
        let total_count = self.ctx.settings.mod_list().len();
        let selected_label = self.ctx.i18n.t(I18nKey::SelectedLabel);

        ui.label(format!("{selected_count} / {total_count}")).on_hover_text(selected_label);
        if !self.ctx.settings.view_state.filter_text.trim().is_empty() {
            ui.separator();
            let hits_label = self.ctx.i18n.t(I18nKey::SearchHitsLabel);
            ui.label(format!("{} {hits_label}", rows.map_or(0, <[u32]>::len)));
        }
    }

    fn reload_button(&self, ui: &mut egui::Ui) -> bool {
        // -- Reload Button
        let is_fetching = self.page.fetch.is_fetching();
        if is_fetching {
            ui.add_enabled(false, Button::new("").glyph(Icon::RefreshCwOff).min_size(egui::Vec2::splat(40.0)));
        } else {
            if ui
                .add(Button::new("").glyph(Icon::RefreshCcw).min_size(egui::Vec2::splat(40.0)))
                .on_hover_text(format!("{} (Ctrl + R)", self.ctx.i18n.t(I18nKey::ReloadButton)))
                .clicked()
            {
                self.page.fetch_mods(self.ctx.settings);
            }
        }

        is_fetching
    }

    /// Renders the search bar: filter text field, column selector
    fn ui_search_bar(&mut self, ui: &mut egui::Ui) {
        ui.add(Icon::Search);
        let search_hint = format!("{}...", self.ctx.i18n.t(I18nKey::SearchLabel));
        ui.add(
            TextEdit::singleline(&mut self.ctx.settings.view_state.filter_text)
                .hint_text(search_hint)
                .desired_width((ui.available_width() * 0.2).clamp(100.0, 240.0)),
        );

        let has_text = !self.ctx.settings.view_state.filter_text.is_empty();
        let clear = ui.add_enabled(has_text, Button::new("").glyph(Icon::X).ghost());
        if clear.on_hover_text(self.ctx.i18n.t(I18nKey::ClearButton)).clicked() {
            self.ctx.settings.view_state.filter_text.clear();
        }

        let items = [
            (None, self.ctx.i18n.t(I18nKey::FilterTextAll)),
            (Some(SortColumn::Id), self.ctx.i18n.t(I18nKey::ColumnId)),
            (Some(SortColumn::Name), self.ctx.i18n.t(I18nKey::ColumnName)),
            (Some(SortColumn::ModType), self.ctx.i18n.t(I18nKey::ColumnModType)),
            (Some(SortColumn::Site), self.ctx.i18n.t(I18nKey::ColumnSite)),
            (Some(SortColumn::Priority), self.ctx.i18n.t(I18nKey::ColumnPriority)),
        ];

        let filter_column = &mut self.ctx.settings.view_state.filter_column;
        let mut index = items.iter().position(|(column, _)| column == filter_column).unwrap_or(0);
        if ComboBox::from_id_salt("filter_column")
            .width(100.0)
            .show_index(ui, &mut index, items.len(), |i| items[i].1)
            .changed()
        {
            *filter_column = items[index].0;
        }
    }

    /// Renders the scroll area and [`egui_extras::TableBuilder`].
    fn render_table(&mut self, ui: &mut egui::Ui, rows: Option<&[u32]>) {
        let table_max_height = ui.available_height() * 0.97;
        let changed_width = {
            // The real space of this panel (the window size setting is not the panel width).
            let total_width = ui.available_width();
            let changed = (self.page.prev_table_width - total_width).abs() > 0.5;
            if changed {
                self.page.prev_table_width = total_width;
            }
            changed
        };

        egui::ScrollArea::vertical()
            .max_height(table_max_height)
            // Fill the width instead of shrinking to the table.
            .auto_shrink([false, true])
            .scroll_bar_rect(egui::Rect::everything_above(20.0))
            .show(ui, |ui| {
                const MARGIN: f32 = 8.0;
                // Left of the table: the lines from the picked mod to those it meets. See `paint_links`.
                const LINK_GUTTER: f32 = 18.0;
                const CHECKBOX_WIDTH: f32 = 24.0;
                const FLAG_WIDTH: f32 = 18.0;
                /// The head row: as glass's `h-10`, a little lower to keep the list long.
                const HEAD_HEIGHT: f32 = 28.0;

                ui.add_space(MARGIN * 2.0);
                let (rect, gutter) = {
                    let mut rect = ui.available_rect_before_wrap().shrink2(egui::vec2(MARGIN, 0.0));
                    let gutter = (rect.min.x, rect.min.x + LINK_GUTTER);
                    rect.min.x += LINK_GUTTER;
                    (rect, gutter)
                };

                let [id_width, name_width, mod_type_width, site_width, priority_width] = {
                    let table_width = rect.width();

                    // Text-sized columns: `NemesisExt` just fits; the priority header (with the sort
                    // arrow) is not squashed.
                    let spacing = ui.spacing();
                    let padding = spacing.button_padding.x.mul_add(2.0, spacing.item_spacing.x);
                    let head_width = |key| text_width(ui, self.ctx.i18n.t(key)) + TableHead::EXTRA_WIDTH;
                    let mod_type_width = (text_width(ui, ModType::NemesisExt.as_str()) + padding)
                        .max(head_width(I18nKey::ColumnModType));
                    let priority_width = head_width(I18nKey::ColumnPriority);
                    let (id_width, name_width) = (table_width * 0.20, table_width * 0.28);

                    // Site gets the rest. Computed here (not `Column::remainder`): egui_extras keeps a
                    // remainder column's width in sync with the window only when it is the last one.
                    let gaps = spacing.item_spacing.x * 7.0;
                    let fixed = CHECKBOX_WIDTH + FLAG_WIDTH + id_width + name_width + mod_type_width + priority_width;
                    let site_width = (table_width - fixed - gaps).max(80.0);

                    [id_width, name_width, mod_type_width, site_width, priority_width]
                };

                // | checkbox | + - | id | name | mod type | site (fills the rest) | priority |
                // NOTE: The column border is the resize handle: keep the columns resizable. Not the last
                // one: its handle would be on the scroll bar, and take its drags.
                let mut asked = None;
                let mut links = Links::default();
                let mut checked = None;
                let mut cells = [egui::Rangef::NOTHING; 7];
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    egui_extras::TableBuilder::new(ui)
                        .striped(false) // Both views paint stripes only on unhighlighted rows.
                        .sense(egui::Sense::click()) // the rows' right-click menu
                        .auto_shrink([false, true])
                        .column(egui_extras::Column::exact(CHECKBOX_WIDTH)) // checkbox
                        .column(egui_extras::Column::exact(FLAG_WIDTH)) // `+`, `-`
                        .column(Self::resizable_column(id_width, changed_width)) // id
                        .column(Self::resizable_column(name_width, changed_width)) // name
                        .column(Self::resizable_column(mod_type_width, changed_width)) // mod type
                        .column(Self::resizable_column(site_width, changed_width).clip(true)) // site
                        .column(egui_extras::Column::exact(priority_width)) // priority
                        .header(HEAD_HEIGHT, |mut header| self.render_table_header(&mut header, rows, &mut cells))
                        .body(|mut body| {
                            let mut conflicts = {
                                let i18n = self.ctx.i18n;
                                RowConflicts {
                                    scan: &self.page.conflicts,
                                    selected: &self.page.selected_rows,
                                    label: i18n.t(I18nKey::ConflictShow),
                                    hovers: (
                                        i18n.t(I18nKey::ConflictWinsHover),
                                        i18n.t(I18nKey::ConflictLosesHover),
                                        i18n.t(I18nKey::ConflictResolvedHover),
                                    ),
                                    dead_hover: i18n.t(I18nKey::ConflictDeadHover),
                                    asked: None,
                                    links: Links::default(),
                                }
                            };

                            let (data_dir, mod_list) = self.ctx.settings.data_dir_and_mod_list_mut();
                            let table = TableBody {
                                items: if self.page.fetch.last_was_empty { &mut [] } else { mod_list },
                                mods_dir: before_glob(data_dir),
                                cells,
                                conflicts: &mut conflicts,
                            };
                            checked = match rows {
                                None => table.draggable(&mut body),
                                Some(rows) => table.check_only(body, rows),
                            };
                            asked = conflicts.asked;
                            links = conflicts.links;
                        });
                });

                paint_links(ui.painter(), ui.visuals(), gutter, &links);
                if let Some(click) = checked {
                    self.handle_check(rows, click);
                } else if let Some(id) = links.clicked {
                    self.select_row(ui.input(|i| i.modifiers), rows, id);
                }

                if let Some(id) = asked {
                    self.page.conflicts.inspected = Some(id);
                    if self.page.conflicts.current.is_none() {
                        self.page.scan_conflicts(ui.ctx(), self.ctx.settings, self.ctx.runtime);
                    }
                }
            });
    }

    fn select_row(&mut self, modifiers: egui::Modifiers, rows: Option<&[u32]>, id: String) {
        let selected = &mut self.page.selected_rows;
        let anchor = &mut self.page.selection_anchor;
        let items = self.ctx.settings.mod_list();
        let displayed = |index: usize| {
            let at = rows.map_or(index, |rows| rows[index] as usize);
            items.get(at).map(|item| item.id.as_str())
        };
        let position = |id: &str| (0..rows.map_or(items.len(), <[u32]>::len)).find(|&i| displayed(i) == Some(id));
        if modifiers.shift
            && let Some(from) = anchor.as_deref().and_then(position)
            && let Some(to) = position(&id)
        {
            if !modifiers.ctrl {
                selected.clear();
            }
            selected.extend((from.min(to)..=from.max(to)).filter_map(displayed).map(str::to_owned));
        } else {
            let deselect = selected.contains(&id) && (modifiers.ctrl || selected.len() == 1) && !modifiers.shift;
            if !modifiers.ctrl {
                selected.clear();
            }
            if deselect {
                selected.remove(&id);
            } else {
                selected.insert(id.clone());
            }
            *anchor = Some(id);
        }
        let single = if selected.len() == 1 { selected.iter().next() } else { None };
        self.page.conflicts.set_picked(single.map(String::as_str));
    }

    fn handle_check(&mut self, rows: Option<&[u32]>, (shift, id, enabled): super::table_body::CheckClick) {
        let anchor = &mut self.page.check_anchor;
        let items = self.ctx.settings.mod_list_mut();
        let selected = &self.page.selected_rows;
        if selected.len() > 1 && selected.contains(&id) {
            // The checkbox already toggled the clicked item. Match it without touching filtered-out mods.
            let apply = |item: &mut mod_item::ModItem| {
                if selected.contains(&item.id) {
                    item.enabled = enabled;
                }
            };
            if let Some(rows) = rows {
                for &index in rows {
                    if let Some(item) = items.get_mut(index as usize) {
                        apply(item);
                    }
                }
            } else {
                items.iter_mut().for_each(apply);
            }
            *anchor = Some(id);
            return;
        }
        let applied = shift
            && anchor.as_deref().is_some_and(|from| match rows {
                Some(rows) => visible_mods::apply_visible_range(rows, items, from, &id, enabled),
                None => visible_mods::apply_range(items, from, &id, enabled),
            });
        // A search or reload may have removed the previous anchor.
        if !applied {
            *anchor = Some(id);
        }
    }

    /// Creates a resizable column that also resets to `width`
    /// whenever the table's total width changes.
    ///
    /// `egui_extras::Column` cannot simultaneously support `initial` (user
    /// resizable) and automatic width tracking.  This helper switches to
    /// `exact` for exactly one frame when `changed_width` is `true`, giving
    /// egui a concrete measurement to anchor the new layout.
    fn resizable_column(width: f32, changed_width: bool) -> egui_extras::Column {
        if changed_width { egui_extras::Column::exact(width) } else { egui_extras::Column::initial(width) }
            .resizable(true)
    }

    /// Renders the table header row with sortable column buttons.
    fn render_table_header(
        &mut self,
        header: &mut egui_extras::TableRow<'_, '_>,
        rows: Option<&[u32]>,
        cells: &mut [egui::Rangef; 7],
    ) {
        let i18n = self.ctx.i18n;
        // Keep the inner bounds, including the offsets from margins and resize handles.
        header.col(|ui| {
            cells[0] = ui.max_rect().x_range();
            self.checkbox_header_button(ui, rows);
        });
        header.col(|ui| {
            cells[1] = ui.max_rect().x_range();
            ui.add(TableHead::new("±").plain()).on_hover_markdown(i18n.t(I18nKey::ConflictScanHover));
        });
        let labels = [
            (I18nKey::ColumnId, SortColumn::Id),
            (I18nKey::ColumnName, SortColumn::Name),
            (I18nKey::ColumnModType, SortColumn::ModType),
            (I18nKey::ColumnSite, SortColumn::Site),
            (I18nKey::ColumnPriority, SortColumn::Priority),
        ];
        for (cell, (key, column)) in cells[2..].iter_mut().zip(labels) {
            header.col(|ui| {
                *cell = ui.max_rect().x_range();
                self.header_button(ui, i18n.t(key), column);
            });
        }
    }

    /// The "check all / uncheck all" box in the header. It affects the mods on screen: all of them
    /// in the draggable table (`rows` = `None`), else only those of the read-only view.
    fn checkbox_header_button(&mut self, ui: &mut egui::Ui, rows: Option<&[u32]>) {
        // The cell's look (its border), with the box in its middle.
        let cell = ui.add(TableHead::new("").plain()).rect;
        {
            if ui.put(cell, Checkbox::without_text(&mut self.page.check_all)).clicked() {
                let check_all = self.page.check_all;
                let items = self.ctx.settings.mod_list_mut();
                match rows {
                    None => items.iter_mut().for_each(|item| item.enabled = check_all),
                    Some(rows) => {
                        for &row in rows {
                            if let Some(item) = items.get_mut(row as usize) {
                                item.enabled = check_all;
                            }
                        }
                    }
                }
            }
        }
    }

    /// One sortable head cell: a click sorts by `column`, or turns the order if it is sorted by it
    /// already. The column sorted by shows its arrow.
    fn header_button(&mut self, ui: &mut egui::Ui, label: &str, column: SortColumn) {
        let view = &self.ctx.settings.view_state;
        let sorted = (view.sort_column == column).then_some(view.sort_asc);
        if ui.add(TableHead::new(label).sorted(sorted)).clicked() {
            visible_mods::toggle_sort(&mut self.ctx.settings.view_state, column);
        }
    }
}

/// Width of `text` drawn as a button label (no wrapping).
fn text_width(ui: &egui::Ui, text: &str) -> f32 {
    egui::WidgetText::from(text)
        .into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button)
        .size()
        .x
}

#[cfg(test)]
mod tests {
    use gui_shared::{i18n::I18nMap, settings::pages::patch::PatchSettings};

    use super::*;
    use crate::{PatchPage, PatchPageCtx};

    const URL: &str = "https://example.com/mod";

    struct TableTest {
        ctx: egui::Context,
        runtime: tokio::runtime::Runtime,
        i18n: I18nMap,
        page: PatchPage,
        settings: PatchSettings,
    }

    impl TableTest {
        fn new() -> Self {
            let ctx = egui::Context::default();
            let palette = egui_glass::Palette::dark();
            Palette::install(&ctx, palette, palette, 1.0);
            let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
            let mut settings = PatchSettings::default();
            for id in ["first", "second", "third", "fourth"] {
                settings.mod_list_mut().push(mod_item::ModItem {
                    id: id.into(),
                    site: URL.into(),
                    ..Default::default()
                });
            }
            Self { ctx, runtime, i18n: I18nMap::new(), page: PatchPage::default(), settings }
        }

        fn frame(&mut self, input: egui::RawInput, rows: Option<&[u32]>) -> egui::FullOutput {
            let Self { ctx, runtime, i18n, page, settings } = self;
            let mut output = ctx.run_ui(input, |ui| {
                let ctx = PatchPageCtx {
                    panel_frame: egui::Frame::NONE,
                    settings,
                    i18n,
                    runtime,
                    log: &mut Default::default(),
                    notify: &mut Default::default(),
                    show_log_window: &Default::default(),
                };
                PatchView { page, ctx }.render_table(ui, rows);
            });
            output.textures_delta.clear();
            output
        }

        fn click(&mut self, rows: Option<&[u32]>, label: &str, modifiers: egui::Modifiers) {
            self.click_cell(rows, label, modifiers, false);
        }

        fn click_cell(&mut self, rows: Option<&[u32]>, label: &str, modifiers: egui::Modifiers, checkbox: bool) {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 500.0));
            let mut input = egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::ModifiersChanged(modifiers)],
                ..Default::default()
            };
            let output = self.frame(input.clone(), rows);
            let mut pos = output
                .shapes
                .into_iter()
                .find_map(|shape| match shape.shape {
                    egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect().center()),
                    _ => None,
                })
                .expect("row should be visible");
            if checkbox {
                // Left panel margin, conflict gutter, cell margin and half the checkbox column.
                pos.x = 8.0 + 18.0 + 4.0 + 12.0;
            }
            for pressed in [true, false] {
                input.events = vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers },
                ];
                self.frame(input.clone(), rows);
            }
        }
    }

    #[test]
    fn checkbox_applies_to_selected_rows_and_preserves_their_anchor() {
        use egui::Modifiers;
        for rows in [None, Some(&[2, 3, 0][..])] {
            let mut table = TableTest::new();
            table.click(rows, "first", Modifiers::NONE);
            table.click(rows, "third", Modifiers::CTRL);
            let selected = table.page.selected_rows.clone();
            table.click_cell(rows, "first", Modifiers::NONE, true);
            let checks = |t: &TableTest| t.settings.mod_list().iter().map(|m| m.enabled).collect::<Vec<_>>();
            assert_eq!(checks(&table), [true, false, true, false]);
            table.click_cell(rows, "fourth", Modifiers::NONE, true);
            assert_eq!(checks(&table), [true, false, true, true]);
            table.click_cell(rows, "first", Modifiers::NONE, true);
            assert_eq!(checks(&table), [false, false, false, true]);
            assert_eq!(table.page.selected_rows, selected);
            assert_eq!(table.page.selection_anchor.as_deref(), Some("third"));
            assert_eq!(table.page.check_anchor.as_deref(), Some("first"));
        }
    }

    #[test]
    fn checking_a_range_matches_the_clicked_state_and_skips_hidden_mods() {
        use egui::Modifiers;
        let mut table = TableTest::new();
        table.settings.mod_list_mut()[2].enabled = true;
        table.click(None, "first", Modifiers::NONE);
        table.click(None, "fourth", Modifiers::SHIFT);
        let rows = Some(&[2, 3, 0][..]);
        table.click_cell(rows, "fourth", Modifiers::NONE, true);
        let checks = table.settings.mod_list().iter().map(|m| m.enabled).collect::<Vec<_>>();
        assert_eq!(checks, [true, false, true, true]);
        table.click_cell(rows, "third", Modifiers::NONE, true);
        assert!(table.settings.mod_list().iter().all(|item| !item.enabled));
    }

    #[test]
    fn only_the_rows_on_screen_have_their_cells() {
        let mut table = TableTest::new();
        table.settings.mod_list_mut().clear();
        for index in 0..300 {
            table.settings.mod_list_mut().push(mod_item::ModItem {
                id: format!("mod{index}"),
                site: URL.into(),
                ..Default::default()
            });
        }
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 500.0));
        let wheel = egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -1.0e6),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        };
        let mut drawn = |events: Vec<egui::Event>| -> Vec<String> {
            let output = table.frame(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, None);
            let texts = output.shapes.into_iter().filter_map(|shape| match shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            });
            texts.filter(|text| text.starts_with("mod")).collect()
        };

        drawn(Vec::new());
        let top = drawn(Vec::new());
        assert!(top.len() < 40 && top[0] == "mod0", "{top:?}");

        // The rows off screen take their places: the end of the list is where it was.
        drawn(vec![egui::Event::PointerMoved(screen.center()), wheel]);
        let bottom = (0..200).map(|_| drawn(Vec::new())).last().unwrap();
        assert!(bottom.len() < 40 && bottom.last().is_some_and(|id| id == "mod299"), "{bottom:?}");
    }

    #[test]
    fn row_selection_never_changes_checks() {
        use egui::Modifiers;
        for rows in [None, Some(&[2, 3, 0][..])] {
            let mut table = TableTest::new();
            table.settings.mod_list_mut()[1].enabled = true;
            let checks = |t: &TableTest| t.settings.mod_list().iter().map(|m| m.enabled).collect::<Vec<_>>();
            let before = checks(&table);
            table.click(rows, "first", Modifiers::NONE);
            table.click(rows, "third", Modifiers::CTRL);
            assert_eq!(table.page.selected_rows.len(), 2);
            assert_eq!(checks(&table), before);
            table.click(rows, "first", Modifiers::SHIFT);
            assert_eq!(table.page.selected_rows.len(), 3);
            assert!(table.page.selected_rows.contains(if rows.is_none() { "second" } else { "fourth" }));
            assert_eq!(checks(&table), before);
            table.click(rows, "first", Modifiers::CTRL);
            assert!(!table.page.selected_rows.contains("first"));
            assert!(table.page.conflicts.picked().is_none());
            table.click(rows, "third", Modifiers::NONE);
            assert_eq!(table.page.conflicts.picked(), Some("third"));
            assert_eq!(checks(&table), before);
        }
    }

    #[test]
    fn shift_click_replaces_a_filtered_out_anchor() {
        let mut table = TableTest::new();
        let rows = Some(&[1, 2, 3][..]);
        table.click(None, "first", egui::Modifiers::NONE);
        table.click(rows, "second", egui::Modifiers::SHIFT);
        table.click(rows, "fourth", egui::Modifiers::SHIFT);
        assert_eq!(table.page.selected_rows.len(), 3);
        assert!(!table.page.selected_rows.contains("first"));
        assert!(table.settings.mod_list().iter().all(|item| !item.enabled));
    }

    #[test]
    fn site_starts_at_the_same_position_in_draggable_and_sorted_rows() {
        let mut table = TableTest::new();
        for width in [1200.0, 1500.0] {
            let mut site_x = |rows: Option<&[u32]>| {
                let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 500.0));
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                table
                    .frame(input, rows)
                    .shapes
                    .into_iter()
                    .find_map(|shape| match shape.shape {
                        egui::Shape::Text(t) if t.galley.text() == URL => Some(t.pos.x),
                        _ => None,
                    })
                    .expect("URL should be visible")
            };
            // The table applies resized column widths on the following frame.
            site_x(None);
            let dragged = site_x(None);
            let sorted = site_x(Some(&[0]));
            assert!((dragged - sorted).abs() <= 1.0, "{width}: {dragged} vs {sorted}");
        }
    }
}
