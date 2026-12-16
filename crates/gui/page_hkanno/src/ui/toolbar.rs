//! Bars above the editor and the page's dialogs.
//!
//! ```text
//! Output: [attack.hkx                               ]  Format: [HKX SE (64-bit) ▼]        <- file bar
//! [Save] [Revert] [Format] [⚙]  Keymap: [Vim ▼]                [Hide Preview]  <- toolbar
//! ```

use egui_widgets::{
    HoverMarkdown as _,
    glass::{Button, ComboBox, Switch, TextEdit},
};
use gui_shared::{i18n::I18nKey, settings::pages::convert::OutputFormat};

use crate::{HkannoPage, HkannoPageCtx};

impl HkannoPage {
    /// `Output: [path]  Format: [HKX SE (64-bit) ▼]`
    pub(crate) fn file_bar(&mut self, ui: &mut egui::Ui, ctx: &HkannoPageCtx<'_>) {
        let Some(tab) = self.active_tab() else { return };
        egui_widgets::glass::field_row(ui, |ui| {
            ui.label(ctx.i18n.t(I18nKey::OutputLabel));

            // Right-to-left: the format box takes its width first, the path gets the rest.
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut index = OutputFormat::ALL.iter().position(|f| *f == tab.settings.format).unwrap_or(0);
                if ComboBox::from_id_salt("hkanno_out_format")
                    .width(150.0) // fits "HKX SE (64-bit)"
                    .show_index(ui, &mut index, OutputFormat::ALL.len(), |i| OutputFormat::ALL[i].label())
                    .changed()
                {
                    tab.set_format(OutputFormat::ALL[index]); // also fixes the output extension
                }
                ui.label(ctx.i18n.t(I18nKey::OutputFormatLabel));

                let width = ui.available_width();
                ui.add(TextEdit::singleline(&mut tab.settings.output_path).desired_width(width));
            });
        });
    }

    /// `[Save] [x Back up] [Revert] [Format] [⚙]  Keymap: [Vim ▼]   [Hide Preview]`
    pub(crate) fn toolbar(&mut self, ui: &mut egui::Ui, ctx: &mut HkannoPageCtx<'_>) {
        let i18n = ctx.i18n;
        ui.horizontal(|ui| {
            if ui.add(Button::new(i18n.t(I18nKey::SaveButton)).primary()).clicked() {
                self.save_active(ctx);
            }
            ui.add(Switch::new(&mut ctx.settings.backup, i18n.t(I18nKey::HkannoBackupLabel)))
                .on_hover_markdown(i18n.t(I18nKey::HkannoBackupHover));

            let dirty = self.tabs.get(self.active).is_some_and(|tab| tab.dirty);
            if ui.add_enabled(dirty, Button::new(i18n.t(I18nKey::RevertButton))).clicked() {
                self.show_revert = true;
            }

            if ctx.lsp_settings.formatter
                && ui.add(Button::new(i18n.t(I18nKey::FormatButton))).clicked()
                && let Some(tab) = self.active_tab()
            {
                let formatted = hkanno_lsp::features::format::format_document(&tab.text);
                if formatted != tab.text {
                    tab.text = formatted;
                    tab.dirty = true;
                    tab.text_changed();
                }
            }

            let has_tab = !self.tabs.is_empty();
            let import = Button::new(i18n.t(I18nKey::HkannoImportTxt));
            if ui.add_enabled(has_tab, import).on_hover_markdown(i18n.t(I18nKey::HkannoImportTxtHover)).clicked()
                && let Some(path) = gui_shared::rfd::FileDialog::new().add_filter("Text", &["txt"]).pick_file()
            {
                self.import_txt(&path, ctx);
            }
            let export = Button::new(i18n.t(I18nKey::HkannoExportTxt));
            if ui.add_enabled(has_tab, export).on_hover_text(i18n.t(I18nKey::HkannoExportTxtHover)).clicked() {
                self.export_txt(ctx);
            }

            // The keymap and the language features are in the editor's status bar, as in VS Code.

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let show = &mut ctx.settings.show_preview;
                let label = if *show { I18nKey::PreviewHide } else { I18nKey::PreviewShow };
                if ui.add(Button::new(i18n.t(label))).clicked() {
                    *show = !*show;
                }
            });
        });
    }

    /// Asks where to save, then writes the active tab's annotation text as `.txt`.
    fn export_txt(&mut self, ctx: &mut HkannoPageCtx<'_>) {
        let Some(tab) = self.active_tab() else { return };
        let default = tab.default_txt_path();
        let mut dialog = gui_shared::rfd::FileDialog::new().add_filter("Text", &["txt"]);
        if let Some(dir) = default.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(name) = default.file_name() {
            dialog = dialog.set_file_name(name.to_string_lossy());
        }
        let Some(path) = dialog.save_file() else { return };
        match tab.export_txt(&path) {
            Ok(()) => ctx.notify.success(format!("{}: {}", ctx.i18n.t(I18nKey::ExportedMessage), path.display())),
            Err(err) => {
                let msg = format!("{}: {err}", ctx.i18n.t(I18nKey::SaveFailed));
                tracing::error!("{msg}");
                ctx.notify.error(msg);
            }
        }
    }

    /// `Ctrl+S` (key bindings) saves, in every keymap; Vim also has `:w`.
    pub(crate) fn handle_shortcuts(&mut self, ctx: &mut HkannoPageCtx<'_>) {
        if self.key_command(keybinding::commands::EDITOR_SAVE) {
            self.save_active(ctx);
        }
    }

    /// Revert confirmation.
    pub(crate) fn dialogs(&mut self, egui_ctx: &egui::Context, ctx: &HkannoPageCtx<'_>) {
        if self.show_revert {
            self.revert_modal(egui_ctx, ctx);
        }
    }

    /// "Discard the edits?" with the text that will come back.
    fn revert_modal(&mut self, egui_ctx: &egui::Context, ctx: &HkannoPageCtx<'_>) {
        let i18n = ctx.i18n;
        let Some(tab) = self.tabs.get_mut(self.active) else {
            self.show_revert = false;
            return;
        };

        let modal = egui_widgets::glass::GlassWindow::prompt(egui_ctx, egui::Id::unique("hkanno_revert"), |ui| {
            ui.set_max_width(640.0);
            ui.label(i18n.t(I18nKey::HkannoRevertConfirm));
            ui.add_space(4.0);

            // e.g., the original `# numOriginalFrames: 38\ntrackName: ...` (read-only).
            let original = tab.original.to_string();
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                ui.add(egui::Label::new(egui::RichText::new(original).monospace()).extend());
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(Button::new(i18n.t(I18nKey::ApplyButton)).danger()).clicked() {
                    tab.revert();
                    ui.close();
                }
                if ui.add(Button::new(i18n.t(I18nKey::CancelButton))).clicked() {
                    ui.close();
                }
            });
        });
        if modal.should_close() {
            self.show_revert = false;
        }
    }
}

