//! Where the popups of the page open. Each at its button, on the side with room. A click beside one closes it.
//!
//! ```text
//! (VFS)(Manual) [SE ▼]  [Skyrim] D:\GAME\mods\*   [⚙ Options 6/7 ▼]
//!                                                ┌ [`below`] ───────┐
//!    mod list                                    │                  │
//! ┌ [`above`] ───────────────┐                   └──────────────────┘
//! └──────────────────────────┘
//! [Log ▲] [More ▲] [Clear]          [Patch] [Health Result]
//! ```
//! A button that opens a popup has a mark for it ([`ABOVE_MARK`], [`BELOW_MARK`]): the others act at once.
use egui_widgets::glass::frost;

/// Between a button and its popup.
const GAP: f32 = 6.0;

/// At the end of a button whose popup opens above it.
pub(super) const ABOVE_MARK: &str = "▲";
/// At the end of a button whose popup opens below it.
pub(super) const BELOW_MARK: &str = "▼";

/// Which popups are open.
#[derive(Debug, Default)]
pub(crate) struct OpenPopups {
    pub(super) options: bool,
    pub(super) log: bool,
    pub(super) more: bool,
}

/// Above `button`, from its left edge to the right.
pub(super) fn above(button: &egui::Response, open: &mut bool, contents: impl FnOnce(&mut egui::Ui)) {
    show(button, open, egui::RectAlign::TOP_START, contents);
}

/// Below `button`, from its right edge to the left.
pub(super) fn below(button: &egui::Response, open: &mut bool, contents: impl FnOnce(&mut egui::Ui)) {
    show(button, open, egui::RectAlign::BOTTOM_END, contents);
}

/// Draws it while `open`. A click on the button turns that, and one beside both closes it.
///
/// `contents`: without a combo box. Its list is beside the popup, so a choice would close both.
fn show(button: &egui::Response, open: &mut bool, align: egui::RectAlign, contents: impl FnOnce(&mut egui::Ui)) {
    *open ^= button.clicked();
    egui::Popup::from_response(button)
        .open_bool(open)
        .align(align)
        .gap(GAP)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(frost::menu_contents(contents));
}
