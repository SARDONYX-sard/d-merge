//! One path under each group's tabs: object ancestors, then the XML at the cursor.
use egui_tree::view::TreeSource;

use crate::patch::{
    EditorResult, FocusAt,
    editor_area::EditorPane,
    tree::{Graph, ObjectTree},
};

impl EditorPane {
    pub(super) fn crumbs_row(
        &mut self,
        ui: &mut egui::Ui,
        graph: &Graph,
        id: &str,
        graph_view: bool,
        result: &mut EditorResult,
    ) {
        if !graph_view {
            self.refresh_crumbs();
        }
        let xml = if graph_view { &[][..] } else { self.crumbs.as_ref().map_or(&[][..], |(_, path)| path.as_slice()) };

        // Follow the graph's canonical parents even when the explorer is filtered or closed.
        let source = ObjectTree { graph, changed_only: false };
        let mut path = std::iter::successors(graph.node_of(id), |&node| source.parent(node)).collect::<Vec<_>>();
        path.reverse();

        egui::ScrollArea::horizontal()
            .id_salt(("object_path", id))
            .stick_to_right(true)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (index, &node) in path.iter().enumerate() {
                        if index > 0 {
                            ui.weak("›");
                        }
                        let name = graph.short_name(node);
                        let label = if name.is_empty() { graph.id(node) } else { name };
                        let text = egui::RichText::new(label).small();
                        let button = egui_widgets::glass::Button::new(text).ghost().small();
                        if ui.add(button).on_hover_text(graph.label(node)).clicked() {
                            result.definition = Some((graph.id(node).to_owned(), 0));
                        }
                    }
                    // Let the scroll area clip the whole path. Truncating individual tags
                    // to the remaining width would hide the cursor after a long object path.
                    for (index, crumb) in xml.iter().enumerate() {
                        if index > 0 || !path.is_empty() {
                            ui.weak("›");
                        }
                        let text = egui::RichText::new(&crumb.label).small();
                        let text = if index.saturating_add(1) == xml.len() { text.strong() } else { text };
                        if ui.add(egui_widgets::glass::Button::new(text).ghost().small()).clicked() {
                            let at = egui_code_editor::text_pos::LinePos { line: crumb.line, column: crumb.column };
                            self.focus = Some(FocusAt::At(at));
                        }
                    }
                });
            });
    }
}
