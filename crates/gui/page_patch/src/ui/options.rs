//! What is above the mod list: what is changed often, and the directories. Below them are the options.
//!
//! ```text
//!    Skyrim
//! 📂 D:\mods\*   [Select] | Mode: (VFS) (Manual) | Output: [SE ▼]
//!    ──────────
//!    Output
//! 📂 D:\out                                                                 [Select]
//!    ────────────────────────────────────────────────────────────────────
//! ([Expand]|Collapse) | Parser: (Strict|Lenient) | ☑ FNIS.esp ☑ Arm fix .. | ☑ Auto run
//! ```
//! [`OptionsView::Collapsed`]: they are in the popup of a button after `Output`, from top to bottom.
//! ```text
//!       [⚙ Options 6/7 ▼]
//! ┌─────────────────────┐
//! │ (Expand|[Collapse]) │
//! │ (Strict|Lenient)    │
//! │ ☑ FNIS.esp ..       │
//! └─────────────────────┘
//! ```
//! In a narrow window the Skyrim directory has a row of its own, and the choices are below the directories.

use egui::Label;
use egui_widgets::{
    HoverMarkdown as _, PathActions, PathRow,
    glass::{Button, Checkbox, ComboBox, Icon},
};
use gui_shared::{
    i18n::I18nKey,
    settings::{
        DataMode,
        pages::patch::{
            OptionsView,
            behavior::{BehaviorSettings, ParserMode},
        },
    },
};

use super::{PatchView, popups, tabs::tabs};

/// The Skyrim directory is in the first row if it has this width: about 240 for its buttons (with `Auto`), and a field
/// for a usual path.
const MIN_DIR_WIDTH: f32 = 480.0;

/// Between the Skyrim directory and the execution mode: the default of egui, as between the other choices.
const SEPARATOR_WIDTH: f32 = 6.0;

/// The first width of a window with a [`PathRow`]: long paths in full beside the buttons, and the hint of the templates
/// on one line. A smaller viewport limits it.
pub(super) const PATH_WINDOW_WIDTH: f32 = 1190.0;

