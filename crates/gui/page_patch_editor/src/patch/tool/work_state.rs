//! The work: what is being made (the behaviors and their edits), where it lives, and when it is
//! saved. Nothing here is drawn.
//!
//! ```text
//! workspace     the behaviors, their edits and new objects, the history
//! place         which work it is, and where its files are
//! autosave      when it is saved next
//! job           reading a mod / renaming its code on another thread (nothing saves meanwhile)
//! names         the events / variables / pointers of the active behavior, kept up to date
//! edits         a counter of edits: what is found again after one (the changes)
//! reloads       a counter of whole changes (read, loaded, closed): the problems are found again
//! user_patch    written at each save, with optional export to another folder
//! draft         what `Edit...` of a conflict proposed, until it is edited
//! ```

use std::{collections::BTreeSet, rc::Rc};

use gui_shared::settings::pages::{
    patch::mod_item::{ModItem, is_code_on},
    patch_editor::RecentWork,
};

use crate::patch::{
    editor::names::{Names, NamesCache},
    tool::{autosave::Autosave, job::Job, place::WorkPlace, selection::Selection},
    user_patch::Draft,
    workspace::{PANDORA_DOC, Workspace, pandora},
};

/// See the module docs.
#[derive(Debug, Default)]
pub(in crate::patch) struct Work {
    pub(in crate::patch) workspace: Workspace,
    /// Which work is open, and where its files are.
    pub(in crate::patch) place: WorkPlace,
    /// When the work is saved next.
    pub(super) autosave: Autosave,
    /// What runs on another thread: reading a mod, renaming its code. See [`crate::patch::tool::job`].
    pub(super) job: Option<Job>,
    /// The names of the events / variables panel and the completion.
    pub(super) names: NamesCache,
    /// Edits made, counted: what is found anew after one, e.g. [`crate::patch::side_area::changes::Pending`].
    pub(super) edits: u64,
    /// The work changed as a whole, counted: see [`Self::reset_names`].
    pub(super) reloads: u64,
    /// The works opened lately, the last one first. From the settings.
    pub(in crate::patch) recent: Vec<RecentWork>,
    /// `output` / `code` were taken from the settings.
    pub(in crate::patch) restored: bool,
    /// A mod was written since the conflict check last asked.
    pub(in crate::patch) mod_written: bool,
    /// The user patch was written since then: only it is for the check to read again.
    pub(in crate::patch) user_patch_written: bool,
    /// What was edited of the active behavior since the Pandora file was last synced.
    pub(super) pandora_edited: Vec<String>,
    /// The projects of the clip data template, read once. See [`crate::patch::anim::data::template_projects`].
    pub(super) template_projects: Option<Vec<String>>,
    /// Dedicated user patch workspace. See [`crate::patch::user_patch`].
    pub(in crate::patch) user_patch: bool,
    /// Never export an empty workspace over a user patch that failed to load.
    pub(in crate::patch) user_patch_error: Option<String>,
    /// The mod codes of the referenced mods that are off in the mod list. Only the user patch follows it: see
    /// [`Self::follow_mod_list`].
    pub(in crate::patch) off_mods: Vec<String>,
    /// The [`Self::edits`] they were found of, and the referenced mods nothing uses. See [`Self::with_unused_refs`].
    unused_refs: Option<(u64, BTreeSet<String>)>,
    /// What `Edit...` proposed, until it is edited. See [`Draft`].
    pub(in crate::patch) draft: Option<Draft>,
    /// The value of a conflict `Edit...` asked for, taken in on the next frame: see
    /// [`crate::patch::user_patch::take_in_resolution`].
    pub(in crate::patch) resolution: Option<gui_shared::patch::ResolveRequest>,
}

impl Work {
    /// Something to save: it will be, a moment from now, and what is found of the edits is found again.
    pub(in crate::patch) fn mark_dirty(&mut self) {
        self.autosave.changed();
        self.edits = self.edits.saturating_add(1);
    }

