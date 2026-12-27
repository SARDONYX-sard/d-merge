//! The editor pane's own work: what it computes from the open object, seeing only the behavior and
//! the settings it is given. See [`EditorPane`].
//!
//! ```text
//! refresh_preview      the patch, its check, the underlines, the inline diff   (after a pause)
//! expire_preview       the pause after typing is over: the preview is due
//! apply_focus_request  the keyboard to the editor, the cursor to a line
//! field_values         the enum / flag values of the behavior's fields, once per behavior
//! refresh_trigger_names  the trigger names of clip data, for the completion
//! step_change          `]c` / `[c`: the next / previous change
//! reverted_block       the text with a block of the preview put back
//! ```

use std::{borrow::Cow, path::Path, rc::Rc, time::Instant};

use egui_code_editor::{CodeEditorState, Diagnostic, InlineDiff};
use gui_shared::settings::{
    pages::patch_editor::WorkspaceView,
    ui::editor::{EditorMode, LspOptions},
};

use crate::patch::{
    FocusAt, REFRESH_DELAY, anim, editor,
    workspace::{Behavior, ExportFormat, PANDORA_DOC},
};

/// What the preview is computed with: the mod code, the export's format.
#[derive(Debug, Clone, Copy)]
pub(super) struct PreviewSettings<'a> {
    pub(super) code: &'a str,
    pub(super) export_format: ExportFormat,
    /// The object is a new one nothing links to: see [`editor::diagnostics::not_linked`].
    pub(super) not_linked: bool,
    /// The mod codes of the referenced mods that are off: see [`editor::used_names`].
    pub(super) off_mods: &'a [String],
}

/// The editor of the open object, and what is shown beside it.
///
/// ```text
/// [tabs]                                             (EditorArea::tabs)
/// ┌ editor (text, state) ──────────┬ preview / merge ┐
/// │ underlines: problems            │ preview_view    │
/// │ inline diff: inline_diff        │ merge_values    │
/// └─────────────────────────────────┴─────────────────┘
/// [status bar: mode, lsp]
/// ```
#[derive(Debug, Default)]
pub(super) struct EditorPane {
    /// The text in the editor.
    pub(super) text: String,
    /// What `text` belongs to: `(behavior, id)`.
    pub(super) opened: Option<(usize, String)>,
    pub(super) state: CodeEditorState,
    /// The editor had the keyboard last frame. See [`Self::note_focus`].
    pub(super) had_focus: bool,
    /// Where the keyboard goes next frame.
    pub(super) focus: Option<FocusAt>,
    /// The tab was just opened: once its inline diff is known, if it is shown, the cursor goes to the
    /// first change, as VS Code's diff editor opens. A tab shown before keeps where it was.
    pub(super) to_first_change: bool,
    /// A line the cursor goes to without the keyboard: see [`Self::first_change`].
    place_at: Option<usize>,
    /// The line of the cursor, last frame.
    pub(super) cursor_line: usize,
    /// The patch of the open object and the parser's word on it. `None`: to compute again, see
    /// [`EditorArea::refresh_preview`].
    pub(super) preview: Option<(Option<String>, Result<(), editor::parser_error::ParserError>)>,
    /// When the text was last typed: the preview waits for a pause.
    pub(super) typed_at: Option<Instant>,
    /// The problems of the open object, underlined in the editor.
    pub(super) problems: Vec<Diagnostic>,
    pub(super) inline_diff: InlineDiff,
    pub(super) show_inline_diff: bool,
    pub(super) show_preview: bool,
    /// The node graph is shown in place of the text. See [`super::view`]'s `graph`.
    pub(super) show_graph: bool,
    /// The node graph's details panel is folded to a strip.
    pub(super) details_folded: bool,
    pub(super) graph_view: egui_graph_view::GraphView<crate::patch::tree::Node>,
    /// The preview scrolls with the cursor.
    pub(super) follow_preview: bool,
    pub(super) preview_view: Option<editor::preview::Preview>,
    /// What the merge panel shows, and the lines accepted last. See [`editor::merge`].
    pub(super) merge_values: Option<editor::resolve::MergeValues>,
    pub(super) merge_accepted: Vec<String>,
    /// The window of the references of an object.
    pub(super) references: Option<egui_code_editor::ReferenceList>,
    /// Back and forward, as `Alt+←` / `Alt+→`.
    pub(super) history: egui_code_editor::NavHistory<String>,
    pub(super) mode: EditorMode,
    pub(super) lsp: LspOptions,
    pub(super) show_lsp_options: bool,
    /// `(behavior, values)`: enum / flag values per field, for the completion.
    pub(super) field_values: Option<(usize, Rc<editor::language::FieldValues>)>,
    /// What each line of an animation data file is. See [`anim::lines`].
    pub(super) anim_roles: Vec<anim::lines::LineRole>,
    /// The same, of each line of the preview (the patch, with its markers): for its colors.
    pub(super) preview_roles: Vec<anim::lines::LineRole>,
    /// The trigger names of the clip data template, read once; and those known now, for the completion.
    template_triggers: Option<std::collections::BTreeSet<String>>,
    pub(super) trigger_names: Vec<String>,
    /// `(cursor line, states)`: what the state field of that line can take, for the completion. See
    /// [`Self::refresh_state_choices`].
    pub(super) state_choices: Option<(usize, Vec<editor::ids::assist::StateChoice>)>,
    /// `((cursor line, text length), path)`: the breadcrumbs above the editor. See
    /// [`Self::refresh_crumbs`].
    pub(super) crumbs: Option<((usize, usize), Vec<egui_code_editor::Crumb>)>,
}

