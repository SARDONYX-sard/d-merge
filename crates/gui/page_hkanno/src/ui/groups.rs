//! The editor groups, as VS Code's (see `egui_dock_area`): each a bar of tabs and the editor of the
//! one it shows, side by side, one above the other, or in a window of its own. A tab dragged from a
//! group's bar goes onto another's, beside a group (a new one), or out of the window.
//!
//! ```text
//! ┌ group 0 (active) ──────────────────┬ group 1 ───────────────┐
//! │ [attack.hkx ✖] [idle.hkx ●]  [Open]│ [walk.hkx ✖]           │
//! │ the editor of idle.hkx             │ the editor of walk.hkx │
//! └────────────────────────────────────┴────────────────────────┘
//! ```
//!
//! A file's tab keeps its own editor, so a group is only which tabs are its (each tab's `group`) and
//! the one it shows; where the groups are, and which one is active, is [`TabGroups`]'s. The active
//! group (the one last clicked) has the keys; the page's bars (the file, the toolbar, Problems, the
//! preview) are of its shown tab, [`HkannoPage`]'s `active`.

use egui_dock_area::{GroupId, Moved, TabDrags, TabGroups, TabGroupsHost};
use egui_widgets::{TabAction, glass::Button};
use fast_hash::HashMap;
use gui_shared::i18n::I18nKey;

use crate::{HkannoPage, HkannoPageCtx};

/// The groups, docked, and the tab each shows. See the module docs.
#[derive(Debug, Default)]
pub(crate) struct Groups {
    /// Dragged: a tab, by its input path.
    pub(crate) layout: TabGroups<String>,
    /// The input path of the tab each group shows; none for a group without tabs.
    shown: HashMap<GroupId, String>,
}

/// Draws each group.
struct Host<'a, 'c> {
    page: &'a mut HkannoPage,
    ctx: &'a mut HkannoPageCtx<'c>,
}

impl TabGroupsHost for Host<'_, '_> {
    type Item = String;

    #[inline]
    fn tab_groups(&mut self) -> &mut TabGroups<String> {
        &mut self.page.groups.layout
    }

    fn group_ui(&mut self, ui: &mut egui::Ui, group: GroupId, drags: &mut TabDrags<'_, String>) {
        self.page.group_bar(ui, self.ctx, group, drags);
        let Some(index) = self.page.shown_in(group) else {
            ui.centered_and_justified(|ui| ui.weak(self.ctx.i18n.t(I18nKey::HkannoEmptyMessage)));
            return;
        };

        if group == self.page.groups.layout.active() {
            self.page.active = index;
            self.page.editor(ui, self.ctx);
        } else {
            // Drawn as if active, without the keys: they are the active group's.
            let (active_tab, keys) = (self.page.active, std::mem::take(&mut self.page.key_commands));
            self.page.active = index;
            self.page.editor(ui, self.ctx);
            (self.page.active, self.page.key_commands) = (active_tab, keys);
        }
    }

    fn group_title(&mut self, group: GroupId) -> String {
        self.page.shown_in(group).map_or_else(String::new, |at| self.page.tabs[at].title().to_owned())
    }
}