    /// `Ctrl+S` / Vim `:w`: saved on the next frame.
    pub(in crate::patch) fn save_soon(&mut self) {
        self.autosave.save_soon();
    }

    /// It was written by other means: nothing is left to save.
    pub(in crate::patch) const fn saved(&mut self) {
        self.autosave.take();
    }

    /// When the first change not saved yet was: give it to [`Self::not_changed`] around what must not
    /// count as a change (e.g. a proposal shown, not taken yet).
    pub(in crate::patch) const fn change_mark(&self) -> Option<std::time::Instant> {
        self.autosave.since()
    }

    /// Back to `mark` of [`Self::change_mark`]: what was done since is no change. `sel` is shown,
    /// and that is no change either.
    pub(in crate::patch) fn not_changed(&mut self, mark: Option<std::time::Instant>, sel: &Selection) {
        self.autosave.restore(mark);
        self.seen(sel);
    }

    /// `sel` is shown, and that is no change: e.g. the work was just opened there.
    pub(in crate::patch) fn seen(&mut self, sel: &Selection) {
        self.autosave.seen_at(sel.active, sel.selected.as_ref());
    }

    /// The job running, if any: see [`crate::patch::tool::job`].
    pub(in crate::patch) const fn job(&self) -> Option<&Job> {
        self.job.as_ref()
    }

    /// Edits made, counted: see [`Self::edits`].
    pub(in crate::patch) const fn edits(&self) -> u64 {
        self.edits
    }

    /// Whole changes of the work, counted: see [`Self::reset_names`].
    pub(in crate::patch) const fn reloads(&self) -> u64 {
        self.reloads
    }

    /// Where a file of the animation data `active` can go. The template's are read once.
    pub(in crate::patch) fn anim_projects(&mut self, active: usize) -> Vec<String> {
        let is_anim_data = self.workspace.behaviors[active].anim_data;
        if is_anim_data && self.template_projects.is_none() {
            let dir = std::path::Path::new(&self.place.template_dir);
            self.template_projects = Some(crate::patch::anim::data::template_projects(dir));
        }
        let template = if is_anim_data { self.template_projects.as_deref().unwrap_or_default() } else { &[] };
        crate::patch::anim::data::project_folders(&self.workspace.behaviors[active], template)
    }

    /// Mods may have been turned on or off in `list`: what uses the ones that are off is a problem. Returns
    /// whether that changed, so that the problems are found again.
    ///
    /// Runs every frame of the window, and only compares then.
    pub(in crate::patch) fn follow_mod_list(&mut self, list: &[ModItem]) -> bool {
        let off = || self.workspace.ref_codes().filter(|code| !is_code_on(list, code));
        if off().eq(self.off_mods.iter().map(String::as_str)) {
            return false;
        }
        self.off_mods = off().map(str::to_owned).collect();
        self.reset_names();
        true
    }

    /// What the bar of the references shows: the work, and the mod codes of the references of the user patch that
    /// nothing uses (none for a mod: it depends on all it references).
    ///
    /// Asked for every frame, but only looked for again once an edit was saved.
    pub(in crate::patch) fn with_unused_refs(&mut self) -> (&mut Workspace, &BTreeSet<String>) {
        let is_known = self.unused_refs.as_ref().is_some_and(|(edits, _)| *edits == self.edits);
        if self.user_patch && !is_known && !self.autosave.is_dirty() {
            let unused = self.workspace.unused_refs().into_iter().map(str::to_owned).collect();
            self.unused_refs = Some((self.edits, unused));
        }

        let (_, unused) = self.unused_refs.get_or_insert_default();
        (&mut self.workspace, unused)
    }

