//! The log window: the whole log in a read-only code editor, to select, copy and search
//! (`Ctrl+F`, Vim's `/`) as in any other, with the key bindings of the settings.

use std::{ops::Range, sync::Arc};

use egui::{Color32, text::CCursor};
use egui_code_editor::{CodeEditor, CodeEditorState, EditorFeatures, EditorLabels, Keymap, Language, StatusBar};
use gui_shared::{
    i18n::{I18nKey, editor_label_texts},
    settings::ui::editor::EditorMode,
};

use crate::{
    app::{
        App,
        log::{LogText, POLL_INTERVAL},
        update_window_geometry,
    },
    ui::glass::Button,
};

/// The read-only editor of the log window. The window is drawn apart from the app, so both share it.
#[derive(Debug, Default)]
pub(crate) struct LogEditor {
    state: CodeEditorState,
    /// Picked in the status bar, for the app to take into the settings: they are of every editor.
    chosen: Option<Keymap>,
}

impl App {
    /// Renders the deferred log-viewer viewport.
    ///
    /// Opens as a separate OS window (egui deferred viewport) so it can be
    /// moved independently.  Visibility is toggled via the atomic bool
    /// [`App::show_log_window`]; closing the window sets it to `false`.
    pub(crate) fn ui_log_window(&mut self, ctx: &egui::Context) {
        use std::sync::atomic::Ordering;

        let chosen = self.log_editor.lock().chosen.take();
        if let Some(chosen) = chosen {
            self.settings.ui.lsp.editor_mode = EditorMode::from_vim(chosen.is_vim());
        }
        if !self.show_log_window.load(Ordering::Relaxed) {
            return;
        }

        let show_log_window = Arc::clone(&self.show_log_window);
        let log_text = Arc::clone(&self.log_text);
        let log_editor = Arc::clone(&self.log_editor);
        let log_window_info = Arc::clone(&self.log_window_info);

        let (inner_size, position, maximized) = {
            let log_window_info = log_window_info.read().clone();
            let inner_size = Some(egui::Vec2::new(log_window_info.width, log_window_info.height));
            let position = Some(egui::Pos2::new(log_window_info.pos_x, log_window_info.pos_y));
            let maximized = Some(log_window_info.maximized);
            (inner_size, position, maximized)
        };

        // cloned self fields(to avoid ownership err & DeadLock)
        let log_viewer_id = egui::ViewportId::from_hash_of("log_viewer");
        let copy_button_name = self.i18n.t(I18nKey::EditorCopy).to_string();
        let clear_button_name = self.i18n.t(I18nKey::ClearButton).to_string();
        let read_only_label = self.i18n.t(I18nKey::LogReadOnly).to_string();
        let editor_labels = editor_label_texts(&self.i18n).map(str::to_owned);
        let keymap = Keymap::from_vim(self.settings.ui.lsp.editor_mode.is_vim());
        let frame = Self::panel_frame();

        ctx.show_viewport_deferred(
            log_viewer_id,
            egui::ViewportBuilder {
                title: Some("Log viewer".to_string()),
                // Keep Windows from showing a white client area before the first frame.
                #[cfg(windows)]
                visible: Some(false),
                position,
                maximized,
                inner_size,
                resizable: Some(true),
                ..Default::default()
            },
            move |ui, class| {
                debug_assert!(
                    class == egui::ViewportClass::Deferred,
                    "This egui backend doesn't support multiple viewports"
                );

                let ctx = &ui.ctx().clone();
                egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                    update_window_geometry(ctx, log_viewer_id, &mut log_window_info.write());

                    ui.horizontal(|ui| {
                        if ui.add(Button::new(&clear_button_name)).clicked() {
                            log_text.lock().clear();
                        }
                        if ui.add(Button::new(&copy_button_name)).clicked() {
                            ui.ctx().copy_text(log_text.lock().as_str().to_owned());
                        }
                        ui.weak(&read_only_label);
                    });

                    let labels = EditorLabels::from_texts(editor_labels.each_ref().map(String::as_str));
                    log_view(ui, &mut log_text.lock(), (&mut log_editor.lock(), keymap), labels);
                    ui.ctx().request_repaint_after(POLL_INTERVAL); // new lines show without the mouse moving
                });

                // eframe applies viewport commands after presenting the frame.
                #[cfg(windows)]
                if ctx.cumulative_frame_nr() == 0 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                }

