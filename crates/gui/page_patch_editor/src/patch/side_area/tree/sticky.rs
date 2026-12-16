//! The parents of the rows scrolled to, pinned over the top of the tree, as VS Code's sticky
//! scroll: without them, a long list of children shows nothing of what they belong to.

use super::{
    TreeEvent, indent,
    label::{Uncommitted, object_button},
};
use crate::patch::tree::{Graph, MAX_STICKY, TreeState};

/// Draws them over the top of `view` (what is seen of the list). `step`: a row's height with its
/// spacing. A click selects one.
pub(super) fn show(
    ui: &mut egui::Ui,
    graph: &Graph,
    state: &TreeState,
    (view, step): (egui::Rect, f32),
    uncommitted: Uncommitted<'_>,
) -> Option<TreeEvent> {
    let rows = state.sticky_rows(step, MAX_STICKY);
    if rows.is_empty() {
        return None;
    }

    // Cover the scrolling labels beneath the pinned parents.
    let area = {
        #[expect(clippy::cast_precision_loss, reason = "a few rows")]
        let height = rows.len() as f32 * step;
        egui::Rect::from_min_size(view.min, egui::vec2(view.width(), height))
    };
    egui_widgets::glass::frost::paint_sheet(ui.painter(), area, egui::CornerRadius::ZERO);
    ui.painter().hline(area.x_range(), area.bottom(), ui.visuals().widgets.noninteractive.bg_stroke);

    let mut event = None;
    let mut band = ui.new_child(egui::UiBuilder::new().max_rect(area));
    band.set_clip_rect(area);
    for row in rows {
        let line = state.rows()[row];
        band.horizontal(|ui| {
            ui.add_space(indent(line.depth));
            if object_button(ui, graph, line.node, (false, false), uncommitted).clicked() {
                event = Some(TreeEvent::Select(row));
            }
        });
    }
    event
}