    /// The references of the user patch that nothing uses go, if that is wanted. Returns whether there were any.
    ///
    /// Only once its window closes: until then an undo can bring back what uses them. What was read of them stays in
    /// the behaviors, so the work is to be read again.
    pub(in crate::patch) fn remove_unused_refs(&mut self) -> bool {
        let is_read = self.job.is_none() && self.user_patch_error.is_none() && self.place.loaded_for.is_some();
        let removed = self.user_patch && is_read && self.workspace.remove_unused_refs();
        if removed {
            self.mark_dirty();
        }
        removed
    }

    /// The text of object `id` changed, or it was added or deleted: `names` takes that one in.
    pub(in crate::patch) fn object_changed(&mut self, id: &str) {
        self.names.changed(id);
        self.mark_dirty();
    }

    /// The behaviors themselves changed (loaded, closed): `names` starts over, and what was found of
    /// the work before (the changes, the problems) is not of this one.
    pub(in crate::patch) fn reset_names(&mut self) {
        self.names.reset();
        self.edits = self.edits.saturating_add(1);
        self.reloads = self.reloads.saturating_add(1);
    }

    /// The names of behavior `active`, with the changes since the last call taken in.
    ///
    /// Asked for every frame: an `Rc`, so the thousands of strings are not copied each time.
    pub(in crate::patch) fn names(&mut self, active: usize) -> Rc<Names> {
        if !self.names.is_of(active) {
            self.reset_names(); // another behavior: what was found of this one goes too
        }
        self.names.get(active, &self.workspace.behaviors[active])
    }

    /// Object `id` of behavior `active` was edited here: its part of the Pandora patch file follows
    /// at the next pause. See [`Self::sync_pandora_doc`].
    pub(in crate::patch) fn note_pandora_edit(&mut self, active: usize, id: &str) {
        if self.workspace.behaviors[active].pandora_doc.is_some()
            && !self.pandora_edited.iter().any(|edited| edited == id)
        {
            self.pandora_edited.push(id.to_owned());
        }
    }

    /// What was edited of behavior `active` since the last time goes to the other side: an object to
    /// its part of the Pandora patch file, the file to the objects. After a pause in typing, as it
    /// reads the whole file.
    pub(in crate::patch) fn sync_pandora_doc(&mut self, active: usize) {
        for id in std::mem::take(&mut self.pandora_edited) {
            let Some(behavior) = self.workspace.behaviors.get_mut(active) else { continue };
            if id != PANDORA_DOC {
                behavior.update_pandora_doc(&id);
                continue;
            }
            let (changed, _) = behavior.apply_pandora_doc();
            for changed in changed {
                self.object_changed(&changed);
            }
        }
    }

    /// The Pandora patch file of behavior `active`: the first time, it is written from what the work
    /// has changed so far.
    pub(in crate::patch) fn make_pandora_doc(&mut self, active: usize) {
        let code = self.place.mod_code.trim();
        let behavior = &mut self.workspace.behaviors[active];
        if behavior.pandora_doc.is_some() {
            return;
        }
        let doc = pandora::draft_doc(behavior, code);
        behavior.pandora_doc_ids = pandora_patch::doc::doc_object_ids(&doc);
        behavior.pandora_doc = Some(doc);
        self.mark_dirty();
    }

    /// A new object in behavior `active`, empty or a copy of `from`. Returns its id.
    pub(in crate::patch) fn new_object(&mut self, active: usize, from: Option<&str>) -> String {
        let code = self.place.mod_code.trim();
        let id = self.workspace.behaviors[active].add_object(code, from);
        self.object_changed(&id);
        id
    }

    /// Deletes a new object `id` of behavior `active`, or drops the edits of a template object.
    /// Returns whether the object is gone (its tab with it).
    pub(in crate::patch) fn revert_or_delete(&mut self, active: usize, id: &str) -> bool {
        let behavior = &mut self.workspace.behaviors[active];
        behavior.edits.remove(id);
        let is_pandora_doc = id == PANDORA_DOC && behavior.pandora_doc.take().is_some();
        let gone = behavior.added.remove(id).is_some() || is_pandora_doc;
        self.object_changed(id);
        gone
    }
}