impl HkannoPage {
    /// The index of the tab of `path`.
    fn index_of(&self, path: &str) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.settings.input_path == path)
    }

    /// The index of the tab `group` shows.
    fn shown_in(&self, group: GroupId) -> Option<usize> {
        self.index_of(self.groups.shown.get(&group)?)
    }

    /// Every group, docked, in all the room of `ui`; then what was dropped, pressed or closed.
    pub(super) fn groups_ui(&mut self, ui: &mut egui::Ui, ctx: &mut HkannoPageCtx<'_>) {
        self.tidy_groups();
        let output = TabGroups::show(ui, "hkanno_groups", &mut Host { page: self, ctx });
        if let Some(moved) = output.moved {
            self.move_tab(moved);
        } else if let Some(shown) = self.shown_in(self.groups.layout.active()) {
            self.active = shown; // e.g. another group was pressed
        }
        self.tidy_groups();
    }

    /// The groups as the tabs are: a tab of a group that is gone (e.g. its window was closed) is the
    /// active group's, a group with no tab goes (but one), and each shows one of its tabs.
    pub(crate) fn tidy_groups(&mut self) {
        let Self { tabs, groups: Groups { layout, shown }, active, .. } = self;
        for tab in tabs.iter_mut().filter(|tab| !layout.contains(tab.group)) {
            tab.group = layout.active();
        }
        layout.retain(|group| tabs.iter().any(|tab| tab.group == group));
        shown.retain(|group, path| {
            layout.contains(*group) && tabs.iter().any(|tab| tab.group == *group && tab.settings.input_path == *path)
        });

        // The active tab is the one the active group shows.
        if let Some(tab) = tabs.get(*active).filter(|tab| tab.group == layout.active()) {
            let path = &tab.settings.input_path;
            if shown.get(&tab.group) != Some(path) {
                shown.insert(tab.group, path.clone());
            }
        }
        for group in layout.ids() {
            if !shown.contains_key(&group)
                && let Some(first) = tabs.iter().find(|tab| tab.group == group)
            {
                shown.insert(group, first.settings.input_path.clone());
            }
        }
        if let Some(index) = self.shown_in(self.groups.layout.active()) {
            self.active = index;
        }
    }

    /// The tab of `path` goes to the group it was dropped on, shown there.
    fn move_tab(&mut self, Moved { item: path, to, .. }: Moved<String>) {
        let Some(at) = self.index_of(&path) else { return };
        self.tabs[at].group = to;
        self.show_tab(at);
    }

    /// The tab at `index` is the one its group shows, and that group the active one.
    pub(crate) fn show_tab(&mut self, index: usize) {
        let tab = &self.tabs[index];
        self.groups.shown.insert(tab.group, tab.settings.input_path.clone());
        self.groups.layout.activate(tab.group);
        self.active = index;
    }

    /// `│ attack.hkx ✖ │ idle.hkx ● │ ...  [Open]`: the tabs of `group`, VS Code's
    /// ([`egui_widgets::EditorTab`]), each told to the dock to be dragged. `●`: unsaved edits; red /
    /// yellow: the file has errors / warnings. `[Open]` in the active group's.
    fn group_bar(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &mut HkannoPageCtx<'_>,
        group: GroupId,
        drags: &mut TabDrags<'_, String>,
    ) {
        let menu = egui_widgets::TabMenu::from_texts(gui_shared::i18n::tab_menu_texts(ctx.i18n));
        let mut picked = None;
        let mut open = None;
        let active = group == self.groups.layout.active();
        let shown_path = self.groups.shown.get(&group).map(String::as_str);
        ui.horizontal(|ui| {
            let scroll = egui::ScrollArea::horizontal().id_salt("hkanno_tab_scroll").show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0; // the tabs touch, with a line between them
                    for (i, tab) in self.tabs.iter().enumerate().filter(|(_, tab)| tab.group == group) {
                        let worst = egui_code_editor::problems::worst(&tab.editor_diagnostics);
                        let tone = worst.map(|severity| severity.color(ui.visuals()));
                        let focused = ui.memory(|m| m.has_focus(tab.editor_id()));
                        let path = tab.settings.input_path.as_str();
                        let shown = egui_widgets::EditorTab::new(tab.title(), shown_path == Some(path))
                            .focused(focused)
                            .modified(tab.dirty)
                            .tone(tone)
                            .hover(path)
                            .show(ui);
                        let more = |ui: &mut egui::Ui| {
                            super::tab_menu(ui, tab, ctx.i18n);
                            None
                        };
                        if let Some(action) = shown.action(&menu, |action| (i, action), more) {
                            picked = Some(action);
                        }
                        drags.tab(&shown.response, tab.title(), true, || path.to_owned());
                    }
                });
            });
            drags.bar(scroll.inner_rect);

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let open_button = Button::new(ctx.i18n.t(I18nKey::OpenButton));
                if active && ui.add(open_button).on_hover_text(ctx.i18n.t(I18nKey::HkannoOpenHover)).clicked() {
                    open =
                        gui_shared::rfd::FileDialog::new().add_filter("Havok Animation", &["hkx", "xml"]).pick_files();
                }
            });
        });

        if let Some(files) = open {
            self.open(files.into_iter().map(|p| p.display().to_string()), ctx);
        }
        let unsaved = match picked {
            Some((at, TabAction::Show)) => {
                self.show_tab(at);
                false
            }
            Some((at, TabAction::Close)) => {
                self.close(at);
                false
            }
            Some((at, TabAction::CloseOthers)) => self.close_in(group, |index| index != at),
            Some((at, TabAction::CloseToTheRight)) => self.close_in(group, |index| index > at),
            Some((_, TabAction::CloseAll)) => self.close_in(group, |_| true),
            // No preview tabs here: every file opened stays.
            Some((_, TabAction::KeepOpen)) | None => false,
        };
        if unsaved {
            ctx.notify.error(ctx.i18n.t(I18nKey::HkannoTabUnsaved).to_owned());
        }
    }

    /// Closes the tabs of group `group` at the indices `close` says. See [`Self::close_where`].
    fn close_in(&mut self, group: GroupId, close: impl Fn(usize) -> bool) -> bool {
        let of_group: Vec<bool> = self.tabs.iter().map(|tab| tab.group == group).collect();
        self.close_where(|index| of_group[index] && close(index))
    }
}

