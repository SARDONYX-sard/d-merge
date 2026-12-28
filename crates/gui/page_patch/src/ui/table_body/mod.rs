//! The rows of the mod table: draggable, or read-only with only the checkboxes active.
//!
//! ```text
//! [☑] ±  a/Nemesis_..  Paraglider  Nemesis  nexusmods.com/..  1
//!  ^check ^flag ^path   ^name       ^type    ^site             ^priority   <- [`Columns`]
//! ```
//! Both tables draw a row with the same cells, in that order ([`cells`]), each in a column: the
//! table's (`row.col`), or one of the draggable row's own ([`col`]). Only how a row is laid out
//! differs: the draggable one in a row of its own (`egui_dnd`), the read-only one in the table.
//! What the rows tell of the conflicts is [`conflicts`].

mod cells;
mod conflicts;

use gui_shared::settings::pages::patch::mod_item::ModItem;

pub(super) use self::conflicts::{Links, RowConflicts, paint_links};
use super::label_ext::ROW_HEIGHT;

/// The widths of a row's cells, left to right. See the module docs.
#[derive(Debug, Clone, Copy)]
struct Columns {
    check: f32,
    flag: f32,
    path: f32,
    name: f32,
    mod_type: f32,
    site: f32,
    priority: f32,
}

impl Columns {
    /// From the table's widths, in the order of the module docs.
    const fn of([check, flag, path, name, mod_type, site, priority]: [f32; 7]) -> Self {
        Self { check, flag, path, name, mod_type, site, priority }
    }
}

/// The directory that a glob looks into: all paths it finds start with it. Without a glob, `dir` itself.
///
/// e.g. `D:\GAME\mods\*` -> `D:\GAME\mods\`, `D:/Skyrim/Data` -> `D:/Skyrim/Data`
pub(super) fn before_glob(dir: &str) -> &str {
    let Some(glob) = dir.find(['*', '?', '[', '{']) else { return dir };
    let before = dir.get(..glob).unwrap_or_default();
    before.rfind(['/', '\\']).and_then(|separator| before.get(..=separator)).unwrap_or_default()
}

/// `path` without the directory `dir` it is in, if it is. `/` and `\` are the same, and so is the case.
///
/// e.g. `D:/GAME/mods/Paraglider/Nemesis_Engine/mod/para`, `D:\GAME\mods\` -> `Paraglider/Nemesis_Engine/mod/para`
fn relative_to<'p>(path: &'p str, dir: &str) -> &'p str {
    let is_separator = |byte: u8| matches!(byte, b'/' | b'\\');
    let is_same = |a: u8, b: u8| a.eq_ignore_ascii_case(&b) || (is_separator(a) && is_separator(b));
    let dir = dir.trim_end_matches(['/', '\\']);

    let Some((start, rest)) = path.split_at_checked(dir.len()) else { return path };
    let is_in = !dir.is_empty() && start.bytes().zip(dir.bytes()).all(|(a, b)| is_same(a, b));
    match rest.strip_prefix(['/', '\\']) {
        Some(relative) if is_in && !relative.is_empty() => relative,
        _ => path,
    }
}

/// A clicked checkbox: `(Shift held, mod id, its new state)`.
pub(super) type CheckClick = (bool, String, bool);

/// The first and the last row drawn, by their index in the list, and where they are: where a row off
/// screen would be. See [`RowConflicts::place_picked_off_screen`].
type Drawn = ((usize, egui::Rect), (usize, egui::Rect));

/// Position each draggable cell independently so a widget cannot shift later columns.
fn col<R>(ui: &mut egui::Ui, rect: egui::Rect, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(layout), add_contents).inner
}

/// Keeps `checked`, the last checkbox clicked, in `click`.
fn note_click(click: &mut Option<CheckClick>, checked: Option<CheckClick>) {
    if checked.is_some() {
        *click = checked;
    }
}

/// The rows of the mod table, and what they need: the same for both tables, drawn by
/// [`Self::draggable`] or [`Self::check_only`].
pub(super) struct TableBody<'a, 'c> {
    /// All the mods, by priority.
    pub(super) items: &'a mut [ModItem],
    /// The paths are shown from here on: see [`before_glob`].
    pub(super) mods_dir: &'a str,
    /// Inner horizontal bounds measured from the header.
    pub(super) cells: [egui::Rangef; 7],
    pub(super) conflicts: &'a mut RowConflicts<'c>,
}

/// Keep stripes neutral and never blend them into selection or conflict colors.
fn paint_background(
    painter: &egui::Painter,
    visuals: &egui::Visuals,
    rect: egui::Rect,
    index: usize,
    dragged: bool,
    tint: Option<egui::Color32>,
) {
    if dragged {
        painter.rect_filled(rect, egui::CornerRadius::ZERO, visuals.widgets.active.bg_fill);
    }
    let fill = if let Some(tint) = tint {
        tint
    } else if !dragged && index.is_multiple_of(2) {
        if visuals.dark_mode { egui::Color32::from_white_alpha(12) } else { egui::Color32::from_black_alpha(12) }
    } else {
        return;
    };
    painter.rect_filled(rect, egui::CornerRadius::ZERO, fill);
}

