//! Patch Editor page: tools for making behavior patch mods (Nemesis now, Pandora planned).
//!
//! ```text
//! [Patch] [CRC32]
//! ─────────────────────────────────────────────
//! (the selected tool: see `patch`, `crc`)
//! ```

mod crc;
mod patch;

use egui_widgets::{PathActions, glass::Button, notify::Notification};
use gui_shared::{
    i18n::{I18nKey, I18nMap},
    settings::{pages, ui},
};

pub use self::patch::{ModChoices, PatchPaths};
use self::{crc::CrcTool, patch::PatchTool};

/// See [`egui_widgets::PathRow`].
const PATH_ACTIONS: PathActions =
    PathActions { open: gui_shared::fs::open_dir_of, pick: gui_shared::fs::pick_folder_from };

/// What the page borrows from the app for one frame.
#[derive(Debug)]
pub struct PatchEditorPageCtx<'a> {
    pub i18n: &'a I18nMap,
    /// The app's notification bar.
    pub notify: &'a mut Notification,
    /// What the patch tool needs of the patch page's settings.
    pub paths: PatchPaths<'a>,
    /// Persisted page state (`settings.patch_editor`).
    pub settings: &'a mut pages::patch_editor::PatchEditorSettings,
    /// Editor settings shared with the hkanno editor: Normal / Vim keys, language features.
    pub editor: &'a mut ui::editor::LspOptions,
    /// Frame (background) of the page's panels, from the app theme.
    pub panel_frame: egui::Frame,
    /// The key bindings: their commands are taken out of the frame's keys by the page.
    pub keys: &'a mut keybinding::Keybindings,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Patch,
    Crc,
}

/// Page state. Keep one in the app (the router recreates the route on every navigation).
#[derive(Debug, Default)]
pub struct PatchEditorPage {
    tool: Tool,
    patch: PatchTool,
    crc: CrcTool,
}

impl PatchEditorPage {
    /// `Use this` in a conflict: the value goes into the user patch and the mod is written.
    ///
    /// # Errors
    /// The value could not be taken in; the message says why.
    #[inline]
    pub fn resolve_now(
        &mut self,
        request: &gui_shared::patch::ResolveRequest,
        paths: PatchPaths<'_>,
        notify: &mut Notification,
        i18n: &I18nMap,
    ) -> Result<(), String> {
        self.patch.resolve_now(request, paths, notify, i18n)
    }

    /// A mod was written since the last call, so that the conflict check can follow.
    #[inline]
    pub const fn take_mod_written(&mut self) -> bool {
        self.patch.take_mod_written()
    }

    /// The user patch was written since the last call: only it is for the conflict check to read again.
    #[inline]
    pub const fn take_user_patch_written(&mut self) -> bool {
        self.patch.take_user_patch_written()
    }

    /// The conflicts that can be decided all at once: offered in the user patch's window.
    #[inline]
    pub fn set_bulk_resolutions(&mut self, list: Vec<gui_shared::patch::BulkResolution>) {
        self.patch.set_bulk_resolutions(list);
    }

    /// Opens or closes the window of the user patch.
    #[inline]
    pub const fn open_user_patch(&mut self, ask: gui_shared::patch::UserPatchAsk) {
        self.patch.open_user_patch(ask);
    }

    /// Draws the window of the user patch, on any page.
    #[inline]
    pub fn user_patch_window(
        &mut self,
        ctx: &egui::Context,
        i18n: &I18nMap,
        notify: &mut Notification,
        paths: PatchPaths<'_>,
        editor: &mut ui::editor::LspOptions,
        keys: &mut keybinding::Keybindings,
    ) {
        self.patch.user_patch_window(ctx, i18n, notify, paths, editor, keys);
    }

    /// `Edit...` in a conflict: the value goes into the user patch, and its window shows it.
    #[inline]
    pub fn open_resolution(
        &mut self,
        request: gui_shared::patch::ResolveRequest,
        paths: PatchPaths<'_>,
        notify: &mut Notification,
        i18n: &I18nMap,
    ) {
        self.patch.open_resolution(request, paths, notify, i18n);
    }

    /// Draws the page.
    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: PatchEditorPageCtx<'_>) {
        let PatchEditorPageCtx { i18n, notify, paths, settings, editor, panel_frame, keys } = ctx;
        egui::CentralPanel::default().frame(panel_frame).show(ui, |ui| {
            // Always-visible scroll bars (like the hkanno page): you see where you are in a long object.
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            ui.horizontal(|ui| {
                for (tool, label) in [(Tool::Patch, I18nKey::PagePatch), (Tool::Crc, I18nKey::CrcTab)] {
                    if ui.add(Button::selectable(self.tool == tool, i18n.t(label))).clicked() {
                        self.tool = tool;
                    }
                }
            });
            ui.separator();
            match self.tool {
                Tool::Patch => self.patch.ui(ui, i18n, notify, paths, (settings, editor), keys),
                Tool::Crc => self.crc.ui(ui, i18n, notify),
            }
        });
    }
}
