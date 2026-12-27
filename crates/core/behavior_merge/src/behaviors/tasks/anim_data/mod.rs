//! `animationdatasinglefile.txt` patch handling.

mod order;
pub(crate) mod path_parser;

// The patch types are shared with `fnis_patch_gen`.
pub(crate) use behavior_merge_types::anim_data::{AnimDataPatch, PatchKind};
use fast_hash::RandomState;
use indexmap::IndexMap;
use skyrim_anim_data::{
    Result as AnimResult, Str,
    anim_data::{AnimDataFile, Clip, ClipPatch, FileOrder, Header, HeaderPatch, Motion, MotionPatch},
    patch::{ListPatch, has_changes, parse_names},
};
use snafu::ResultExt as _;

use self::path_parser::{ParserType, parse_anim_data_path};
use super::anim::{AnimFile, ModIds, OwnedAnimPatch, out_of_range, parse_patches};
use crate::{
    Config,
    config::CollectedPatches,
    errors::{AnimParseSnafu, Error},
};

const ANIM_DATA_PATH: &str = "meshes/animationdatasinglefile.bin";

/// Patches of one thing each, by the index of its project, and its own in that.
type Edits<T> = IndexMap<(usize, usize), T, RandomState>;

/// Applies the patches of `animationdatasinglefile.txt`, and writes it.
///
/// # Errors
/// Returns all errors. What has none is applied.
pub(crate) fn apply_anim_data_patches(
    mut owned_patches: Vec<OwnedAnimPatch>,
    config: &Config,
    fnis_patches: Vec<AnimDataPatch<'_>>,
) -> Vec<Error> {
    let file = AnimFile { key: ANIM_DATA_PATH, config };

    let (mut patches, mut errors) = parse_patches(&mut owned_patches, |patch| parse_patch(patch, file));
    errors.extend(order::check(&patches, config.parser_mode));
    patches.retain(|patch| !file.is_hidden(patch.id, patch.target, patch.patch.file_stem()));
    patches.extend(fnis_patches);
    patches.sort_by_key(|patch| patch.priority);

    if let Some(inspect) = &config.patch_inspector {
        inspect(CollectedPatches::AnimData { target: ANIM_DATA_PATH, patches: &patches });
        return errors;
    }
    file.write_debug_patches(&patches);

    if let Err(error) = merge(patches, file, &mut errors) {
        errors.push(error);
    }
    errors
}

/// `patches`: the lowest priority first.
fn merge(patches: Vec<AnimDataPatch<'_>>, file: AnimFile<'_>, errors: &mut Vec<Error>) -> Result<(), Error> {
    let template = file.read_template()?;
    let mut anim_data_file = AnimDataFile::from_packed(&file.unpack(&template)?);
    let mut project_names = anim_data_file.project_names();

    let wrong_template = |_: &mut _| AnimParseSnafu { path: file.template_path() };
    apply(patches, &mut anim_data_file, &mut project_names, errors).with_context(wrong_template)?;
    if file.config.debug.output_merged_json {
        anim_data_file.projects.open_all().with_context(wrong_template)?;
        file.write_debug_merged(&anim_data_file);
    }

    errors.extend(anim_data_file.check_names(&mut project_names).into_iter().map(Error::from));
    file.write(&anim_data_file.write(&project_names)?)
}

