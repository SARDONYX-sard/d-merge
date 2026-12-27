//! Writing the real mod: only what the work read or made is replaced.

use std::{fmt::Write as _, path::Path};

use super::{
    Workspace,
    locations::{ENGINES, joined},
    write,
};
use crate::anim::patch_file::as_nemesis;

/// e.g. `Nemesis_Engine\\mod\\para\\0_master\\#0106.txt` -> `Nemesis_Engine/mod/para/0_master/#0106.txt`
pub(super) fn owned_key(relative: &Path) -> String {
    relative.to_string_lossy().replace('\\', "/")
}

/// Removes a file of [`Workspace::owned`], and the directories this leaves empty.
pub(crate) fn remove_owned(output: &Path, file: &str) -> Result<(), String> {
    let path = output.join(file);
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
        Err(err) => return Err(format!("{}: {err}", path.display())),
    }
    let mut dir = path.parent();
    while let Some(parent) = dir.filter(|parent| *parent != output) {
        if std::fs::remove_dir(parent).is_err() {
            break; // Not empty, or not there.
        }
        dir = parent.parent();
    }
    Ok(())
}

impl Workspace {
    /// `info.ini` of `Nemesis_EngineExt`: `info`, with what only that one has. What is not known is left
    /// out, so that a mod without any of it reads like Nemesis'.
    pub fn ext_info(&self, info: &str, own_code: &str) -> String {
        let mut out = info.to_owned();
        if !self.info.version.trim().is_empty() {
            let _ = write!(out, "\nversion={}", self.info.version.trim());
        }
        let deps = self.deps(own_code);
        if !deps.is_empty() {
            out.push_str("\ndeps=");
            for (at, (code, req)) in deps.into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                out.push_str(code); // e.g. `amco>=1.2.0`, `bfco`
                out.push_str(req);
            }
        }
        out
    }

    /// Is the `info.ini` of the NemesisExt mod `code` under `output` what [`Self::export`] would write? Also if there is none.
    ///
    /// e.g. not if its `deps` still has a mod that nothing uses any more
    pub fn is_ext_info_written(&self, output: &Path, code: &str) -> bool {
        let file = joined(output, &[ENGINES[1], "mod", code]).join("info.ini");
        std::fs::read_to_string(file).map_or(true, |written| written == self.ext_info(&self.info.exported(), code))
    }

    /// Writes the mod under `<output>`: each behavior to its [`Behavior::patch_dir`], `info.ini` to
    /// each mod root used. Returns the files written and the patches d-merge's Nemesis parser rejects
    /// in `Strict` mode (`behavior/#id: error`): see [`super::Behavior::validate`].
    ///
    /// By default `<output>` is the mod it was read from, so only [`Self::owned`] is replaced: what
    /// this work did not read stays (a readme, the patches of a template that is not installed).
    ///
    /// # Errors
    /// A file could not be written.
    pub fn export(&mut self, output: &Path, code: &str) -> Result<(usize, Vec<String>), String> {
        for file in &self.owned {
            remove_owned(output, file)?;
        }
        let mut owned = std::collections::BTreeSet::new();
        let result = self.write_patches(output, code, self.export_format, Some(&mut owned));
        self.owned = owned;
        result
    }

    /// Write a Nemesis copy without applying the profile's file deletion list to another folder.
    ///
    /// # Errors
    /// A file could not be written.
    pub fn export_copy(
        &self,
        output: &Path,
        code: &str,
        format: super::ExportFormat,
    ) -> Result<(usize, Vec<String>), String> {
        if format == super::ExportFormat::PandoraV5 {
            return Err("Use export_pandora for Pandora V5".into());
        }
        self.write_patches(output, code, format, None)
    }

    fn write_patches(
        &self,
        output: &Path,
        code: &str,
        format: super::ExportFormat,
        mut owned: Option<&mut std::collections::BTreeSet<String>>,
    ) -> Result<(usize, Vec<String>), String> {
        let info = self.info.exported();

        let (mut written, mut invalid) = (0_usize, Vec::new());
        let mut wrote_nemesis = false;
        let mut wrote_ext = false;
        let ext = format.is_ext();
        for behavior in &self.behaviors {
            let relative = behavior.patch_dir(code, ext);
            for id in behavior.edits.keys().chain(behavior.added.keys()) {
                let Some(patch) = behavior.patch(code, id) else { continue };
                if let Err(err) = behavior.validate(id, &patch) {
                    invalid.push(format!("{}/{id}: {err}", behavior.name));
                }
                let nemesis =
                    if behavior.anim_data && !ext { as_nemesis(id, &patch) } else { Some((id.into(), &*patch)) };
                let Some((id, patch)) = nemesis else { continue };
                let file = Path::new(&relative).join(behavior.patch_file(&id));
                write(&output.join(&file), patch)?;
                wrote_nemesis |= file.starts_with(ENGINES[0]);
                wrote_ext |= file.starts_with(ENGINES[1]);
                if let Some(files) = &mut owned {
                    files.insert(owned_key(&file));
                }
                written = written.saturating_add(1);
            }
        }
        let roots = ENGINES.map(|engine| joined(output, &[engine, "mod", code]));
        let [nemesis, ext] = roots;
        // A copy must leave metadata of other formats in the destination alone.
        if wrote_nemesis || (owned.is_some() && nemesis.is_dir()) {
            write(&nemesis.join("info.ini"), &info)?;
        }
        if wrote_ext || (owned.is_some() && ext.is_dir()) {
            write(&ext.join("info.ini"), &self.ext_info(&info, code))?;
        }
        Ok((written, invalid))
    }
}
