//! The result of the health check: its button, and the window that opens. What is counted is in [`crate::health`].
//!
//! ```text
//! ┌ Health Check ─────────────────────────────────────────────┐
//! │ Total 104   ✓ Passed 103   ✖ Danger 1     [expand] [fold] │ <- all
//! │ Without the files of Open Animation Replacer: ..          │ <- `Data` is a glob
//! │ ───────────────────────────────────────────────────────── │
//! │ ▼ Nodes (52)  ✖ 1                                         │
//! │ ✖  60,012 / 65,535   91%  actors/character/behaviors/..   │
//! │ ✓     261 / 65,535    0%  actors/bear/behaviors/..  ⚠     │ <- a behavior was not found
//! │ ▼ Animations (52)                                         │
//! │ ✓   3,468 / 32,767   10%  actors/character/characters/..  │
//! │ ▼ Objects (60)  ✖ 1                                       │
//! │ ✖ actors/character/behaviors/0_master.hkx                 │
//! │     #a$1, #a$2: have the same stateId 3, ..            │
//! │     ← Name of the mod (a)                                 │
//! │ ✓ actors/bear/behaviors/bearbehavior.hkx                  │
//! │ ▼ Used hkx files (50)  ✖ 1                                │
//! │ ✖ actors/character (3,468)                                │
//! │     D:/mods/Old/meshes/actors/character/animations/Old    │
//! │     32 bit (LE), but the output is SE                     │
//! │     a.hkx, b.hkx                                          │
//! └───────────────────────────────────────────────────────────┘
//! ```
use behavior_health::{Check, FileCheck, HkxProblem, Report, UsedHkx};
use egui_widgets::glass::{Button, GlassWindow, Icon};
use gui_shared::i18n::{I18nKey, I18nMap};

use super::PatchView;

const WINDOW_SIZE: [f32; 2] = [820.0, 560.0];
/// As what wins in the conflict window.
const PASSED_COLOR: egui::Color32 = egui::Color32::from_rgb(100, 200, 120);

impl PatchView<'_> {
    /// `[Health Result]`, once the merge was counted. A spinner until then. Its icon is green, or red with a danger.
    pub(super) fn ui_health_result(&mut self, ui: &mut egui::Ui) {
        if self.page.health.is_counting() {
            ui.add(egui::Spinner::new());
        }
        let Some(report) = self.page.health.report() else { return };

        let label = self.ctx.i18n.t(I18nKey::HealthResultButton);
        let color = if report.dangers() > 0 { ui.visuals().error_fg_color } else { PASSED_COLOR };
        let button = Button::new(label).glyph(Icon::ScanSearch).glyph_color(color).min_size(egui::vec2(120.0, 40.0));
        let is_clicked = ui.add(button).clicked();
        if report.dangers() > 0 {
            ui.colored_label(ui.visuals().error_fg_color, format!("✖ {}", report.dangers()));
        }
        if is_clicked {
            self.page.health.is_open ^= true;
        }
    }

    pub(super) fn ui_health_window(&mut self, ctx: &egui::Context) {
        let i18n = self.ctx.i18n;
        let mut is_open = self.page.health.is_open;
        let Some(report) = self.page.health.report() else { return };

        let [width, height] = WINDOW_SIZE;
        GlassWindow::new("health_check", i18n.t(I18nKey::HealthCheckLabel)).size(width, height).show(
            ctx,
            &mut is_open,
            |ui| report_ui(ui, i18n, report),
        );
        self.page.health.is_open = is_open;
    }
}

fn report_ui(ui: &mut egui::Ui, i18n: &I18nMap, report: &Report) {
    let mut open_all = None;
    ui.horizontal(|ui| {
        ui.strong(format!("{} {}", i18n.t(I18nKey::HealthTotalLabel), report.total()));
        ui.colored_label(PASSED_COLOR, format!("✓ {} {}", i18n.t(I18nKey::HealthPassedLabel), report.passed()));
        let danger = format!("✖ {} {}", i18n.t(I18nKey::HealthDangerLabel), report.dangers());
        match report.dangers() {
            0 => ui.weak(danger),
            _ => ui.colored_label(ui.visuals().error_fg_color, danger),
        };
        open_all = fold_buttons(ui, i18n);
    });
    if !report.has_oar {
        ui.weak(i18n.t(I18nKey::HealthOarSkippedHint));
    }
    ui.separator();

    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        checks_ui(ui, i18n, I18nKey::HealthNodesLabel, &report.nodes, open_all);
        ui.add_space(12.0);
        checks_ui(ui, i18n, I18nKey::HealthAnimationsLabel, &report.animations, open_all);
        ui.add_space(12.0);
        objects_ui(ui, i18n, &report.objects, open_all);
        ui.add_space(12.0);
        used_hkx_ui(ui, i18n, report, open_all);
    });
}

