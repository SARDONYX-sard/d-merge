//! The mods a work depends on, in the bar of the Patch Editor and of the user patch: each with the
//! versions of it that the work works with, and what is wrong with them.
//!
//! A user patch refers to a mod for each side of each conflict, so they are folded to one line,
//! and listed, open, in a box of their own height:
//!
//! ```text
//! ▸ References: 7  Flinching (flinch), Precision (colis), …  ⚠ 1   [+]   <- folded: cut to fit
//! ▾ References: 7  [x] Remove unused                [Add a mod... ▼]   <- the user patch
//!   │ Flinching (flinch)  [>=1.2.0] 1.1.0: Not of the versions…  ✖ │  <- open: one per line,
//!   │ Precision (colis)   [       ]                              ✖ │     scrolled past its height
//! ```
//!
//! The user patch is merged with the mods of the mod list only, so it picks from those, and a mod can be anywhere.
//!
//! A mod nothing of the user patch uses is not listed, and is removed once the window closes. Without the check mark,
//! or if it was picked by hand, it stays, faint.
//!
//! What it tells is only told: patching does not stop. See `patch_editor_core::workspace::deps`.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use egui_widgets::{
    HoverMarkdown as _,
    glass::{Button, Checkbox, ComboBox, Icon, TextEdit},
};
use gui_shared::{
    i18n::{I18nKey, I18nMap},
    settings::pages::patch::mod_item::{ModItem, ModType},
};

use super::top_bar::BarAsk;
use crate::patch::{
    ModChoices,
    workspace::{VersionCheck, Workspace},
};

/// The width of the field of the versions.
const REQ_WIDTH: f32 = 70.0;
/// The width of the box of the mods to add.
const ADD_WIDTH: f32 = 180.0;
/// The height of that box: of the row's small buttons.
const ADD_HEIGHT: f32 = 22.0;
/// The height the open list takes at most: past it, it scrolls.
const LIST_HEIGHT: f32 = 160.0;

/// The referenced mods (`Workspace::ref_mods`), folded or open (see the module docs), and `[+]` to
/// add one. Returns what was asked. `unused`: the codes of those nothing uses, see `Work::with_unused_refs`.
/// `choices`: of the user patch, what can be added.
pub(in crate::patch) fn ref_mods_row(
    ui: &mut egui::Ui,
    i18n: &I18nMap,
    (workspace, unused): (&mut Workspace, &BTreeSet<String>),
    choices: Option<ModChoices<'_>>,
) -> Vec<BarAsk> {
    let mut asks = Vec::new();
    let listed: Vec<usize> = (0..workspace.ref_mods.len()).filter(|&at| !workspace.is_ref_going(at, unused)).collect();
    let hover = i18n.t(if choices.is_some() { I18nKey::RefModsUserPatchHover } else { I18nKey::RefModsHover });
    let id = ui.make_persistent_id("ref_mods_open");
    let mut open = ui.data_mut(|data| *data.get_persisted_mut_or_default::<bool>(id));

    ui.horizontal(|ui| {
        let count = listed.len();
        let chevron = if open { Icon::ChevronDown } else { Icon::ChevronRight };
        if count > 0 && ui.add(Button::new("").glyph(chevron).small()).clicked() {
            open = !open;
            ui.data_mut(|data| data.insert_persisted(id, open));
        }
        ui.label(format!("{} {count}", i18n.t(I18nKey::RefModsLabel))).on_hover_markdown(hover);
        if choices.is_some() && remove_unused_box(ui, i18n, workspace) {
            asks.push(BarAsk::Edited);
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let added = if let Some(choices) = choices {
                pick_from_mods(ui, i18n, choices, (workspace, &listed))
            } else {
                let add = ui.add(Button::new("").glyph(Icon::Plus).small()).on_hover_markdown(hover);
                add.clicked().then(|| gui_shared::rfd::FileDialog::new().pick_folder()).flatten()
            };
            asks.extend(added.map(BarAsk::AddRef));
            if !open {
                folded_summary(ui, i18n, (workspace, &listed));
            }
        });
    });

    if open && !listed.is_empty() {
        egui::Frame::group(ui.style()).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(LIST_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
                for &at in &listed {
                    ui.horizontal(|ui| asks.extend(ref_mod(ui, i18n, (workspace, unused), at)));
                }
            });
        });
    }
    asks
}

