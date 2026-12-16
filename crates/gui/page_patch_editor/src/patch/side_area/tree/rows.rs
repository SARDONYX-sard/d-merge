//! The rows of the tree: their lines, `▶` / `▼`, the object, and its right-click menu.
//!
//! ```text
//! │ ├ ▶ #0094 hkbBehaviorGraphData        a click selects, a double click keeps it open
//! │ └ ▼ #0095 hkbStateMachine  Root       `▶` / `▼` opens / closes
//! │     #0097 hkbClipGenerator            dimmed: open under another parent
//! ```

use gui_shared::i18n::{I18nKey, I18nMap};

use super::{
    INDENT, MAX_INDENT_LEVELS, TreeEvent, indent,
    label::{Uncommitted, object_button},
};
use crate::patch::{
    side_area::{
        explorer::{fixed_row, row_height},
        object_list::{RowAction, row_menu},
    },
    tree::{Graph, MAX_STICKY, Row, TreeState},
};

/// What [`show`] drew.
pub(super) struct Shown {
    pub(super) event: Option<TreeEvent>,
    /// What is seen of the list, for the rows pinned over it.
    pub(super) view: egui::Rect,
    /// A row's height with the spacing after it.
    pub(super) step: f32,
}

/// Draws the rows seen (up and down only, as VS Code's explorer: a row is cut with `…`).
///
/// `(selected, focused)`: the selected object; the keyboard is in the tree.
pub(super) fn show(
    ui: &mut egui::Ui,
    graph: &Graph,
    state: &mut TreeState,
    (selected, focused): (Option<&str>, bool),
    (i18n, uncommitted): (&I18nMap, Uncommitted<'_>),
) -> Shown {
    let height = row_height(ui);
    let spacing = ui.spacing().item_spacing.y;
    let scroll = egui::ScrollArea::vertical().id_salt("nemesis_tree").auto_shrink(false);
    let scroll = scrolled(scroll, state, (height, spacing));

    let mut event = None;
    let guides = state.active_guides();
    let output = scroll.show_rows(ui, height, state.rows().len(), |ui, range| {
        for index in range {
            let row = state.rows()[index];
            let is_selected = selected == Some(graph.id(row.node));

            let mut lines = row.lines();
            lines.depth = lines.depth.min(MAX_INDENT_LEVELS);
            egui_tree::guides::paint(ui, lines, index, (height, INDENT), &guides);
            if let Some(clicked) = row_ui(ui, graph, (row, index), height, (is_selected, focused), (i18n, uncommitted))
            {
                event = Some(clicked);
            }
        }
    });

    state.scroll.note(&output);

    Shown { event, view: output.inner_rect, step: height + spacing }
}

/// Scroll the requested row into view below its pinned parents.
fn scrolled(mut scroll: egui::ScrollArea, state: &mut TreeState, sizes: (f32, f32)) -> egui::ScrollArea {
    let Some(row) = state.scroll_to.take() else { return scroll };

    if let Some(offset) = state.offset_for(row, sizes, MAX_STICKY) {
        scroll = scroll.vertical_scroll_offset(offset);
    }

    scroll
}

/// One row: its indent, `▶` / `▼`, and the object. Returns what a click on it asked for.
fn row_ui(
    ui: &mut egui::Ui,
    graph: &Graph,
    (row, index): (Row, usize),
    height: f32,
    (is_selected, focused): (bool, bool),
    (i18n, uncommitted): (&I18nMap, Uncommitted<'_>),
) -> Option<TreeEvent> {
    let mut event = None;
    fixed_row(ui, height, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        ui.add_space(indent(row.depth));

        if ui.add_enabled(row.expandable, egui_widgets::glass::Button::new(glyph(row)).ghost().small()).clicked() {
            event = Some(TreeEvent::SetOpen(row.node, !row.open));
        }

        let response = object_button(ui, graph, row.node, (is_selected, row.dimmed), uncommitted);
        if response.clicked() {
            event = Some(TreeEvent::Select(index));
        }
        if response.double_clicked() {
            event = Some(TreeEvent::Menu(index, RowAction::KeepOpen));
        }
        if focused && is_selected {
            egui_tree::list::cursor_frame(ui, response.rect);
        }

        response.context_menu(egui_widgets::glass::frost::menu_contents(|ui| {
            if let Some(picked) = menu(ui, graph, (row, index), i18n) {
                event = Some(picked);
                ui.close();
            }
        }));
    });
    event
}

/// `▼` open, `▶` closed, ` ` nothing to open.
const fn glyph(row: Row) -> &'static str {
    match (row.expandable, row.open) {
        (true, true) => "▼",
        (true, false) => "▶",
        (false, _) => " ",
    }
}

/// A row's right-click menu: the same as the flat list's, then what only a tree has.
fn menu(ui: &mut egui::Ui, graph: &Graph, (row, index): (Row, usize), i18n: &I18nMap) -> Option<TreeEvent> {
    if let Some(picked) = row_menu(ui, i18n, graph.is_new(row.node), graph.is_changed(row.node)) {
        return Some(TreeEvent::Menu(index, picked));
    }
    if !row.expandable {
        return None;
    }

    ui.separator();
    let below = [
        (I18nKey::ExpandAllBelow, egui_widgets::glass::Icon::ChevronsUpDown, true),
        (I18nKey::CollapseAllBelow, egui_widgets::glass::Icon::ChevronsDownUp, false),
    ];
    let mut picked = None;
    for (label, icon, open) in below {
        if ui.add(egui_widgets::glass::MenuItem::new(i18n.t(label)).glyph(icon).close_on_click(true)).clicked() {
            picked = Some(TreeEvent::SetOpenBelow(row.node, open));
        }
    }
    picked
}