impl EditorPane {
    /// The path of XML elements to the cursor line, read again only when the line or the text's
    /// length changed: it is read from the start of the text.
    pub(super) fn refresh_crumbs(&mut self) {
        let key = (self.cursor_line, self.text.len());
        if self.crumbs.as_ref().is_none_or(|(at, _)| *at != key) {
            self.crumbs = Some((key, egui_code_editor::languages::xml_path(&self.text, self.cursor_line)));
        }
    }

    /// The states the state field of the cursor line can take (`toStateId`, ...). Read again only
    /// when the cursor moved to another line, or the text was checked again after typing.
    pub(super) fn refresh_state_choices(&mut self, behavior: &Behavior) {
        let line = self.cursor_line;
        if self.state_choices.as_ref().is_none_or(|(at, _)| *at != line) {
            // Every state field ends so: `startStateId`, `toStateId`, `to/fromNestedStateId`.
            let is_state_field = self.text.lines().nth(line).is_some_and(|text| text.contains("StateId\""));
            let choices = if is_state_field {
                let index = editor::ids::IdIndex::new(behavior);
                editor::ids::assist::state_choices(&self.text, line, &index)
            } else {
                Vec::new()
            };
            self.state_choices = Some((line, choices));
        }
    }

    /// Notes whether the editor has the keyboard this frame. Returns whether it just got it: the
    /// side bar shows its object again then, as VS Code's explorer follows the file being edited.
    pub(super) const fn note_focus(&mut self, has_focus: bool) -> bool {
        let got = has_focus && !self.had_focus;
        self.had_focus = has_focus;
        got
    }

    /// Gives the editor the keyboard and moves its cursor, if that was asked for.
    pub(super) fn apply_focus_request(&mut self, ctx: &egui::Context, editor: egui::Id) {
        if let Some(line) = self.place_at.take() {
            let index = egui_code_editor::text_pos::LinePos { line, column: 0 }.to_char_index(&self.text);
            egui_code_editor::place_cursor(ctx, editor, index);
        }
        let Some(at) = self.focus.take() else { return };
        let index = match at {
            FocusAt::Line(line) => egui_code_editor::text_pos::LinePos { line, column: 0 }.to_char_index(&self.text),
            FocusAt::At(at) => at.to_char_index(&self.text),
            FocusAt::Keep => egui::TextEdit::load_state(ctx, editor)
                .and_then(|state| state.cursor.char_range())
                .map_or(0, |range| range.primary.index.0),
        };
        egui_code_editor::set_cursor(ctx, editor, index);
    }

    /// The pause after typing is over: `preview` goes, for [`Self::refresh_preview`] to compute it.
    /// Until then the last results stay on screen, as in VS Code.
    pub(super) fn expire_preview(&mut self, ctx: &egui::Context) {
        let Some(typed_at) = self.typed_at else { return };
        let left = REFRESH_DELAY.saturating_sub(typed_at.elapsed());
        if left.is_zero() {
            self.typed_at = None;
            self.preview = None;
        } else {
            ctx.request_repaint_after(left);
        }
    }

