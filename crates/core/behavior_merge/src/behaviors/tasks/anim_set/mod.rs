//! `animationsetdatasinglefile.txt` patch handling.

pub(crate) mod path_parser;

// The patch types are shared with `fnis_patch_gen`.
pub(crate) use behavior_merge_types::anim_set::{AnimSetPatch, PatchKind};
use fast_hash::{HashMap, RandomState};
use indexmap::IndexMap;
use skyrim_anim_data::{
    Result as AnimResult, Str,
    anim_set::{AnimSet, AnimSetFile, SetPatch},
    find,
    patch::{ListPatch, has_changes, parse_names},
};
use snafu::ResultExt as _;

use self::path_parser::{ParserType, parse_anim_set_path};
use super::anim::{AnimFile, ModIds, OwnedAnimPatch, out_of_range, parse_patches};
use crate::{
    Config,
    config::CollectedPatches,
    errors::{AnimParseSnafu, Error},
};

const ANIM_SET_PATH: &str = "meshes/animationsetdatasinglefile.bin";

/// Applies the patches of `animationsetdatasinglefile.txt`, and writes it.
///
/// # Errors
/// Returns all errors. What has none is applied.
pub(crate) fn apply_anim_set_patches(
    mut owned_patches: Vec<OwnedAnimPatch>,
    config: &Config,
    fnis_patches: Vec<AnimSetPatch<'_>>,
) -> Vec<Error> {
    let file = AnimFile { key: ANIM_SET_PATH, config };

    let (mut patches, mut errors) = parse_patches(&mut owned_patches, parse_patch);
    patches.retain(|patch| !file.is_hidden(patch.id, patch.target, patch.patch.file_name()));
    patches.extend(fnis_patches);
    patches.sort_by_key(|patch| patch.priority);

    if let Some(inspect) = &config.patch_inspector {
        inspect(CollectedPatches::AnimSet { target: ANIM_SET_PATH, patches: &patches });
        return errors;
    }
    file.write_debug_patches(&patches);

    if let Err(error) = merge(patches, file, &mut errors) {
        errors.push(error);
    }
    errors
}

/// `patches`: the lowest priority first.
fn merge(patches: Vec<AnimSetPatch<'_>>, file: AnimFile<'_>, errors: &mut Vec<Error>) -> Result<(), Error> {
    let template = file.read_template()?;
    let mut anim_set_file = AnimSetFile::from_packed(&file.unpack(&template)?)?;

    let wrong_template = |_: &mut _| AnimParseSnafu { path: file.template_path() };
    let lists = apply(patches, &mut anim_set_file, errors).with_context(wrong_template)?;
    if file.config.debug.output_merged_json {
        anim_set_file.projects.open_all().with_context(wrong_template)?;
        file.write_debug_merged(&anim_set_file);
    }
    file.write(&lists.write(&anim_set_file)?)
}

/// The lists of the file, in the order that the mods want.
struct Lists<'a> {
    projects: Vec<Str<'a>>,
    /// The names of the sets of a project, for those that a mod changes.
    sets: HashMap<Str<'a>, Vec<Str<'a>>>,
}

impl Lists<'_> {
    fn write(&self, anim_set_file: &AnimSetFile<'_>) -> Result<String, Error> {
        Ok(anim_set_file.write(&self.projects, |project| self.sets.get(project).map(Vec::as_slice))?)
    }
}