                if ctx.input(|i| i.viewport().close_requested()) {
                    show_log_window.store(false, Ordering::Relaxed);
                }
            },
        );
    }
}

/// The log in its editor, which follows new lines while it is scrolled to the end. Under it, the status bar: `Vim ▾`,
/// Vim's mode and what is typed of a command.
fn log_view(
    ui: &mut egui::Ui,
    log: &mut LogText,
    (editor, keymap): (&mut LogEditor, Keymap),
    labels: EditorLabels<'_>,
) {
    const EDITOR_SALT: &str = "log_viewer";
    const FEATURES: EditorFeatures = EditorFeatures {
        completion: false,
        hover: false,
        diagnostics: false,
        format: false,
        inlay_hints: false,
        signature_help: false,
    };

    egui::Panel::bottom("log_viewer_status").show(ui, |ui| {
        let mut chosen = keymap;
        let status = StatusBar::new(&editor.state, keymap).keymap_select(&mut chosen).show(ui);
        if status.keymap_changed {
            editor.chosen = Some(chosen);
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT); // the app takes it when it draws
        }
    });
    move_selection_back(ui.ctx(), egui_code_editor::editor_id(EDITOR_SALT), log.take_dropped());

    let scroll = egui::ScrollArea::both().id_salt("log_viewer_scroll").auto_shrink(false).stick_to_bottom(true);
    scroll.show(ui, |ui| {
        let version = log.version();
        CodeEditor::new(EDITOR_SALT, log.as_buffer())
            .text_version(version)
            .read_only(true)
            .language(&LogLanguage)
            .features(FEATURES)
            .keymap(keymap)
            .labels(labels)
            .minimap(true)
            .line_numbers(false)
            .whitespace(false)
            .show(ui, &mut editor.state);
    });
}

/// The first `dropped` chars of the text of the editor `id` went: the same text stays selected.
fn move_selection_back(ctx: &egui::Context, id: egui::Id, dropped: usize) {
    if dropped == 0 {
        return;
    }
    let Some(mut state) = egui::TextEdit::load_state(ctx, id) else { return };
    let Some(mut range) = state.cursor.char_range() else { return };

    for cursor in [&mut range.primary, &mut range.secondary] {
        *cursor = CCursor::new(cursor.index.0.saturating_sub(dropped));
    }
    state.cursor.set_char_range(Some(range));
    state.store(ctx, id);
}

/// The colors of a line of the log: by its level, then where it was written from.
///
/// ```text
/// 2026-12-24T18:32:12.123456Z ERROR crates\gui\page_patch\src\lib.rs:42: the message
/// ^ time and level: the level's color  ^ the location: green                 ^ the text's color
/// ```
///
/// A line without a level (the rest of a message of several lines) has the text's color.
struct LogLanguage;

impl Language for LogLanguage {
    fn highlight(&self, line: &str, visuals: &egui::Visuals) -> Vec<(Range<usize>, Color32)> {
        let Some((time, rest)) = line.split_once(' ') else { return Vec::new() };
        let level = rest.trim_start().split(' ').next().unwrap_or_default();
        let Some(color) = level_color(level, visuals) else { return Vec::new() };

        // (The time and the level are ASCII: bytes are chars.)
        let level_end = time
            .len()
            .saturating_add(1)
            .saturating_add(rest.len().saturating_sub(rest.trim_start().len()))
            .saturating_add(level.len());
        let mut colors = vec![(0..level_end, color)];

        let message = line.get(level_end..).unwrap_or_default();
        if let Some((location, _)) = message.split_once(": ") {
            let location_end = level_end.saturating_add(location.chars().count()).saturating_add(1);
            let green = if visuals.dark_mode { Color32::LIGHT_GREEN } else { Color32::DARK_GREEN };
            colors.push((level_end..location_end, green));
        }
        colors
    }
}