/// The edits of one thing are first gathered from all mods, as their indexes are those of the template.
///
/// # Errors
/// The template is wrong. The errors of the patches go to `errors`.
fn apply<'a>(
    patches: Vec<AnimDataPatch<'a>>,
    anim_data_file: &mut AnimDataFile<'a>,
    project_names: &mut Vec<Str<'a>>,
    errors: &mut Vec<Error>,
) -> AnimResult<()> {
    let mods: ModIds<'_> = patches.iter().map(|patch| (patch.priority, patch.id)).collect();
    let mut names = ListPatch::default();
    let mut headers = IndexMap::<usize, HeaderPatch<'_>, RandomState>::default();
    let mut orders = IndexMap::<usize, FileOrder<'_>, RandomState>::default();
    let mut clips = Edits::<ClipPatch<'_>>::default();
    let mut motions = Edits::<MotionPatch<'_>>::default();

    // The files of a folder come one after another.
    let mut last_opened = None;
    for AnimDataPatch { target, id, patch, .. } in patches {
        if let PatchKind::ProjectNames(patch) = patch {
            names.merge(patch);
            continue;
        }
        let project_at = match last_opened {
            Some((folder, at)) if folder == target => at,
            _ => anim_data_file.open(target)?,
        };
        last_opened = Some((target, project_at));
        let Some((_, project)) = anim_data_file.projects.opened.get_index_mut(project_at) else { continue };
        let missing =
            |name: &str| Error::MissingAnim { mod_id: id.to_owned(), target: target.to_owned(), name: name.to_owned() };

        match patch {
            PatchKind::ProjectNames(_) => {}
            PatchKind::AddHeader(header) => project.header = header,
            PatchKind::EditHeader(patch) => headers.entry(project_at).or_default().merge(patch),

            PatchKind::Order(order) => {
                orders.insert(project_at, order);
            }

            PatchKind::AddClip(clip) => project.new_clips.push(clip),
            // Something whole wins over the edits of the mods before it.
            PatchKind::PutClip { name_clip, clip } => {
                let at = project.find_clip(name_clip).or_else(|| project.find_same_clip(&clip));
                put(&mut project.clips, at, clip);
                at.and_then(|at| clips.shift_remove(&(project_at, at)));
            }
            PatchKind::EditClip { name_clip, patch } => match project.find_clip(name_clip) {
                Some(at) => clips.entry((project_at, at)).or_default().merge(patch),
                None => errors.push(missing(name_clip)),
            },

            PatchKind::AddMotion(motion) => project.new_motions.push(motion),
            PatchKind::PutMotion { clip_id, motion } => {
                let at = project.find_motion(clip_id);
                put(&mut project.motions, at, motion);
                at.and_then(|at| motions.shift_remove(&(project_at, at)));
            }
            PatchKind::EditMotion { clip_id, patch } => match project.find_motion(clip_id) {
                Some(at) => motions.entry((project_at, at)).or_default().merge(patch),
                None => errors.push(missing(clip_id)),
            },
        }
    }

    errors.extend(out_of_range("$header$", "$header$", names.apply(project_names), &mods));
    for (project, patch) in headers {
        if let Some((target, project)) = anim_data_file.projects.opened.get_index_mut(project) {
            errors.extend(out_of_range(target, "$header$", patch.apply(&mut project.header), &mods));
        }
    }
    for ((project, clip), patch) in clips {
        let Some((target, project)) = anim_data_file.projects.opened.get_index_mut(project) else { continue };
        let Some(clip) = project.clips.get_mut(clip) else { continue };
        errors.extend(out_of_range(target, &format!("{}~{}", clip.name, clip.clip_id), patch.apply(clip), &mods));
    }
    for ((project, motion), patch) in motions {
        let Some((target, project)) = anim_data_file.projects.opened.get_index_mut(project) else { continue };
        let Some(motion) = project.motions.get_mut(motion) else { continue };
        errors.extend(out_of_range(target, &motion.clip_id.clone(), patch.apply(motion), &mods));
    }
    // After the edits, which know their clip by its index. The template has its order.
    for (at, order) in orders {
        if anim_data_file.projects.is_new(at)
            && let Some((_, project)) = anim_data_file.projects.opened.get_index_mut(at)
        {
            order.sort(project);
        }
    }
    Ok(())
}

/// In place of the one at `at`, or at the end.
fn put<T>(list: &mut Vec<T>, at: Option<usize>, value: T) {
    match at.and_then(|at| list.get_mut(at)) {
        Some(old) => *old = value,
        None => list.push(value),
    }
}