/// The edits of one thing are first gathered from all mods, as their indexes are those of the template.
///
/// # Errors
/// The template is wrong. The errors of the patches go to `errors`.
fn apply<'a>(
    patches: Vec<AnimSetPatch<'a>>,
    anim_set_file: &mut AnimSetFile<'a>,
    errors: &mut Vec<Error>,
) -> AnimResult<Lists<'a>> {
    let mods: ModIds<'_> = patches.iter().map(|patch| (patch.priority, patch.id)).collect();
    let mut lists = Lists { projects: anim_set_file.project_names(), sets: HashMap::default() };
    let mut project_names = ListPatch::default();
    // By the index of the project. The names: before any set is added.
    let mut set_names = IndexMap::<usize, (Vec<Str<'_>>, ListPatch<_>), RandomState>::default();
    // And by that of the set.
    let mut edits = IndexMap::<(usize, usize), SetPatch<'_>, RandomState>::default();

    for AnimSetPatch { target, patch, .. } in &patches {
        if let PatchKind::SetNames(patch) = patch {
            let project = anim_set_file.projects.open(*target)?;
            let sets =
                || anim_set_file.projects.opened.get_index(project).map(|(_, sets)| sets.keys().cloned().collect());
            let (_, names) =
                set_names.entry(project).or_insert_with(|| (sets().unwrap_or_default(), Default::default()));
            names.merge(patch.clone());
        }
    }

    for AnimSetPatch { target, id, patch, .. } in patches {
        if let PatchKind::ProjectNames(patch) = patch {
            project_names.merge(patch);
            continue;
        }
        let project = anim_set_file.projects.open(target)?;
        let Some((_, sets)) = anim_set_file.projects.opened.get_index_mut(project) else { continue };
        match patch {
            PatchKind::ProjectNames(_) | PatchKind::SetNames(_) => {}
            PatchKind::AddSet { file_name, set, replaces } => match find(sets, &file_name) {
                Some(at) if replaces => {
                    // It wins over the edits of the mods before it.
                    edits.shift_remove(&(project, at));
                    if let Some((_, old)) = sets.get_index_mut(at) {
                        *old = set;
                    }
                }
                Some(_) => {}
                None => {
                    sets.insert(file_name, set);
                }
            },
            PatchKind::EditSet { file_name, patch } => match find(sets, file_name) {
                Some(at) => edits.entry((project, at)).or_default().merge(patch),
                None => errors.push(Error::MissingAnim {
                    mod_id: id.to_owned(),
                    target: target.to_owned(),
                    name: file_name.to_owned(),
                }),
            },
        }
    }

    errors.extend(out_of_range("$header$", "$header$", project_names.apply(&mut lists.projects), &mods));
    for (project, (mut names, patch)) in set_names {
        let Some((target, _)) = anim_set_file.projects.opened.get_index(project) else { continue };
        errors.extend(out_of_range(target, "$header$", patch.apply(&mut names), &mods));
        lists.sets.insert(target.clone(), names);
    }
    for ((project, set), patch) in edits {
        let Some((target, sets)) = anim_set_file.projects.opened.get_index_mut(project) else { continue };
        let Some((name, set)) = sets.get_index_mut(set) else { continue };
        errors.extend(out_of_range(target, name, patch.apply(set), &mods));
    }
    Ok(lists)
}