impl TableBody<'_, '_> {
    /// Handle drag-and-drop reordering of mods and Shift-click range selection.
    ///
    /// Every row takes its place, as `egui_dnd` finds where to drop by them, but only the rows on screen
    /// have their cells: with 300 mods, about 30 of them.
    pub(super) fn draggable(self, body: &mut egui_extras::TableBody) -> Option<CheckClick> {
        let Self { items, mods_dir, cells, conflicts } = self;
        let columns = Columns::of(cells.map(|cell| cell.span()));
        let margin = body.ui_mut().visuals().table.cell_margin;
        let row_size = egui::vec2(cells[6].max - cells[0].min + margin.sum().x, ROW_HEIGHT);
        let mut click: Option<CheckClick> = None;

        // Include vertical padding in the row itself so adjacent backgrounds meet.
        body.ui_mut().spacing_mut().item_spacing.y = 0.0;
        let dnd = egui_dnd::dnd(body.ui_mut(), egui::Id::unique("mod_list_dnd"));
        let response = dnd.show_vec(items, |ui, item, handle, state| {
            let row_rect = egui::Rect::from_min_size(ui.min_rect().min, row_size);
            let row_rect = ui.allocate_rect(row_rect, egui::Sense::hover()).rect;
            if !state.dragged && !ui.is_rect_visible(row_rect) {
                conflicts.link(row_rect, &item.id); // A line goes to it all the same.
                return;
            }

            let visuals = ui.visuals();
            let tint = conflicts.tint(visuals, &item.id);
            paint_background(ui.painter(), visuals, row_rect, state.index, state.dragged, tint);

            // Under the row's widgets: a right click anywhere on the row.
            let row = ui.interact(row_rect, ui.scope_id().with("mod_row_menu"), egui::Sense::click());
            conflicts.menu(&row, &item.id);
            conflicts.link_row(&row, row_rect, &item.id);

            // Translate with the dragged row, preserving the header's column offsets.
            let dx = row_rect.left() + f32::from(margin.left) - cells[0].min;
            let rects =
                cells.map(|x| egui::Rect::from_x_y_ranges(x, row_rect.y_range()).translate(egui::vec2(dx, 0.0)));
            col(ui, rects[0], |ui| note_click(&mut click, cells::check(ui, item, columns.check, conflicts)));
            col(ui, rects[1], |ui| cells::flag(ui, item, columns.flag, conflicts));
            col(ui, rects[2], |ui| cells::path(ui, item, mods_dir, columns.path));
            col(ui, rects[3], |ui| handle.ui(ui, |ui| cells::name(ui, item, columns.name)));
            col(ui, rects[4], |ui| cells::mod_type(ui, item, columns.mod_type));
            col(ui, rects[5], |ui| cells::site(ui, item, columns.site, conflicts));
            col(ui, rects[6], |ui| cells::priority(ui, item, columns.priority));
        });

        // Priorities by the new order: the first mod is `1`.
        if response.final_update().is_some() {
            for (index, item) in items.iter_mut().enumerate() {
                item.priority = index.saturating_add(1);
            }
        }
        click
    }

    /// The read-only view: only the `enabled` checkboxes respond, as the rows are filtered or sorted.
    ///
    /// `rows`: indices into `items`, in the order to show. Only the rows on screen are laid out.
    pub(super) fn check_only(self, body: egui_extras::TableBody, rows: &[u32]) -> Option<CheckClick> {
        let Self { items, mods_dir, cells, conflicts } = self;
        // The last fetch found nothing: `items` is empty, while `rows` may still be the old list's.
        if items.is_empty() {
            return None;
        }

        let columns = Columns::of(cells.map(|cell| cell.span()));
        let mut click: Option<CheckClick> = None;
        let mut drawn: Option<Drawn> = None;

        body.rows(ROW_HEIGHT, rows.len(), |mut row| {
            let index = row.index();
            let Some(&at) = rows.get(index) else { return };
            let Some(item) = items.get_mut(at as usize) else { return };

            let mut row_rect = egui::Rect::NOTHING;
            row.col(|ui| {
                row_rect = egui::Rect::from_x_y_ranges(cells[0].min..=cells[6].max, ui.max_rect().y_range());

                // The last row drawn so far, and the first if none was before.
                let this = (index, row_rect);
                drawn = Some((drawn.map_or(this, |(first, _)| first), this));

                // A painter over the whole row: the cell's own would clip it to the checkbox.
                let painter = egui::Painter::new(ui.ctx().clone(), ui.layer_id(), row_rect);
                let tint = conflicts.tint(ui.visuals(), &item.id);
                paint_background(&painter, ui.visuals(), row_rect, index, false, tint);

                note_click(&mut click, cells::check(ui, item, columns.check, conflicts));
            });
            row.col(|ui| cells::flag(ui, item, columns.flag, conflicts));
            row.col(|ui| cells::path(ui, item, mods_dir, columns.path));
            row.col(|ui| cells::name(ui, item, columns.name));
            row.col(|ui| cells::mod_type(ui, item, columns.mod_type));
            row.col(|ui| cells::site(ui, item, columns.site, conflicts));
            row.col(|ui| cells::priority(ui, item, columns.priority));

            // A right click anywhere on the row.
            let row = row.response();
            conflicts.menu(&row, &item.id);
            conflicts.link_row(&row, row_rect, &item.id);
        });
        conflicts.place_picked_off_screen((rows, items), drawn);

        click
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_are_shown_from_the_directory_of_the_mods_on() {
        let shown = |path, data_dir| relative_to(path, before_glob(data_dir));

        assert_eq!(shown(r"D:\GAME\mods\Para\mod\para", r"D:\GAME\mods\*"), r"Para\mod\para");
        assert_eq!(shown("D:/game/mods/Para/mod/para", r"D:\GAME\mods\*"), "Para/mod/para");
        assert_eq!(shown("D:/Data/Nemesis_Engine/mod/para", "D:/Data"), "Nemesis_Engine/mod/para");

        assert_eq!(shown("para", "D:/Data"), "para", "the id of a VFS mod");
        assert_eq!(shown("D:/Data2/para", "D:/Data"), "D:/Data2/para");
        assert_eq!(shown("D:/Data", "D:/Data"), "D:/Data");
        assert_eq!(shown("para", ""), "para");
        assert_eq!(shown("a/para", "*"), "a/para");
    }
}