/// `[x] Remove unused`. Returns whether it was changed.
fn remove_unused_box(ui: &mut egui::Ui, i18n: &I18nMap, workspace: &mut Workspace) -> bool {
    let mut removes = !workspace.keep_unused_refs;
    let label = Checkbox::new(&mut removes, i18n.t(I18nKey::RefModsRemoveUnused));
    let changed = ui.add(label).on_hover_markdown(i18n.t(I18nKey::RefModsRemoveUnusedHover)).changed();
    workspace.keep_unused_refs = !removes;
    changed
}

/// `[Add a mod... ▼]`: the mods of the mod list that are not `listed` as references yet, faint if they are off.
/// Returns the directory of the one picked.
fn pick_from_mods(
    ui: &mut egui::Ui,
    i18n: &I18nMap,
    choices: ModChoices<'_>,
    (workspace, listed): (&Workspace, &[usize]),
) -> Option<PathBuf> {
    let mods = addable(choices.list, workspace, listed);
    let name = |at: usize| {
        let item = mods[at];
        let code = Path::new(&item.id).file_name().unwrap_or_default().to_string_lossy();
        let name = egui::RichText::new(format!("{} ({code})", item.name));
        if item.enabled { name } else { name.weak() }
    };

    let mut picked = usize::MAX;
    let select = ComboBox::from_id_salt("ref_mods_add").width(ADD_WIDTH).trigger_height(ADD_HEIGHT);
    let select = select.placeholder(i18n.t(I18nKey::RefModsAdd)).search_hint(i18n.t(I18nKey::SearchLabel));
    ui.add_enabled_ui(!mods.is_empty(), |ui| select.show_index(ui, &mut picked, mods.len(), name));
    mods.get(picked)?.patch_dir(choices.vfs_data_dir).map(PathBuf::from)
}

/// The mods of `list` with patches that are not `listed` as references yet.
fn addable<'l>(list: &'l [ModItem], workspace: &Workspace, listed: &[usize]) -> Vec<&'l ModItem> {
    let is_listed = |item: &ModItem| {
        let mut codes = listed.iter().filter_map(|&at| Path::new(&workspace.ref_mods[at]).file_name()?.to_str());
        codes.any(|code| item.is_of_code(code))
    };
    list.iter().filter(|item| item.mod_type != ModType::Fnis && !is_listed(item)).collect()
}

/// `Flinching (flinch), Precision (colis), …  ⚠ 1`, right to left: how many have a problem, then the
/// names cut to the room left (all of them on hover).
fn folded_summary(ui: &mut egui::Ui, i18n: &I18nMap, (workspace, listed): (&Workspace, &[usize])) {
    let problems: Vec<String> = listed
        .iter()
        .filter_map(|&at| {
            let (check, version) = workspace.ref_check(at)?;
            let problem = version_problem(i18n, check, version)?;
            Some(format!("{}: {problem}", ref_mod_name(&workspace.ref_mods[at])))
        })
        .collect();
    if !problems.is_empty() {
        let mark = ui.colored_label(ui.visuals().warn_fg_color, format!("⚠ {}", problems.len()));
        mark.on_hover_text(problems.join("\n"));
    }

    let names: Vec<String> = listed.iter().map(|&at| ref_mod_name(&workspace.ref_mods[at])).collect();
    let names = names.join(", ");
    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
        ui.add(egui::Label::new(egui::RichText::new(&names).weak()).truncate()).on_hover_text(&names);
    });
}

