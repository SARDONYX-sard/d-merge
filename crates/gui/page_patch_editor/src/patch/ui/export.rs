//! Ask before a conversion would silently split or omit templates.
use egui_widgets::glass::{Button, frost};
use gui_shared::i18n::{I18nKey, I18nMap};

use crate::patch::{
    tool::work_state::Work,
    workspace::{Behavior, ExportFormat, Workspace},
};

fn changed(workspace: &Workspace) -> impl Iterator<Item = &Behavior> {
    workspace.behaviors.iter().filter(|b| !b.edits.is_empty() || !b.added.is_empty() || b.pandora_doc.is_some())
}

fn unsupported(b: &Behavior, format: ExportFormat) -> bool {
    match format {
        ExportFormat::Nemesis => !b.is_anim_data() && b.nemesis.is_none(),
        ExportFormat::NemesisExt => false,
        ExportFormat::PandoraV5 => b.is_anim_data() || b.pandora_pack_name().is_none(),
    }
}

pub(in crate::patch) fn needs_choice(workspace: &Workspace) -> bool {
    changed(workspace).any(|b| unsupported(b, workspace.export_format))
}

pub(in crate::patch) fn choose(
    ctx: &egui::Context,
    i18n: &I18nMap,
    work: &Work,
    open: &mut bool,
) -> Option<ExportFormat> {
    let mut selected = None;
    let modal = egui::Modal::new(egui::Id::unique(("export_format", work.user_patch))).show(
        ctx,
        frost::menu_contents(|ui| {
            ui.set_width(460.0_f32.min(ctx.content_rect().width() * 0.85));
            ui.heading(i18n.t(if work.user_patch { I18nKey::UserPatchExport } else { I18nKey::ExportButton }));
            let templates: Vec<_> = changed(&work.workspace).collect();
            if templates.is_empty() {
                ui.label(i18n.t(I18nKey::ExportEmpty));
            }
            egui::ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.5).show(ui, |ui| {
                for (format, message) in [
                    (ExportFormat::Nemesis, I18nKey::ExportNemesisUnsupported),
                    (ExportFormat::PandoraV5, I18nKey::ExportPandoraUnsupported),
                ] {
                    let mut blocked = templates.iter().filter(|b| unsupported(b, format)).peekable();
                    if blocked.peek().is_some() {
                        ui.colored_label(ui.visuals().warn_fg_color, i18n.t(message));
                        for b in blocked {
                            ui.monospace(&b.meshes_path);
                        }
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if !templates.is_empty() {
                    for format in ExportFormat::ALL {
                        if !templates.iter().any(|b| unsupported(b, format))
                            && ui.add(Button::new(format.label())).clicked()
                        {
                            selected = Some(format);
                        }
                    }
                }
                if ui.add(Button::new(i18n.t(I18nKey::CancelButton))).clicked() {
                    *open = false;
                }
            });
        }),
    );
    if selected.is_some() || modal.should_close() {
        *open = false;
    }
    selected
}
