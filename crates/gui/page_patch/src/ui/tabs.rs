//! A choice of a few, all of them in view.
use egui_widgets::glass::{Button, Palette};

/// All tabs have this size: as wide as `Lenient`, the longest.
const TAB_SIZE: egui::Vec2 = egui::vec2(62.0, 26.0);

/// `( Error | Warn |[Info]| Debug | Trace )`. Returns whether another one was chosen.
///
/// One track for all. Only the current one has a background of its own, in the accent color.
pub(super) fn tabs<'t, T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    current: &mut T,
    choices: impl IntoIterator<Item = (T, &'t str)>,
) -> bool {
    let mut is_changed = false;
    let track = egui::Frame::new().fill(Palette::get(ui.ctx()).fill2).corner_radius(8).inner_margin(2);
    track.show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (choice, label) in choices {
                let is_on = choice == *current;
                let tab = Button::selectable(is_on, label).min_size(TAB_SIZE);
                let tab = if is_on { tab.primary() } else { tab.ghost() };
                if ui.add(tab).clicked() && !is_on {
                    *current = choice;
                    is_changed = true;
                }
            }
        });
    });
    is_changed
}