/// `Flinching (flinch)  [>=1.2.0] 1.1.0: Not of the versions...  ✖`: the referenced mod `at`.
fn ref_mod(
    ui: &mut egui::Ui,
    i18n: &I18nMap,
    (workspace, unused): (&mut Workspace, &BTreeSet<String>),
    at: usize,
) -> Option<BarAsk> {
    {
        let dir = &workspace.ref_mods[at];
        let code = Path::new(dir).file_name().and_then(|code| code.to_str());
        let name = egui::RichText::new(ref_mod_name(dir));
        if code.is_some_and(|code| unused.contains(code)) {
            ui.label(name.weak()).on_hover_text(format!("{}\n\n{dir}", i18n.t(I18nKey::RefModUnused)));
        } else {
            ui.label(name).on_hover_text(dir);
        }
    }

    let edited = workspace.ref_req_mut(at).is_some_and(|req| {
        let hint = i18n.t(I18nKey::RefModVersionHint);
        let field = ui.add(TextEdit::singleline(req).hint_text(hint).desired_width(REQ_WIDTH));
        field.on_hover_markdown(i18n.t(I18nKey::RefModVersionHover)).changed()
    });
    if let Some(problem) = workspace.ref_check(at).and_then(|(check, version)| version_problem(i18n, check, version)) {
        ui.colored_label(ui.visuals().warn_fg_color, problem);
    }
    let removed = ui.add(Button::new("").glyph(Icon::X).small()).on_hover_text(&workspace.ref_mods[at]).clicked();

    if removed { Some(BarAsk::RemoveRef(at)) } else { edited.then_some(BarAsk::Edited) }
}

/// What is wrong with the version `version` of a referenced mod, or `None`.
///
/// e.g. `Unmet`, `1.1.0` -> `1.1.0: Not of the versions this mod works with`
fn version_problem(i18n: &I18nMap, check: VersionCheck, version: &str) -> Option<String> {
    let text = |key| i18n.t(key);
    Some(match check {
        VersionCheck::Met => return None,
        VersionCheck::Unmet => format!("{version}: {}", text(I18nKey::RefModVersionUnmet)),
        VersionCheck::BadVersion => format!("{version}: {}", text(I18nKey::RefModVersionInvalid)),
        VersionCheck::NoVersion => text(I18nKey::RefModVersionMissing).to_owned(),
        VersionCheck::BadReq => text(I18nKey::RefModVersionReqInvalid).to_owned(),
    })
}

/// What a referenced mod is shown as: the name of its directory in the mods, and its code. Only the
/// path is looked at: it is drawn every frame.
///
/// e.g. `D:/MO2/mods/Flinching/Nemesis_Engine/mod/flinch` -> `Flinching (flinch)`; a path not of that
/// shape -> its last name, e.g. `flinch`
fn ref_mod_name(dir: &str) -> String {
    fn name_of(path: &Path) -> Option<std::borrow::Cow<'_, str>> {
        path.file_name().map(|name| name.to_string_lossy())
    }

    let path = Path::new(dir);
    let code = name_of(path).unwrap_or_else(|| dir.into());
    let is_mod_dir = path.parent().and_then(name_of).is_some_and(|name| name.eq_ignore_ascii_case("mod"));
    match path.ancestors().nth(3).and_then(name_of) {
        Some(mod_name) if is_mod_dir => format!("{mod_name} ({code})"),
        _ => code.into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The function docs' examples.
    #[test]
    fn a_referenced_mod_shows_its_mod_s_name_and_code() {
        assert_eq!(ref_mod_name("D:/MO2/mods/Flinching/Nemesis_Engine/mod/flinch"), "Flinching (flinch)");
        assert_eq!(ref_mod_name("flinch"), "flinch");
    }

    /// Of the mod list, on or off: not FNIS, which has nothing to refer to, nor what is listed already.
    #[test]
    fn only_mods_of_the_list_not_listed_yet_can_be_added() {
        let item = |id: &str, mod_type| ModItem { id: id.to_owned(), mod_type, ..ModItem::default() };
        let list = [item("amco", ModType::Nemesis), item("fnis", ModType::Fnis), item("bfco", ModType::NemesisExt)];
        let mut workspace = Workspace::default();
        workspace.ref_mods.push("D:/Data/Nemesis_Engine/mod/amco".to_owned());

        let ids = |listed: &[usize]| -> Vec<&str> {
            addable(&list, &workspace, listed).into_iter().map(|item| item.id.as_str()).collect()
        };
        assert_eq!(ids(&[0]), ["bfco"]);
        assert_eq!(ids(&[]), ["amco", "bfco"], "one that is going can be picked to stay");
        assert_eq!(list[2].patch_dir(Some("D:/Data")).unwrap(), "D:/Data/Nemesis_EngineExt/mod/bfco");
    }
}
