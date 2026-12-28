//! What is above the mod list: what is changed often, and the directories. The rest is in the popup of `Options`.
//!
//! ```text
//! Mode: (VFS) (Manual)  Output: [SE ▼]  [Skyrim] D:\GAME\mods\* [Select]  [⚙ Options 6/7 ▼]
//! [Output] D:\out                                              [Select]  ┌ options ──────┴┐
//!                                                                        │ (Strict|Lenient)
//!                                                                        │ ☑ FNIS.esp ..  │
//! ```
//! In a narrow window the Skyrim directory has a row of its own.

use egui::Label;
use egui_widgets::{
    HoverMarkdown as _, PathActions, PathRow,
    glass::{Button, Checkbox, ComboBox, Icon},
};
use gui_shared::{
    i18n::I18nKey,
    settings::{
        DataMode,
        pages::patch::behavior::{BehaviorSettings, ParserMode},
    },
};

use super::{PatchView, popups, tabs::tabs};

/// The Skyrim directory is in the first row if it has this width: its two buttons, and a field for a usual path.
const MIN_DIR_WIDTH: f32 = 560.0;

impl PatchView<'_> {
    pub(super) fn ui_top_options(&mut self, ui: &mut egui::Ui) {
        self.init_data_dir();

        let panel = egui::Panel::top("ui_top_options").frame(self.ctx.panel_frame);
        panel.show(ui, |ui| {
            let label_width = self.dir_label_width(ui);
            let mut has_dir = false;
            ui.horizontal_wrapped(|ui| {
                ui.set_row_height(PathRow::BUTTON_SIZE[1]);
                self.ui_execution_mode(ui);
                ui.separator();
                self.ui_target_runtime_box(ui);

                let options = self.options_button();
                let options_width = options.desired_size(ui).x;
                let gap = ui.spacing().item_spacing.x;
                let dir_width = ui.available_size_before_wrap().x - (options_width + gap + gap);
                has_dir = dir_width >= MIN_DIR_WIDTH;
                if has_dir {
                    let size = egui::vec2(dir_width, PathRow::BUTTON_SIZE[1]);
                    let layout = egui::Layout::left_to_right(egui::Align::Center);
                    ui.allocate_ui_with_layout(size, layout, |ui| {
                        ui.spacing_mut().interact_size.y = size.y; // Else the row starts lower, and is moved down.
                        self.ui_skyrim_dir_row(ui, label_width);
                    });
                }
                if ui.available_size_before_wrap().x < options_width {
                    ui.end_row();
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| self.ui_options(ui, options));
            });

            if !has_dir {
                ui.add_space(3.0);
                self.ui_skyrim_dir_row(ui, label_width);
            }
            ui.add_space(3.0);
            self.ui_output_dir_row(ui, label_width);
        });
    }

    /// The labels of both directories are as wide as the longer one.
    fn dir_label_width(&self, ui: &egui::Ui) -> f32 {
        let labels = [I18nKey::SkyrimDataDirLabel, I18nKey::OutputDirLabel];
        let widths = labels.map(|label| Button::new(self.ctx.i18n.t(label)).desired_size(ui).x);
        widths.into_iter().fold(0.0, f32::max)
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

    fn ui_options(&mut self, ui: &mut egui::Ui, button: Button) {
        let button = ui.add(button);
        let mut is_open = self.page.popups.options;
        popups::below(&button, &mut is_open, |ui| {
            self.ui_parser_mode(ui);
            self.ui_behavior_options(ui);
        });
        self.page.popups.options = is_open;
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
                ui.add(Checkbox::new(value, self.ctx.i18n.t(label))).on_hover_markdown(self.ctx.i18n.t(hover));
            }
        }
    }

    /// The Skyrim row, with `Auto` in VFS mode (Windows: it is in the registry).
    fn ui_skyrim_dir_row(&mut self, ui: &mut egui::Ui, label_width: f32) {
        let i18n = self.ctx.i18n;
        let settings = &mut *self.ctx.settings;
        let is_vfs = settings.behavior.mode == DataMode::Vfs;

        let mut auto = false;
        let row = PathRow::new(i18n.t(I18nKey::SkyrimDataDirLabel), i18n.t(I18nKey::SelectButton), PATH_ACTIONS)
            .open_hover(i18n.t(I18nKey::OpenSelectedPathHover))
            .label_width(label_width)
            .hint((!is_vfs).then_some("D:\\GAME\\ModOrganizer Skyrim SE\\mods\\*"))
            .show_with(ui, settings.current_skyrim_data_dir_mut(), |ui| {
                if is_vfs {
                    auto = auto_detect_button(ui, is_vfs, i18n);
                }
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

    fn ui_output_dir_row(&mut self, ui: &mut egui::Ui, label_width: f32) {
        let i18n = self.ctx.i18n;
        let row = PathRow::new(i18n.t(I18nKey::OutputDirLabel), i18n.t(I18nKey::SelectButton), PATH_ACTIONS)
            .open_hover(i18n.t(I18nKey::OpenSelectedPathHover))
            .label_width(label_width)
            .show(ui, self.ctx.settings.current_output_dir_mut());
        if let Some(err) = row.open_error {
            self.ctx.notify.error(err);
        }
    }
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

/// `Auto`, where it applies; else its space. Returns whether it was clicked.
pub(super) fn auto_detect_button(ui: &mut egui::Ui, is_vfs: bool, i18n: &gui_shared::i18n::I18nMap) -> bool {
    if cfg!(target_os = "windows") && is_vfs {
        ui.add(auto_detect(i18n)).on_hover_markdown(i18n.t(I18nKey::AutoDetectHover)).clicked()
    } else {
        ui.allocate_space(auto_detect(i18n).desired_size(ui));
        false
    }
}

fn auto_detect(i18n: &gui_shared::i18n::I18nMap) -> egui_widgets::glass::Button {
    egui_widgets::glass::Button::new(i18n.t(I18nKey::AutoDetectButton))
        .glyph(egui_widgets::glass::Icon::ScanSearch)
        .min_size(PathRow::BUTTON_SIZE.into())
}