impl PatchView<'_> {
    pub(super) fn ui_top_options(&mut self, ui: &mut egui::Ui) {
        self.init_data_dir();

        let panel = egui::Panel::top("ui_top_options").frame(self.ctx.panel_frame);
        panel.show(ui, |ui| {
            // What the choices need is known after they are drawn: the first frame is drawn again.
            let width_id = ui.scope_id().with("choices_width");
            let last_width = ui.data(|data| data.get_temp::<f32>(width_id));
            let gap = ui.spacing().item_spacing.x;
            let dir_width = ui.available_width() - last_width.unwrap_or(0.0) - (gap + SEPARATOR_WIDTH + gap);
            let is_one_row = dir_width >= MIN_DIR_WIDTH;

            let width = if is_one_row {
                // Not a wrapped row: that one does not center what is lower than the buttons.
                let size = egui::vec2(ui.available_width(), PathRow::HEIGHT);
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                let row = ui.allocate_ui_with_layout(size, layout, |ui| {
                    let size = egui::vec2(dir_width, PathRow::HEIGHT);
                    ui.allocate_ui_with_layout(size, layout, |ui| self.ui_skyrim_dir_row(ui));
                    ui.add(egui::Separator::default().spacing(SEPARATOR_WIDTH));
                    self.ui_choices(ui)
                });
                ui.add_space(3.0);
                self.ui_output_dir_row(ui);
                row
            } else {
                self.ui_skyrim_dir_row(ui);
                ui.add_space(3.0);
                self.ui_output_dir_row(ui);
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    ui.set_row_height(PathRow::BUTTON_SIZE[1]);
                    self.ui_choices(ui)
                })
            };

            if self.ctx.settings.options_view == OptionsView::Expanded {
                ui.add_space(3.0);
                self.ui_options_row(ui);
            }

            if last_width != Some(width.inner) {
                ui.data_mut(|data| data.insert_temp(width_id, width.inner));
                ui.ctx().request_discard("the width of the choices above the mod list changed");
            }
        });
    }

    /// `Mode: (VFS) (Manual)  Output: [SE ▼]  [⚙ Options 6/7 ▼]`. Returns the width.
    ///
    /// Without the button while the options are in [`Self::ui_options_row`].
    fn ui_choices(&mut self, ui: &mut egui::Ui) -> f32 {
        let left = ui.cursor().left();
        self.ui_execution_mode(ui);
        ui.separator();
        self.ui_target_runtime_box(ui);

        if self.ctx.settings.options_view == OptionsView::Collapsed {
            self.ui_options_popup(ui);
        }
        ui.cursor().left() - ui.spacing().item_spacing.x - left
    }

    /// At the first frame: finds the Skyrim directory of the VFS mode if there is none, and reads the mod list.
    fn init_data_dir(&mut self) {
        if !self.page.first_frame {
            return;
        }
        let settings = &mut *self.ctx.settings;
        if settings.behavior.mode == DataMode::Vfs && settings.vfs.skyrim_data_dir.trim().is_empty() {
            self.page.detect_vfs_data_dir(settings, self.ctx.notify, self.ctx.i18n);
        } else {
            self.page.fetch_mods(settings);
        }
    }

    /// `[⚙ Options 6/7]`: how many of the check boxes are on.
    fn options_button(&mut self) -> Button {
        let i18n = self.ctx.i18n;
        let (mut on, mut all) = (0_usize, 0_usize);
        for (value, ..) in option_groups(&mut self.ctx.settings.behavior).into_iter().flatten() {
            on = on.saturating_add(usize::from(*value));
            all = all.saturating_add(1);
        }
        Button::selectable(
            self.page.popups.options,
            format!("{} {on}/{all} {}", i18n.t(I18nKey::OptionsButton), popups::BELOW_MARK),
        )
        .glyph(Icon::Settings)
        .min_size(PathRow::BUTTON_SIZE.into())
    }

    fn ui_options_popup(&mut self, ui: &mut egui::Ui) {
        let button = self.options_button();
        let button = ui.add(button);
        let mut is_open = self.page.popups.options;
        popups::below(&button, &mut is_open, |ui| self.ui_options(ui));
        // Once they are in the row, the popup is not to be open when they come back from it.
        self.page.popups.options = is_open && self.ctx.settings.options_view == OptionsView::Collapsed;
    }

    /// The options in as many lines as they need.
    fn ui_options_row(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.set_row_height(PathRow::BUTTON_SIZE[1]);
            self.ui_options(ui);
        });
    }

    /// The same in the popup, from top to bottom, and in the row, from left to right.
    fn ui_options(&mut self, ui: &mut egui::Ui) {
        self.ui_options_view(ui);
        ui.separator();
        self.ui_parser_mode(ui);
        self.ui_behavior_options(ui);
    }

    /// `([Expand]|Collapse)`. The first one, so that it stays in its place however the row is wrapped.
    fn ui_options_view(&mut self, ui: &mut egui::Ui) {
        let i18n = self.ctx.i18n;
        let views = [
            (OptionsView::Expanded, i18n.t(I18nKey::ExpandButton)),
            (OptionsView::Collapsed, i18n.t(I18nKey::CollapseButton)),
        ];
        tabs(ui, &mut self.ctx.settings.options_view, views);
    }

    fn ui_execution_mode(&mut self, ui: &mut egui::Ui) {
        ui.add(Label::new(self.ctx.i18n.t(I18nKey::ExecutionModeLabel)));

        let is_fetching = self.page.fetch.is_fetching();
        ui.add_enabled_ui(!is_fetching, |ui| {
            let items = [
                (DataMode::Vfs, self.ctx.i18n.t(I18nKey::VfsMode), self.ctx.i18n.t(I18nKey::VfsModeHover)),
                (DataMode::Manual, self.ctx.i18n.t(I18nKey::ManualMode), self.ctx.i18n.t(I18nKey::ManualModeHover)),
            ];

            for (mode, label, hover) in items {
                if ui.radio(self.ctx.settings.behavior.mode == mode, label).on_hover_markdown(hover).clicked() {
                    self.ctx.settings.behavior.mode = mode;
                    self.page.fetch_mods(self.ctx.settings);
                }
            }
        });
    }

    /// Renders the target Skyrim runtime combo box (LE / SE / VR).
    ///
    /// In VFS mode, changing the runtime triggers a registry-based
    /// auto-detect of the data directory (Windows only).
    fn ui_target_runtime_box(&mut self, ui: &mut egui::Ui) {
        use skyrim_data_dir::Runtime;

        ui.add(Label::new(self.ctx.i18n.t(I18nKey::OutputFormatLabel)))
            .on_hover_markdown(self.ctx.i18n.t(I18nKey::RuntimeTargetHover));

        const RUNTIMES: [(Runtime, &str); Runtime::ALL.len()] = {
            let mut runtimes = [(Runtime::Le, ""); Runtime::ALL.len()];

            let mut i = 0;
            while i < Runtime::ALL.len() {
                let runtime = Runtime::ALL[i];
                runtimes[i] = (runtime, runtime.as_str());
                i += 1;
            }

            runtimes
        };

        let runtime = &mut self.ctx.settings.behavior.target_runtime;
        let mut index = RUNTIMES.iter().position(|(r, _)| r == runtime).unwrap_or(0);
        if ComboBox::from_id_salt("target_runtime")
            .width(100.0)
            .show_index(ui, &mut index, RUNTIMES.len(), |i| RUNTIMES[i].1)
            .changed()
        {
            *runtime = RUNTIMES[index].0;

            if self.ctx.settings.behavior.mode == DataMode::Vfs {
                #[cfg(target_os = "windows")]
                self.page.detect_vfs_data_dir(self.ctx.settings, self.ctx.notify, self.ctx.i18n);
            }
        }
    }

    fn ui_parser_mode(&mut self, ui: &mut egui::Ui) {
        let i18n = self.ctx.i18n;
        ui.label(i18n.t(I18nKey::ParserModeLabel)).on_hover_markdown(i18n.t(I18nKey::ParserModeHover));
        let modes = [
            (ParserMode::Strict, i18n.t(I18nKey::ParserModeStrict)),
            (ParserMode::Lenient, i18n.t(I18nKey::ParserModeLenient)),
        ];
        tabs(ui, &mut self.ctx.settings.behavior.parser_mode, modes);
    }

    fn ui_behavior_options(&mut self, ui: &mut egui::Ui) {
        for group in option_groups(&mut self.ctx.settings.behavior) {
            ui.separator();
            for (value, label, hover) in group {
                checkbox(ui, value, self.ctx.i18n.t(label)).on_hover_markdown(self.ctx.i18n.t(hover));
            }
        }
    }

    /// The Skyrim row, with `Auto` in VFS mode (Windows: it is in the registry).
    fn ui_skyrim_dir_row(&mut self, ui: &mut egui::Ui) {
        let i18n = self.ctx.i18n;
        let settings = &mut *self.ctx.settings;
        let is_vfs = settings.behavior.mode == DataMode::Vfs;

        let mut auto = false;
        let row = PathRow::new(i18n.t(I18nKey::SkyrimDataDirLabel), i18n.t(I18nKey::SelectButton), PATH_ACTIONS)
            .open_hover(i18n.t(I18nKey::OpenSelectedPathHover))
            .hint((!is_vfs).then_some("D:\\GAME\\ModOrganizer Skyrim SE\\mods\\*"))
            .show_with(ui, settings.current_skyrim_data_dir_mut(), |ui| {
                auto = is_vfs && auto_detect_button(ui, i18n);
            });
        if let Some(err) = row.open_error {
            self.ctx.notify.error(err);
        }
        if auto {
            self.page.detect_vfs_data_dir(self.ctx.settings, self.ctx.notify, i18n);
        }
        if row.changed {
            self.page.fetch_mods(self.ctx.settings);
        }
    }

    fn ui_output_dir_row(&mut self, ui: &mut egui::Ui) {
        let i18n = self.ctx.i18n;
        let row = PathRow::new(i18n.t(I18nKey::OutputDirLabel), i18n.t(I18nKey::SelectButton), PATH_ACTIONS)
            .open_hover(i18n.t(I18nKey::OpenSelectedPathHover))
            .show(ui, self.ctx.settings.current_output_dir_mut());
        if let Some(err) = row.open_error {
            self.ctx.notify.error(err);
        }
    }
}