fn parse_patch<'a>(patch: &'a OwnedAnimPatch, file: AnimFile<'_>) -> Result<AnimDataPatch<'a>, Error> {
    let OwnedAnimPatch { path, text, priority } = patch;
    let (priority, counts) = (*priority, file.counts());
    let parsed = parse_anim_data_path(path)?;

    let patch = match parsed.parser_type {
        ParserType::TxtProjectHeader => parse_names(text, priority).map(PatchKind::ProjectNames),

        // Without a mark, an indexed file is no edit, but a whole one with an id of its own. (e.g.
        // `TKDodgeRight~348.txt` of TK Dodge)
        ParserType::AnimHeader if !has_changes(text) => Header::parse(text, counts).map(PatchKind::AddHeader),
        ParserType::AnimHeader => HeaderPatch::parse(text, priority).map(PatchKind::EditHeader),

        ParserType::Order => Ok(PatchKind::Order(FileOrder::parse(text))),

        ParserType::AddAnim => Clip::parse(text, counts).map(PatchKind::AddClip),
        ParserType::IndexedAnim { name_clip } if !has_changes(text) => {
            Clip::parse(text, counts).map(|clip| match clip.clip_id.contains('$') {
                // Of a file without the id in its name (Pandora syntax). The id is made up, as that of its motion.
                true => PatchKind::AddClip(clip),
                false => PatchKind::PutClip { name_clip, clip },
            })
        }
        ParserType::IndexedAnim { name_clip } => {
            ClipPatch::parse(text, priority).map(|patch| PatchKind::EditClip { name_clip, patch })
        }

        ParserType::AddMotion => Motion::parse(text, counts).map(PatchKind::AddMotion),
        ParserType::IndexedMotion { index: clip_id } if !has_changes(text) => {
            Motion::parse(text, counts).map(|motion| PatchKind::PutMotion { clip_id, motion })
        }
        ParserType::IndexedMotion { index: clip_id } => {
            MotionPatch::parse(text, priority).map(|patch| PatchKind::EditMotion { clip_id, patch })
        }
    }
    .context(AnimParseSnafu { path })?;
    Ok(AnimDataPatch { target: parsed.target, id: parsed.id, priority, patch })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str =
        "1\nP.txt\n20\n1\n1\nB.hkx\n1\nJump\n42\n1\n0\n0\n2\na\nb\n\nRun\n7\n1\n0\n0\n0\n\n6\n42\n2\n1\n2 0 0 0\n0\n\n";

    fn merged(files: &[(usize, &str, &str)]) -> (String, Vec<Error>) {
        let config = Config::default();
        let file = AnimFile { key: ANIM_DATA_PATH, config: &config };
        let mut owned: Vec<_> = files
            .iter()
            .map(|(priority, path, text)| OwnedAnimPatch {
                path: format!("Nemesis_Engine/mod/m{priority}/animationdatasinglefile/{path}.txt").into(),
                text: (*text).to_owned(),
                priority: *priority,
            })
            .collect();
        let (patches, mut errors) = parse_patches(&mut owned, |patch| parse_patch(patch, file));
        let mut anim_data_file = AnimDataFile::parse(TEMPLATE).unwrap_or_else(|e| panic!("{e}"));
        let mut names = anim_data_file.project_names();
        apply(patches, &mut anim_data_file, &mut names, &mut errors).unwrap_or_else(|e| panic!("{e}"));
        errors.extend(anim_data_file.check_names(&mut names).into_iter().map(Error::from));
        (anim_data_file.write(&names).unwrap_or_else(|e| panic!("{e}")).replace("\r\n", "\n"), errors)
    }

    fn change(new: &str, old: &str) -> String {
        format!("<!-- MOD_CODE ~m~ OPEN -->\n{new}\n<!-- ORIGINAL -->\n{old}\n<!-- CLOSE -->")
    }

    #[test]
    fn no_patch_changes_nothing() {
        let (text, errors) = merged(&[]);
        assert_eq!(text, TEMPLATE);
        assert!(errors.is_empty(), "{errors:?}");
    }

    /// Each counts the triggers of the template, not those the other left.
    #[test]
    fn two_mods_edit_one_clip() {
        let first =
            format!("Jump\n42\n{}\n0\n0\n2\n<!-- MOD_CODE ~m~ OPEN -->\nnew\n<!-- CLOSE -->\na\nb", change("3", "1"));
        let second = format!("Jump\n42\n{}\n0\n0\n2\na\n{}", change("2", "1"), change("c", "b"));
        let (text, errors) = merged(&[(2, "P~1/Jump~42", &second), (1, "P~1/Jump~42", &first)]);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(text.contains("Jump\n42\n2\n0\n0\n3\nnew\na\nc\n\n"), "{text}");
    }

    #[test]
    fn a_whole_clip_wins_over_edits_before_it_only() {
        let edit = |speed| format!("Jump\n42\n{}\n0\n0\n2\na\nb", change(speed, "1"));
        let whole = "Jump\n42\n5\n4\n4\n0\n";
        let (text, _) = merged(&[(0, "P~1/Jump~42", &edit("9")), (1, "P~1/Jump~42", whole)]);
        assert!(text.contains("Jump\n42\n5\n4\n4\n0\n\n"), "{text}");
        let (text, _) = merged(&[(1, "P~1/Jump~42", &edit("9")), (0, "P~1/Jump~42", whole)]);
        assert!(text.contains("Jump\n42\n9\n4\n4\n0\n\n"), "{text}");
    }

    /// As Nemesis' own patch has it.
    #[test]
    fn a_new_project() {
        let names = "P.txt\n<!-- MOD_CODE ~m~ OPEN -->\nN.txt\n<!-- CLOSE -->\n";
        let (text, errors) = merged(&[
            (0, "$header$/$header$", names),
            (0, "N~1/$header$", "1\n1\nN.hkx\n0\n"),
            (0, "N~1/Fly~m$0", "Fly\nm$0\n1\n0\n0\n0\n"),
        ]);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(text.starts_with("2\nP.txt\nN.txt\n"), "{text}");
        assert!(text.ends_with("11\n1\n1\nN.hkx\n0\nFly\n1656\n1\n0\n0\n0\n\n"), "{text}");
    }

    /// As Pandora has it: `N` for `N~1`, `Fly` for `Fly~0`, and the number of lines before the header.
    #[test]
    fn a_new_project_of_pandora() {
        let names = "P.txt\n<!-- MOD_CODE ~m~ OPEN -->\nN.txt\n<!-- CLOSE -->\n";
        let (text, errors) = merged(&[
            (0, "$header$/$header$", names),
            (0, "N/$header$", "4\n1\n1\nN.hkx\n1\n"),
            (0, "N/$order$", "Run.txt\nFly.txt\n1.txt\n0.txt\n"),
            (0, "N/Fly", "Fly\n0\n1\n0\n0\n0\n"),
            (0, "N/Run", "Run\n1\n1\n0\n0\n0\n"),
            (0, "N/0", "0\n2\n0\n0\n"),
            (0, "N/1", "1\n3\n0\n0\n"),
        ]);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(text.starts_with("2\nP.txt\nN.txt\n"), "{text}");
        let clips = "18\n1\n1\nN.hkx\n1\nRun\n1\n1\n0\n0\n0\n\nFly\n0\n1\n0\n0\n0\n\n";
        assert!(text.ends_with(&format!("{clips}10\n1\n3\n0\n0\n\n0\n2\n0\n0\n\n")), "{text}");
    }

    #[test]
    fn a_clip_of_pandora_replaces_the_one_with_its_name_and_id() {
        let (text, errors) = merged(&[(0, "P/jump", "Jump\n42\n5\n4\n4\n0\n"), (0, "P/Run", "Run\n8\n5\n4\n4\n0\n")]);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(text.contains("Jump\n42\n5\n4\n4\n0\n\nRun\n7\n1\n0\n0\n0\n\nRun\n8\n5\n4\n4\n0\n\n"), "{text}");
    }

    /// The id is only in the file of the clip, not in its name.
    #[test]
    fn a_new_clip_of_pandora_has_the_id_of_its_motion() {
        let (text, errors) = merged(&[(0, "P/Fly", "Fly\nm$0\n1\n0\n0\n0\n"), (0, "P/m$0", "m$0\n3\n1\n3 0 0 0\n0\n")]);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(!text.contains("m$0"), "{text}");
        assert!(text.contains("Fly\n1656\n1\n0\n0\n0\n\n"), "{text}");
        assert!(text.contains("1656\n3\n1\n3 0 0 0\n0\n\n"), "{text}");
    }

    #[test]
    fn what_cannot_be_applied_is_told() {
        let edit = format!("Fly\n1\n{}\n0\n0\n0", change("9", "1"));
        let names = "P.txt\n<!-- MOD_CODE ~m~ OPEN -->\nN.txt\n<!-- CLOSE -->\n";
        let clip = "Fly\nm$0\n1\n0\n0\n0\n";
        let files = [(0, "P~1/Fly~1", edit.as_str()), (0, "$header$/$header$", names), (0, "Typo~1/Fly~m$0", clip)];
        let (text, errors) = merged(&files);
        assert_eq!(text, TEMPLATE);
        let errors: Vec<String> = errors.iter().map(ToString::to_string).collect();
        assert_eq!(errors.len(), 3, "{errors:?}");
        for (error, name) in errors.iter().zip(["Fly~1", "N~1", "Typo~1"]) {
            assert!(error.contains(name), "{error}");
        }
    }
}