/// `[Expand all] [Collapse all]` at the right end. Returns whether all sections are to be open, after a click.
fn fold_buttons(ui: &mut egui::Ui, i18n: &I18nMap) -> Option<bool> {
    let mut open_all = None;
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        // From the right.
        for (icon, hover, is_open) in [
            (Icon::ChevronsDownUp, I18nKey::CollapseAllButton, false),
            (Icon::ChevronsUpDown, I18nKey::ExpandAllButton, true),
        ] {
            if ui.add(Button::new("").glyph(icon).small()).on_hover_text(i18n.t(hover)).clicked() {
                open_all = Some(is_open);
            }
        }
    });
    open_all
}

/// The section of the counts `checks`. `open`: see [`section`].
fn checks_ui(ui: &mut egui::Ui, i18n: &I18nMap, title: I18nKey, checks: &[Check], open: Option<bool>) {
    let dangers = checks.iter().filter(|check| check.is_danger()).count();
    section(ui, i18n, (title, checks.len(), dangers), open, |ui| {
        egui::Grid::new(title).num_columns(4).striped(true).spacing([16.0, 6.0]).show(ui, |ui| {
            for check in checks {
                check_row(ui, i18n, check);
                ui.end_row();
            }
        });
    });
}

/// What is wrong in each file the merge wrote.
fn objects_ui(ui: &mut egui::Ui, i18n: &I18nMap, files: &[FileCheck], open: Option<bool>) {
    let dangers = files.iter().filter(|file| !file.problems.is_empty()).count();
    section(ui, i18n, (I18nKey::HealthObjectsLabel, files.len(), dangers), open, |ui| {
        if dangers > 0 {
            ui.weak(i18n.t(I18nKey::HealthObjectsHint));
        }
        for FileCheck { name, problems } in files {
            ui.horizontal(|ui| {
                mark(ui, !problems.is_empty());
                ui.label(name);
            });
            for problem in problems {
                ui.indent(&problem.message, |ui| {
                    ui.label(&problem.message);
                    mods_ui(ui, &problem.mods);
                });
            }
        }
    });
}

/// The files of the wrong game, by project and directory.
fn used_hkx_ui(ui: &mut egui::Ui, i18n: &I18nMap, report: &Report, open: Option<bool>) {
    let projects = &report.used_hkx;
    let dangers = projects.iter().filter(|project| !project.problems.is_empty()).count();
    section(ui, i18n, (I18nKey::HealthUsedHkxLabel, projects.len(), dangers), open, |ui| {
        if dangers > 0 && !report.has_oar {
            ui.weak(i18n.t(I18nKey::HealthUsedHkxGlobHint)); // It has no OAR, as the directory is a glob.
        }
        for UsedHkx { name, files, problems } in projects {
            ui.horizontal(|ui| {
                mark(ui, !problems.is_empty());
                ui.label(format!("{name} ({})", thousands(*files)));
            });
            for HkxProblem { dir, message, files } in problems {
                ui.indent((dir, message), |ui| {
                    ui.strong(dir.display().to_string());
                    ui.label(format!("{message} ({})", files.len()));
                    ui.weak(files.join(", "));
                });
            }
        }
    });
}

/// A section that is open at first. `open`: opens or closes it now. Its dangers are also seen while it is closed.
fn section(
    ui: &mut egui::Ui,
    i18n: &I18nMap,
    (title, total, dangers): (I18nKey, usize, usize),
    open: Option<bool>,
    add_rows: impl FnOnce(&mut egui::Ui),
) {
    let header = match dangers {
        0 => format!("{} ({total})", i18n.t(title)),
        _ => format!("{} ({total})  ✖ {dangers}", i18n.t(title)),
    };
    let header = egui::RichText::new(header).heading();
    egui::CollapsingHeader::new(header).id_salt(title).default_open(true).open(open).show(ui, add_rows);
}

fn mark(ui: &mut egui::Ui, is_danger: bool) {
    let (mark, color) = match is_danger {
        true => ("✖", ui.visuals().error_fg_color),
        false => ("✓", PASSED_COLOR),
    };
    ui.colored_label(color, mark);
}