/// `None`: `level` is no level of the log.
fn level_color(level: &str, visuals: &egui::Visuals) -> Option<Color32> {
    Some(match level {
        "ERROR" => visuals.error_fg_color,
        "WARN" => visuals.warn_fg_color,
        "INFO" => Color32::from_rgb(0, 200, 83),
        "DEBUG" => Color32::from_rgb(80, 160, 255),
        "TRACE" => Color32::from_rgb(180, 0, 255),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_colored_by_its_level_and_location() {
        let visuals = egui::Visuals::dark();
        let parts = |line: &str| -> Vec<String> {
            let part = |(range, _): (Range<usize>, _)| line.chars().skip(range.start).take(range.len()).collect();
            LogLanguage.highlight(line, &visuals).into_iter().map(part).collect()
        };

        assert_eq!(
            parts("2026-12-24T18:32:12Z  INFO src/あ.rs:42: read: ok"),
            ["2026-12-24T18:32:12Z  INFO", " src/あ.rs:42:"]
        );
        assert_eq!(parts("2026-12-24T18:32:12Z ERROR failed"), ["2026-12-24T18:32:12Z ERROR"]);
        assert!(parts("the object `#upatch$0` does not exist").is_empty());
        assert!(parts("").is_empty());
    }

    #[test]
    fn the_selection_follows_its_text() {
        let ctx = egui::Context::default();
        let id = egui::Id::unique("log");
        let mut state = egui::text_edit::TextEditState::default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(CCursor::new(10), CCursor::new(14))));
        state.store(&ctx, id);

        move_selection_back(&ctx, id, 8);
        let range = egui::TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
        assert_eq!((range.secondary.index.0, range.primary.index.0), (2, 6));
    }

    /// Draws a frame of the log with `events`. Returns what was copied.
    fn frame(
        ctx: &egui::Context,
        (log, editor, keymap): (&mut LogText, &mut LogEditor, Keymap),
        events: Vec<egui::Event>,
    ) -> String {
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1000.0, 700.0)));
        let input = egui::RawInput { events, screen_rect, ..Default::default() };
        let mut output = ctx.run_ui(input, |ui| log_view(ui, log, (editor, keymap), EditorLabels::default()));
        output.textures_delta.clear(); // nothing is painted
        let copied = output.platform_output.commands.into_iter().find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text),
            _ => None,
        });
        copied.unwrap_or_default()
    }

    #[test]
    fn a_part_is_copied_and_nothing_is_typed() {
        let (ctx, mut log, mut editor) = (egui::Context::default(), LogText::default(), LogEditor::default());
        log.push_line("2026-12-24T18:32:12Z ERROR failed");
        log.push_line("the object `#upatch$0` does not exist");
        let text = log.as_str().to_owned();
        frame(&ctx, (&mut log, &mut editor, Keymap::Normal), Vec::new());

        let id = egui_code_editor::editor_id("log_viewer");
        let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
        let start = text.find('#').unwrap();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(CCursor::new(start), CCursor::new(start + 9))));
        state.store(&ctx, id);
        ctx.memory_mut(|memory| memory.request_focus(id));
        frame(&ctx, (&mut log, &mut editor, Keymap::Normal), Vec::new());

        assert_eq!(frame(&ctx, (&mut log, &mut editor, Keymap::Normal), vec![egui::Event::Copy]), "#upatch$0");
        frame(&ctx, (&mut log, &mut editor, Keymap::Normal), vec![egui::Event::Text("typed".to_owned())]);
        assert_eq!(log.as_str(), text);
    }

    #[test]
    fn vim_keys_work_if_the_settings_say_so() {
        let (ctx, mut log, mut editor) = (egui::Context::default(), LogText::default(), LogEditor::default());
        log.push_line("first");
        log.push_line("second");
        frame(&ctx, (&mut log, &mut editor, Keymap::Vim), Vec::new());
        egui_code_editor::set_cursor(&ctx, egui_code_editor::editor_id("log_viewer"), 0);
        frame(&ctx, (&mut log, &mut editor, Keymap::Vim), Vec::new());

        let keys = |keys: &str| keys.chars().map(|key| egui::Event::Text(key.to_string())).collect();
        frame(&ctx, (&mut log, &mut editor, Keymap::Vim), keys("j"));
        let copied = frame(&ctx, (&mut log, &mut editor, Keymap::Vim), keys("yy"));
        assert_eq!(copied.trim_end(), "second");
        frame(&ctx, (&mut log, &mut editor, Keymap::Vim), keys("dd"));
        assert_eq!(log.as_str(), "first\nsecond", "read only");
    }
}