/// In a wrapped row: on the next line if this one has no room for it.
///
/// [`Checkbox`] draws in a [`egui::Ui`] of its own, which egui does not move to the next line: its text would be broken.
fn checkbox(ui: &mut egui::Ui, value: &mut bool, label: &str) -> egui::Response {
    if ui.layout().is_horizontal() {
        let text = egui::WidgetText::from(label);
        let text = text.into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button);
        let width = ui.spacing().icon_width + ui.spacing().icon_spacing + text.size().x;
        if width > ui.available_size_before_wrap().x {
            ui.end_row();
        }
    }
    ui.add(Checkbox::new(value, label))
}

/// A check box: its value, its label and its hover.
type BehaviorOption<'a> = (&'a mut bool, I18nKey, I18nKey);

/// The check boxes from top to bottom: what is made, what is written, what is checked, and what is done at the start.
fn option_groups(behavior: &mut BehaviorSettings) -> [Vec<BehaviorOption<'_>>; 4] {
    [
        vec![
            (&mut behavior.generate_fnis_esp, I18nKey::GenerateFnisEspLabel, I18nKey::GenerateFnisEspHover),
            (&mut behavior.skeleton_arm_fix, I18nKey::ArmFixLabel, I18nKey::ArmFixHover),
            (&mut behavior.apply_user_patch, I18nKey::UserPatchApply, I18nKey::UserPatchApplyHover),
        ],
        vec![
            (&mut behavior.auto_remove_meshes, I18nKey::AutoRemoveMeshes, I18nKey::AutoRemoveMeshesHover),
            (&mut behavior.enable_debug_output, I18nKey::DebugOutput, I18nKey::DebugOutputHover),
        ],
        vec![(&mut behavior.health_check, I18nKey::HealthCheckLabel, I18nKey::HealthCheckHover)],
        vec![(&mut behavior.auto_run, I18nKey::AutoRun, I18nKey::AutoRunHover)],
    ]
}

/// See [`PathRow`].
pub(super) const PATH_ACTIONS: PathActions =
    PathActions { open: gui_shared::fs::open_dir_of, pick: gui_shared::fs::pick_folder_from };

/// `Auto`: finds the directory of Skyrim in the registry, so there is none but on Windows. Returns whether it was clicked.
pub(super) fn auto_detect_button(ui: &mut egui::Ui, i18n: &gui_shared::i18n::I18nMap) -> bool {
    cfg!(target_os = "windows") && {
        let button = Button::new(i18n.t(I18nKey::AutoDetectButton)).glyph(Icon::ScanSearch);
        let button = ui.add(button.min_size(PathRow::BUTTON_SIZE.into()));
        button.on_hover_markdown(i18n.t(I18nKey::AutoDetectHover)).clicked()
    }
}