/// The mods that something is from, a line each. e.g. `← Character Behaviors Enhanced (zcbe)`
fn mods_ui(ui: &mut egui::Ui, mods: &[String]) {
    for name in mods {
        ui.strong(format!("    ← {name}"));
    }
}

fn check_row(ui: &mut egui::Ui, i18n: &I18nMap, check: &Check) {
    mark(ui, check.is_danger());
    number(ui, format!("{} / {}", thousands(check.count), thousands(check.limit)));
    number(ui, format!("{}%", check.percent()));

    ui.horizontal(|ui| {
        ui.label(&check.name);
        if !check.missing.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, "⚠").on_hover_ui(|ui| {
                ui.label(i18n.t(I18nKey::HealthMissingHover));
                for missing in &check.missing {
                    ui.label(format!("- {}", missing.name));
                    mods_ui(ui, &missing.mods);
                }
                ui.add_space(6.0);
                ui.label(i18n.t(I18nKey::HealthMissingHint));
            });
        }
    });
}

fn number(ui: &mut egui::Ui, text: String) {
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(text));
}

/// `65535` -> `65,535`
fn thousands(number: usize) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && digits.len().saturating_sub(index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, count: usize) -> Check {
        Check { name: name.to_owned(), count, limit: 65_535, missing: Vec::new() }
    }

    /// The texts of the third frame, with their places: a grid knows its widths after the first.
    fn drawn(add: impl Fn(&mut egui::Ui, &I18nMap)) -> Vec<(String, egui::Rect)> {
        let ctx = egui::Context::default();
        ctx.all_styles_mut(|style| style.animation_time = 0.0); // Sections open and close at once.
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, WINDOW_SIZE.into()));
        let i18n = I18nMap::default();
        let mut shapes = Vec::new();
        for _ in 0..3 {
            let input = egui::RawInput { screen_rect, ..Default::default() };
            let mut output = ctx.run_ui(input, |ui| add(ui, &i18n));
            output.textures_delta.clear(); // No renderer to hand the font atlas to.
            shapes = output.shapes;
        }
        let texts = shapes.into_iter().filter_map(|shape| match shape.shape {
            egui::Shape::Text(text) => Some((text.galley.text().to_owned(), text.visual_bounding_rect())),
            _ => None,
        });
        texts.collect()
    }

    #[test]
    fn numbers_end_at_one_line_and_leave_room_for_the_name() {
        let nodes = vec![check("actors/a.hkx", 60_012), check("actors/b.hkx", 7)];
        let report = Report { nodes, animations: Vec::new(), objects: Vec::new(), used_hkx: Vec::new(), has_oar: true };
        let texts = drawn(|ui, i18n| report_ui(ui, i18n, &report));
        let rect =
            |wanted: &str| texts.iter().find(|(text, _)| text == wanted).unwrap_or_else(|| panic!("{texts:?}")).1;

        let (many, few) = (rect("60,012 / 65,535"), rect("7 / 65,535"));
        assert!((many.right() - few.right()).abs() < 1.5, "{many} {few}");
        assert!(many.right() < rect("91%").left());
        assert!(rect("91%").right() < rect("actors/a.hkx").left());
        assert!(rect("actors/a.hkx").right() < WINDOW_SIZE[0] / 2.0, "the columns are as wide as their texts");
    }

    #[test]
    fn a_closed_section_still_tells_its_dangers() {
        let checks = [check("actors/a.hkx", 65_000), check("actors/b.hkx", 7)];
        let texts = |open| drawn(|ui, i18n| checks_ui(ui, i18n, I18nKey::HealthNodesLabel, &checks, open));
        let has = |texts: &[(String, egui::Rect)], wanted: &str| texts.iter().any(|(text, _)| text.contains(wanted));

        let open = texts(None);
        assert!(has(&open, "(2)  ✖ 1") && has(&open, "actors/a.hkx"), "open at first: {open:?}");
        let closed = texts(Some(false));
        assert!(has(&closed, "(2)  ✖ 1") && !has(&closed, "actors/a.hkx"), "{closed:?}");
    }

    #[test]
    fn numbers_are_grouped_by_three_digits() {
        assert_eq!([0, 999, 1000, 65_535, 1_234_567].map(thousands), ["0", "999", "1,000", "65,535", "1,234,567"]);
    }
}