    /// Recomputes the patch of object `id` of `behavior`, its check and the underlines after the text
    /// changed. Returns whether it did (the work's problems are then to look at again).
    pub(super) fn refresh_preview(&mut self, behavior: &Behavior, id: &str, settings: PreviewSettings<'_>) -> bool {
        if self.preview.is_some() {
            return false;
        }

        self.state_choices = None; // the states may have changed
        let patch = behavior.patch(settings.code, id);
        let check = patch.as_deref().map_or(Ok(()), |patch| behavior.validate(id, patch));
        self.problems = self.field_problems(behavior, id, (settings.code, settings.off_mods));
        if settings.not_linked {
            self.problems.insert(0, editor::diagnostics::not_linked(&self.text));
        }

        // Keep the ▲ / ▼ position across edits.
        let current = self.preview_view.as_ref().map_or(0, |view| view.current);
        let nemesis_view = patch.as_deref().map(editor::preview::Preview::new);
        // The parser reads the patch, whose lines are the Nemesis preview's: back to the editor's.
        if let Err(error) = &check {
            let view = nemesis_view.as_ref();
            let to_editor_line = |line| view.and_then(|view| view.editor_line_of(line, &self.text));
            editor::diagnostics::add_parser_error(&mut self.problems, &self.text, error, to_editor_line);
        }

        // What the export would write. Animation data stays lines: Pandora's export doesn't write it.
        let as_pandora = settings.export_format == ExportFormat::PandoraV5 && !behavior.is_anim();
        let (view, check) = if as_pandora {
            match editor::pandora::op_preview(behavior, id) {
                Ok(view) => (Some(view), Ok(())),
                Err(problem) => (None, Err(editor::parser_error::ParserError::without_place(problem))),
            }
        } else {
            (nemesis_view, check)
        };
        self.preview_view = view;
        // Its rows are the patch's lines: colored by what each is, as the editor's.
        self.preview_roles = match patch.as_deref() {
            Some(patch) if behavior.is_anim() => anim::lines::roles(behavior.anim_data, id, patch),
            _ => Vec::new(),
        };
        if let Some(view) = &mut self.preview_view {
            view.keep_current(current);
        }

        self.preview = Some((patch.map(Cow::into_owned), check));
        self.inline_diff = behavior
            .template_text_like(id, &self.text)
            .map_or_else(InlineDiff::default, |template| InlineDiff::between(&template, &self.text));
        self.first_change();
        true
    }

    /// A tab just opened from the tree goes to its first change, if the inline diff is shown (see
    /// `to_first_change`). The keyboard stays where it is: in the tree, say.
    fn first_change(&mut self) {
        if !std::mem::take(&mut self.to_first_change) || !self.show_inline_diff {
            return;
        }
        self.place_at = self.inline_diff.first_line();
    }

    /// The underlines of the text itself (the parser's come after).
    fn field_problems(
        &mut self,
        behavior: &Behavior,
        id: &str,
        (code, off_mods): (&str, &[String]),
    ) -> Vec<egui_code_editor::Diagnostic> {
        if id == PANDORA_DOC {
            editor::pandora::diagnostics(&self.text, behavior)
        } else if behavior.is_anim() {
            self.anim_roles = anim::lines::roles(behavior.anim_data, id, &self.text);
            Vec::new() // only the parser's: see `anim_lines`
        } else if behavior.is_ref(id) {
            Vec::new() // not this mod's to fix
        } else {
            let is_new = behavior.added.contains_key(id);
            let mut problems = editor::diagnostics::field_diagnostics(&self.text, behavior, is_new, code);
            let index = editor::ids::IdIndex::new(behavior);
            problems.extend(editor::ids::id_diagnostics(&self.text, id, &index));
            problems.extend(editor::used_names::UsedNames::new(behavior, off_mods).diagnostics(&self.text));
            problems
        }
    }

    /// Enum / flag values only depend on the template: computed once per behavior (`index`).
    pub(super) fn field_values(&mut self, index: usize, behavior: &Behavior) -> Rc<editor::language::FieldValues> {
        let cached = self.field_values.take().filter(|(cached, _)| *cached == index);
        let (_, values) = cached.unwrap_or_else(|| (index, Rc::new(editor::language::field_values(behavior))));
        self.field_values = Some((index, Rc::clone(&values)));
        values
    }