/// The `⚙` popup: one checkbox per language feature.
pub(super) fn lsp_options(
    ui: &mut egui::Ui,
    i18n: &gui_shared::i18n::I18nMap,
    lsp: &mut gui_shared::settings::ui::editor::LspOptions,
) {
    ui.strong(i18n.t(I18nKey::LspOptionsTitle));
    let options = [
        (&mut lsp.completion, I18nKey::LspCompletion, I18nKey::LspCompletionHover),
        (&mut lsp.code_action, I18nKey::LspCodeAction, I18nKey::LspCodeActionHover),
        (&mut lsp.diagnostics, I18nKey::LspDiagnostics, I18nKey::LspDiagnosticsHover),
        (&mut lsp.formatter, I18nKey::LspFormatter, I18nKey::LspFormatterHover),
        (&mut lsp.semantic_tokens, I18nKey::LspSemanticTokens, I18nKey::LspSemanticTokensHover),
        (&mut lsp.hover, I18nKey::LspHover, I18nKey::LspHoverHover),
        (&mut lsp.inlay_hints, I18nKey::LspInlayHints, I18nKey::LspInlayHintsHover),
        (&mut lsp.signature_help, I18nKey::LspSignatureHelp, I18nKey::LspSignatureHelpHover),
    ];
    for (value, label, hover) in options {
        ui.add(Switch::new(value, i18n.t(label))).on_hover_text(i18n.t(hover));
    }
}