fn parse_patch(patch: &OwnedAnimPatch) -> Result<AnimSetPatch<'_>, Error> {
    let OwnedAnimPatch { path, text, priority } = patch;
    let priority = *priority;
    let parsed = parse_anim_set_path(path)?;

    let patch = match parsed.parser_type {
        ParserType::TxtProjectHeader => parse_names(text, priority).map(PatchKind::ProjectNames),
        ParserType::SubTxtHeader => parse_names(text, priority).map(PatchKind::SetNames),
        ParserType::AddAnimSet(file_name) => {
            AnimSet::parse(text).map(|set| PatchKind::AddSet { file_name: file_name.into(), set, replaces: true })
        }
        ParserType::EditAnimSet(file_name) if !has_changes(text) => {
            AnimSet::parse(text).map(|set| PatchKind::AddSet { file_name: file_name.into(), set, replaces: false })
        }
        ParserType::EditAnimSet(file_name) => {
            SetPatch::parse(text, priority).map(|patch| PatchKind::EditSet { file_name, patch })
        }
    }
    .context(AnimParseSnafu { path })?;
    Ok(AnimSetPatch { target: parsed.target, id: parsed.id, priority, patch })
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = "1\nD\\P.txt\n2\nA.txt\nB.txt\nV3\n0\n0\n1\nattackStart\n0\n1\nA1\n0\nV3\n0\n0\n0\n0\n";
    const SET_A: &str = "V3\n0\n0\n1\nattackStart\n0\n1\nA1\n";

    fn merged(files: &[(usize, &str, &str)]) -> (String, Vec<Error>) {
        let mut owned: Vec<_> = files
            .iter()
            .map(|(priority, path, text)| OwnedAnimPatch {
                path: format!("Nemesis_Engine/mod/m{priority}/animationsetdatasinglefile/{path}.txt").into(),
                text: (*text).to_owned(),
                priority: *priority,
            })
            .collect();
        let (patches, mut errors) = parse_patches(&mut owned, parse_patch);
        let mut anim_set_file = AnimSetFile::parse(TEMPLATE).unwrap_or_else(|e| panic!("{e}"));
        let lists = apply(patches, &mut anim_set_file, &mut errors).unwrap_or_else(|e| panic!("{e}"));
        let text = lists.write(&anim_set_file).unwrap_or_else(|e| panic!("{e}"));
        (text.replace("\r\n", "\n"), errors)
    }

    fn add(new: &str) -> String {
        format!("<!-- MOD_CODE ~m~ OPEN -->\n{new}\n<!-- CLOSE -->\n")
    }

    #[test]
    fn no_patch_changes_nothing() {
        let (text, errors) = merged(&[]);
        assert_eq!(text, TEMPLATE);
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn additions_of_two_mods_are_in_the_order_of_their_priorities() {
        let info = |path: &str| format!("{SET_A}0\n{}", add(&format!("{path}\n1\n7891816")));
        let attack = format!("{SET_A}{}0\n", add("attackStartDW\n0\n1\nDW"));
        let files = [(1, "D~P/A", info("11")), (2, "D~P/A", attack), (0, "D~P/A", info("10"))];
        let (text, errors) = merged(&files.each_ref().map(|(priority, path, text)| (*priority, *path, text.as_str())));
        assert!(errors.is_empty(), "{errors:?}");
        let set = "2\nattackStart\n0\n1\nA1\nattackStartDW\n0\n1\nDW\n2\n10\n1\n7891816\n11\n1\n7891816\n";
        assert!(text.contains(set), "{text}");
    }

    /// The list has its place, as `tkuc` wants it. A set that no list has is at the end.
    #[test]
    fn new_sets() {
        let empty = "V3\n0\n0\n0\n0\n";
        let header = format!("2\nA.txt\n{}B.txt\n", add("New.txt"));
        let files =
            [(0, "D~P/m$New", empty), (0, "D~P/$header$", &header), (0, "D~P/Plain", empty), (0, "D~P/A", empty)];
        let (text, errors) = merged(&files);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(text.starts_with("1\nD\\P.txt\n4\nA.txt\nNew.txt\nB.txt\nPlain.txt\nV3\n0\n0\n1\n"), "{text}");
    }

    /// As `Horsepower` has it.
    #[test]
    fn the_case_of_a_file_name_does_not_matter() {
        let (text, errors) = merged(&[(0, "d~p/a", &format!("{SET_A}{}0\n", add("A2")))]);
        assert!(errors.is_empty(), "{errors:?}");
        assert!(text.contains("attackStart\n0\n2\nA1\nA2\n0\n"), "{text}");
    }

    #[test]
    fn an_edit_of_no_set_is_told() {
        let (text, errors) = merged(&[(0, "D~P/C", &format!("{SET_A}{}0\n", add("A2")))]);
        assert_eq!(text, TEMPLATE);
        assert!(matches!(errors.as_slice(), [Error::MissingAnim { name, .. }] if name == "C.txt"), "{errors:?}");
    }
}