    /// In a clip data file, trigger lines complete with the known names (the template's read once).
    pub(super) fn refresh_trigger_names(&mut self, behavior: &Behavior, template_dir: &Path) {
        if !behavior.anim_data {
            return;
        }
        let template = self.template_triggers.get_or_insert_with(|| anim::data::template_trigger_names(template_dir));
        self.trigger_names = anim::data::trigger_names(template, behavior);
    }

    /// `]c` / `[c`, `▲ ▼`: the next / previous change, of the inline diff if shown, else of the
    /// preview.
    pub(super) fn step_change(&mut self, forward: bool) {
        if self.show_inline_diff {
            if let Some(line) = self.inline_diff.step(self.cursor_line, forward) {
                self.focus = Some(FocusAt::Line(line));
            }
        } else if self.show_preview
            && let Some(view) = &mut self.preview_view
        {
            view.step(forward);
        }
    }

    /// The text with block `block` of the preview put back as in `template`: an operation of the
    /// Pandora file, or a hunk of the Nemesis patch. `None`: no such block.
    pub(super) fn reverted_block(&self, template: &str, block: usize) -> Option<String> {
        let is_pandora = self.preview_view.as_ref().is_some_and(editor::preview::Preview::is_pandora);
        if is_pandora {
            let opened = nemesis_diff::open_kept_arrays(&self.text);
            pandora_patch::doc::without_op(template, &opened, block)
        } else {
            Some(nemesis_diff::revert_hunk(template, &self.text, block))
        }
    }

    /// The editor's settings, shared with the hkanno editor.
    pub(super) fn read_options(&mut self, editor: &LspOptions) {
        self.mode = editor.editor_mode;
        self.lsp.clone_from(editor);
    }

    /// Back to the settings: changed by the keymap box and the options window.
    pub(super) fn write_options(&mut self, editor: &mut LspOptions) {
        // Both hold the keymap: the box only changes `editor_mode`.
        self.lsp.editor_mode = self.mode;
        if *editor != self.lsp {
            editor.clone_from(&self.lsp);
        }
    }

    /// What is shown beside the text, kept in the settings.
    pub(super) const fn read_view(&mut self, settings: &WorkspaceView) {
        self.show_inline_diff = settings.inline_diff;
        self.follow_preview = settings.follow_preview;
        self.show_preview = settings.show_preview;
    }