#[cfg(test)]
mod tests {
    use egui_dock_area::{Area, Axis, Dropped, Half, Place, Target};

    use super::*;
    use crate::tab::HkannoTab;

    /// Tabs of the files `paths`, in group 0, the first active.
    fn page(paths: &[&str]) -> HkannoPage {
        let tabs = paths.iter().map(|path| HkannoTab::blank(path)).collect();
        let mut page = HkannoPage { tabs, ..HkannoPage::default() };
        page.tidy_groups();
        page
    }

    fn drop(page: &mut HkannoPage, path: &str, (from, target): (Place, Target)) {
        let dropped = Dropped { item: path.to_owned(), from, target };
        let moved = page.groups.layout.place(dropped).unwrap();
        page.move_tab(moved);
        page.tidy_groups();
    }

    /// Right of the only group.
    fn beside() -> Target {
        Target::Beside(Place::default(), Axis::Horizontal, Half::Second)
    }

    /// Each group: the tab it shows.
    fn shown(page: &HkannoPage) -> Vec<&str> {
        page.groups.layout.ids().map(|group| page.groups.shown[&group].as_str()).collect()
    }

    /// Dragged beside its group, a tab is a new group's, shown and active; dragged back onto it,
    /// the emptied group goes.
    #[test]
    fn a_tab_makes_a_group_beside_and_goes_back() {
        let mut page = page(&["a.hkx", "b.hkx"]);
        drop(&mut page, "b.hkx", (Place::default(), beside()));
        assert_eq!(shown(&page), ["a.hkx", "b.hkx"], "the group it left shows another");
        assert_eq!((page.groups.layout.active(), page.active), (page.tabs[1].group, 1), "the new group, active");

        let second = Place::new(Area::Main, vec![Half::Second]);
        let first = Place::new(Area::Main, vec![Half::First]);
        drop(&mut page, "b.hkx", (second, Target::Join(first, 1)));
        assert_eq!(shown(&page), ["b.hkx"], "the emptied group went");
        assert!(page.tabs.iter().all(|tab| tab.group == page.groups.layout.active()));
    }

    /// Closing the last tab of a group closes it; the active tab is of the group left.
    #[test]
    fn a_group_without_tabs_goes() {
        let mut page = page(&["a.hkx", "b.hkx"]);
        drop(&mut page, "b.hkx", (Place::default(), beside()));
        page.close(1);
        page.tidy_groups();
        assert_eq!(shown(&page), ["a.hkx"]);
        assert_eq!(page.tabs[page.active].settings.input_path, "a.hkx");
    }

    /// A tab shown (e.g. its file was opened again) is shown in its own group, active then.
    #[test]
    fn a_tab_is_shown_in_its_group() {
        let mut page = page(&["a.hkx", "b.hkx", "c.hkx"]);
        drop(&mut page, "b.hkx", (Place::default(), beside()));
        page.show_tab(2);
        page.tidy_groups();
        assert_eq!((page.active, page.groups.layout.active()), (2, 0));
        assert_eq!(shown(&page), ["c.hkx", "b.hkx"]);
    }

    /// The tabs of a group that is gone (its window was closed) come to the active group.
    #[test]
    fn the_tabs_of_a_closed_window_come_back() {
        let mut page = page(&["a.hkx", "b.hkx"]);
        drop(&mut page, "b.hkx", (Place::default(), Target::NewWindow(egui::Rect::ZERO)));
        let window = page.groups.layout.active();
        assert!(page.groups.layout.close(window));
        page.tidy_groups();
        assert_eq!(page.groups.layout.ids().count(), 1);
        assert!(page.tabs.iter().all(|tab| tab.group == page.groups.layout.active()));
    }
}