    pub(super) const fn write_view(&self, settings: &mut WorkspaceView) {
        settings.inline_diff = self.show_inline_diff;
        settings.show_preview = self.show_preview;
        settings.follow_preview = self.follow_preview;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The preview of animation data is colored as its editor: each of its rows (the patch's lines,
    /// markers too) has its role; a path is a string.
    #[test]
    fn the_preview_of_anim_data_has_its_roles() {
        use egui_code_editor::Language as _;
        let mut anim_data = Behavior::open(Path::new("meshes/animationdatasinglefile.bin")).unwrap();
        let header = "$header$/$header$.txt";
        anim_data.added.insert(
            header.to_owned(),
            "A.txt
<!-- MOD_CODE ~m~ OPEN -->
New.txt
<!-- CLOSE -->
"
            .to_owned(),
        );
        let mut pane = EditorPane::default();
        let settings =
            PreviewSettings { code: "m", export_format: ExportFormat::default(), not_linked: false, off_mods: &[] };
        pane.refresh_preview(&anim_data, header, settings);

        let rows = pane.preview_view.as_ref().map_or(0, |view| view.lines().len());
        assert!(pane.preview_roles.len() >= rows, "a role for each row: {} of {rows}", pane.preview_roles.len());
        let anim = anim::lines::AnimLanguage { roles: &pane.preview_roles, cursor_line: 0, trigger_names: &[] };
        let visuals = egui::Visuals::dark();
        let palette = egui_code_editor::languages::Palette::new(true);
        assert_eq!(anim.highlight_at(2, "New.txt", &visuals), [(0..7, palette.string)], "a path, green");
    }

    /// Only getting the keyboard asks: keeping it does not, or the side bar could not be scrolled.
    #[test]
    fn getting_into_the_editor_asks_the_side_bar_to_follow() {
        let mut pane = EditorPane::default();
        assert!(pane.note_focus(true));
        assert!(!pane.note_focus(true));
        assert!(!pane.note_focus(false));
        assert!(pane.note_focus(true));
    }

    /// A tab just opened goes to its first change while the inline diff shows, once; not without the
    /// inline diff.
    #[test]
    fn a_tab_just_opened_goes_to_its_first_change() {
        let diff = || egui_code_editor::InlineDiff::between("a\nb\nc\nd\n", "a\nb\nx\nd\n");
        let mut pane = EditorPane { inline_diff: diff(), show_inline_diff: true, ..Default::default() };

        pane.to_first_change = true;
        pane.first_change();
        assert_eq!(pane.place_at, Some(2));
        pane.place_at = None;
        pane.first_change();
        assert_eq!(pane.place_at, None, "once");

        pane.to_first_change = true;
        pane.show_inline_diff = false;
        pane.first_change();
        assert_eq!(pane.place_at, None, "no inline diff shown");
    }

    /// The template has an array's pointers on one line, and a mod's patch one per line: only the pointers that
    /// differ are changes, and `↶` puts them back.
    #[test]
    fn only_the_changed_pointers_of_an_array_are_a_change() {
        let array = |pointers: &str| format!("<hkparam name=\"generators\" numelements=\"4\">\n{pointers}</hkparam>\n");
        let (template, edited) = (array("\t#1 #2 #2 #3\n"), array("\t#1\n\t#2\n\t#9\n\t#3\n"));

        let template = nemesis_diff::laid_out_like(&template, &edited);
        let diff = InlineDiff::between(&template, &edited);
        assert_eq!(diff.hunks.len(), 1);
        assert_eq!(diff.hunks[0].old_lines, ["\t#2"]);
        assert_eq!(diff.hunks[0].new_lines, 3..4);
        assert_eq!(InlineDiff::revert(&template, &edited, 0), array("\t#1\n\t#2\n\t#2\n\t#3\n"));
    }

    /// Vim `]c`: in the text while the inline diff shows, else in the preview.
    #[test]
    fn the_change_keys_go_to_what_shows_the_changes() {
        let mut pane = EditorPane {
            inline_diff: egui_code_editor::InlineDiff::between("a\nb\nc\nd\n", "a\nx\nc\ny\n"),
            preview_view: Some(crate::patch::editor::preview::Preview::new(
                "<!-- MOD_CODE ~m~ OPEN -->\nb\n<!-- CLOSE -->\n<!-- MOD_CODE ~m~ OPEN -->\nd\n<!-- CLOSE -->\n",
            )),
            show_inline_diff: true,
            show_preview: true,
            ..Default::default()
        };
        let current = |pane: &EditorPane| pane.preview_view.as_ref().map(|view| view.current);

        pane.step_change(true);
        assert!(matches!(pane.focus, Some(FocusAt::Line(1))));
        pane.cursor_line = 1;
        pane.step_change(true);
        assert!(matches!(pane.focus, Some(FocusAt::Line(3))));
        pane.cursor_line = 3;
        pane.step_change(false);
        assert!(matches!(pane.focus, Some(FocusAt::Line(1))));
        assert_eq!(current(&pane), Some(0), "the preview stays");

        pane.focus = None;
        pane.show_inline_diff = false;
        pane.step_change(true);
        assert_eq!(current(&pane), Some(1));
        assert!(pane.focus.is_none(), "the cursor stays");

        pane.show_preview = false;
        pane.step_change(true);
        assert_eq!(current(&pane), Some(1), "neither shows");
    }

    /// `LspOptions` holds the keymap too: it must not put back the one it was given.
    #[test]
    fn the_keymap_box_changes_the_keymap() {
        let mut pane = EditorPane::default();
        let mut editor = LspOptions { editor_mode: EditorMode::Normal, ..LspOptions::default() };
        pane.read_options(&editor);
        pane.mode = EditorMode::Vim;
        pane.write_options(&mut editor);
        assert_eq!(editor.editor_mode, EditorMode::Vim);

        pane.read_options(&editor);
        pane.lsp.hover = !pane.lsp.hover;
        pane.write_options(&mut editor);
        assert_eq!(editor.hover, pane.lsp.hover);
        assert_eq!(editor.editor_mode, EditorMode::Vim);
    }
}
