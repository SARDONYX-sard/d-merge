//! `animationsetdatasinglefile.txt`: which attacks an actor can do and which hkx are loaded, by what it
//! holds.
//!
//! ```text
//! 49                                  how many projects
//! ChickenProjectData\ChickenProject.txt
//! ..                                  their names
//! (each project, in that order)
//! 374                                 how many sets (no line at all: none)
//! _MTSolo.txt                         their names
//! ..
//! V3                                  an [`AnimSet`] ..
//! ..
//! ```

mod patch;

use fast_hash::{HashSet, RandomState};
use indexmap::IndexMap;
use serde::Serialize;

pub use self::patch::SetPatch;
use crate::{
    Counts, Projects, Result, Str,
    lines::{Lines, WriteLine as _, is_count, is_flag},
    opened::{State, read_all},
    packed::Packed,
    patch::{Entry, read_list, write_list},
};

/// See the module docs.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct AnimSetFile<'a> {
    /// By the folder of a project in a Nemesis patch: `DefaultMaleData~DefaultMale` for
    /// `DefaultMaleData\DefaultMale.txt`.
    pub projects: Projects<'a, AnimSets<'a>>,
}

/// The sets of a project by their names. e.g. `_MTSolo.txt`
pub type AnimSets<'a> = IndexMap<Str<'a>, AnimSet<'a>, RandomState>;

/// What goes with some weapons.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct AnimSet<'a> {
    /// Events that switch to this set.
    pub triggers: Vec<Str<'a>>,
    /// All must be met for this set.
    pub conditions: Vec<Condition<'a>>,
    pub attacks: Vec<Attack<'a>>,
    /// The hkx to load.
    pub anim_infos: Vec<AnimInfo>,
}

/// A variable of the behavior must be in `value_a..=value_b`.
///
/// - `iLeftHandType`, `iRightHandType`: 0 unarmed, 1 dagger, 2 sword, 3 axe, 4 mace, 5 two hand sword,
///   6 two hand axe, 7 bow, 8 staff, 9 magic, 10 shield, 11 torch, 12 crossbow
/// - `iWantMountedWeaponAnims`: 0 no, 1 on a horse, 2 on a dragon
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Condition<'a> {
    pub variable_name: Str<'a>,
    pub value_a: i32,
    pub value_b: i32,
}

/// An event that is an attack, and the clips it can play.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Attack<'a> {
    /// e.g. `attackStart_Attack1`
    pub attack_trigger: Str<'a>,
    /// How the combat AI of an NPC guesses how far this attack moves the actor before it hits.
    ///
    /// - `false`(0): as far as the root motion of the clip at its `hitFrame`,
    ///   e.g. a power attack that steps forward
    /// - `true`(1): the current movement speed * the time of `hitFrame`,
    ///   e.g. `attackStart`, `attackStartSprint`: attacks made while moving
    ///
    /// Only the first clip is looked at. It does not change how the attack is played.
    ///
    /// The name is ours. Found by reading the code of `TESV.exe` (LE); not checked in SE/AE.
    /// CommonLibSSE-NG has it as `SetEventData::unk10`.
    pub uses_movement_speed: bool,
    pub clip_names: Vec<Str<'a>>,
}

/// The path of a hkx. Each part is the CRC32 of its lowercase text.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct AnimInfo {
    /// e.g. of `meshes\actors\character\animations`
    pub hashed_path: u32,
    /// Without its extension.
    pub hashed_file_name: u32,
    /// Always [`Self::HKX`].
    pub ascii_extension: u32,
}

impl AnimInfo {
    /// `hkx\0`, not a CRC32.
    ///
    /// ```
    /// assert_eq!(skyrim_anim_data::anim_set::AnimInfo::HKX.to_le_bytes(), *b"hkx\0");
    /// ```
    pub const HKX: u32 = 7891816;
}

/// The first line of a set.
const VERSION: &str = "V3";

fn is_version(line: &str) -> bool {
    line.trim().eq_ignore_ascii_case(VERSION)
}

impl<'a> Entry<'a> for Condition<'a> {
    const FIELDS: &'static [&'static str] = &["variable_name", "value_a", "value_b"];

    fn starts_with(line: &str) -> bool {
        <Str<'_>>::starts_with(line)
    }

    fn read(lines: &mut Lines<'_, 'a>, _: Counts) -> Result<Self> {
        Ok(Self {
            variable_name: lines.next_if("variable_name: str", Self::starts_with)?.into(),
            value_a: lines.number("value_a: i32")?,
            value_b: lines.number("value_b: i32")?,
        })
    }

    fn write(&self, out: &mut String) {
        out.line(&self.variable_name);
        out.line(self.value_a);
        out.line(self.value_b);
    }

    fn take_field(&mut self, field: usize, from: Self) {
        match field {
            0 => self.variable_name = from.variable_name,
            1 => self.value_a = from.value_a,
            2 => self.value_b = from.value_b,
            _ => {}
        }
    }
}

impl Attack<'_> {
    /// Does an attack start here? A name, `0` or `1`, and the number of its clips: no list of clips has
    /// such lines.
    fn starts_at(lines: &[&str]) -> bool {
        matches!(lines, [name, flag, count, ..] if !is_count(name) && is_flag(flag) && is_count(count))
    }
}

impl<'a> Entry<'a> for Attack<'a> {
    /// The number of clips is not one of them, and the clips are a [`crate::patch::ListPatch`] of their own.
    const FIELDS: &'static [&'static str] = &["attack_trigger", "uses_movement_speed"];

    fn starts_with(line: &str) -> bool {
        <Str<'_>>::starts_with(line)
    }

    fn read(lines: &mut Lines<'_, 'a>, counts: Counts) -> Result<Self> {
        let attack_trigger = lines.next_if("attack_trigger: str", Self::starts_with)?.into();
        let uses_movement_speed = lines.flag("uses_movement_speed: 0 | 1")?;
        let clip_names = match counts {
            Counts::Exact => read_list(lines, "clip_names", counts)?,
            Counts::Ignored => {
                lines.number::<usize>("clip_names_len: usize")?;
                let mut names = Vec::new();
                while lines.peek().is_some_and(<Str<'_>>::starts_with) && !Self::starts_at(lines.rest()) {
                    names.push(lines.next("clip_name: str")?.into());
                }
                names
            }
        };
        Ok(Self { attack_trigger, uses_movement_speed, clip_names })
    }

    fn write(&self, out: &mut String) {
        out.line(&self.attack_trigger);
        out.line(u8::from(self.uses_movement_speed));
        write_list(out, &self.clip_names);
    }

    fn take_field(&mut self, field: usize, from: Self) {
        match field {
            0 => self.attack_trigger = from.attack_trigger,
            1 => self.uses_movement_speed = from.uses_movement_speed,
            _ => {}
        }
    }
}

/// `$crc32[<text>]$`: a mod lets the CRC32 be made from the text.
///
/// e.g. `$crc32[ground_bite]$` -> `ground_bite`
fn crc32_macro(line: &str) -> Option<&str> {
    const START: &str = "$crc32[";
    let (start, text) = line.trim().split_at_checked(START.len())?;
    if start.eq_ignore_ascii_case(START) { text.strip_suffix("]$") } else { None }
}

impl<'a> Entry<'a> for AnimInfo {
    const FIELDS: &'static [&'static str] = &["hashed_path", "hashed_file_name", "ascii_extension"];

    fn starts_with(line: &str) -> bool {
        line.trim().parse::<u32>().is_ok() || crc32_macro(line).is_some()
    }

    fn read(lines: &mut Lines<'_, 'a>, _: Counts) -> Result<Self> {
        let mut hash = |what: &str| match lines.peek().and_then(crc32_macro) {
            Some(text) => {
                lines.skip(1);
                Ok(skyrim_crc::calc_crc32_from_bytes(text.as_bytes()))
            }
            None => lines.number(format_args!("{what}: u32 | $crc32[<text>]$")),
        };
        Ok(Self {
            hashed_path: hash("hashed_path")?,
            hashed_file_name: hash("hashed_file_name")?,
            ascii_extension: hash("ascii_extension")?,
        })
    }

    fn write(&self, out: &mut String) {
        out.line(self.hashed_path);
        out.line(self.hashed_file_name);
        out.line(self.ascii_extension);
    }

    fn take_field(&mut self, field: usize, from: Self) {
        match field {
            0 => self.hashed_path = from.hashed_path,
            1 => self.hashed_file_name = from.hashed_file_name,
            2 => self.ascii_extension = from.ascii_extension,
            _ => {}
        }
    }
}

impl<'a> AnimSet<'a> {
    fn read(lines: &mut Lines<'_, 'a>) -> Result<Self> {
        lines.next_if("version: V3", is_version)?;
        Ok(Self {
            triggers: read_list(lines, "triggers", Counts::Exact)?,
            conditions: read_list(lines, "conditions", Counts::Exact)?,
            attacks: read_list(lines, "attacks", Counts::Exact)?,
            anim_infos: read_list(lines, "anim_infos", Counts::Exact)?,
        })
    }

    /// Reads a patch that is a whole set.
    ///
    /// # Errors
    /// It is not a set.
    pub fn parse(patch: &'a str) -> Result<Self> {
        let lines: Vec<&str> = patch.lines().filter(|line| !line.trim().is_empty()).collect();
        let mut lines = Lines::new(patch, &lines);
        let set = Self::read(&mut lines)?;
        lines.finish("too many anim_infos: there are more than their number says")?;
        Ok(set)
    }

    fn write(&self, out: &mut String) {
        out.line(VERSION);
        write_list(out, &self.triggers);
        write_list(out, &self.conditions);
        write_list(out, &self.attacks);
        write_list(out, &self.anim_infos);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, snafu::Snafu)]
pub enum WriteError {
    /// `{name}` is not the name of a project, which is `<folder>\<file>.txt`, e.g. `DefaultMaleData\DefaultMale.txt`.
    ProjectName { name: String },
}

/// `DefaultMaleData\DefaultMale.txt` -> `DefaultMaleData~DefaultMale`
fn project_key(name: &str) -> Option<String> {
    let (folder, file) = name.strip_suffix(".txt")?.split_once('\\')?;
    (!file.contains('\\')).then(|| format!("{folder}~{file}"))
}

/// `DefaultMaleData~DefaultMale` -> `DefaultMaleData\DefaultMale.txt`
fn project_name(key: &str) -> String {
    format!("{}.txt", key.replacen('~', "\\", 1))
}

impl<'a> crate::Project<'a> for AnimSets<'a> {
    fn read_text(text: &'a str) -> Result<Self> {
        read_all(text, "project", read_sets)
    }
}

/// The sets of a project. It can have none at all, not even their number.
fn read_sets<'a>(lines: &mut Lines<'_, 'a>) -> Result<AnimSets<'a>> {
    if !lines.peek().is_some_and(is_count) {
        return Ok(AnimSets::default());
    }
    let names: Vec<Str<'_>> = read_list(lines, "file_names", Counts::Exact)?;
    names.into_iter().map(|name| Ok((name, AnimSet::read(lines)?))).collect()
}

impl<'a> AnimSetFile<'a> {
    /// Reads the file.
    ///
    /// # Errors
    /// The text is not as the module docs say.
    pub fn parse(text: &'a str) -> Result<Self> {
        read_all(text, "project", |lines| {
            let count: usize = lines.number("project_names_len: usize")?;
            let mut keys = Vec::new();
            for _ in 0..count {
                let name = lines.next_if("project_name: <folder>\\<file>.txt", |name| project_key(name).is_some())?;
                keys.push(project_key(name).unwrap_or_default());
            }
            let projects = keys.into_iter().map(|key| Ok((key.into(), read_sets(lines)?)));
            Ok(Self { projects: projects.collect::<Result<_>>()? })
        })
    }

    /// Takes the template. No project of it is read yet.
    ///
    /// # Errors
    /// A name is not one of a project.
    pub fn from_packed(packed: &Packed<'a>) -> Result<Self, WriteError> {
        let with_key = |(name, text): &(&str, &'a str)| {
            let key = project_key(name).ok_or_else(|| WriteError::ProjectName { name: (*name).to_owned() })?;
            Ok((key.into(), *text))
        };
        let texts: Vec<_> = packed.projects.iter().map(with_key).collect::<Result<_, _>>()?;
        Ok(Self { projects: Projects::from_texts(texts) })
    }

    /// The names and texts for a [`Packed`].
    #[must_use]
    pub fn to_texts(&self) -> Vec<(Str<'a>, String)> {
        let texts = self.project_names().into_iter().zip(self.projects.opened.values()).map(|(name, sets)| {
            let mut text = String::new();
            write_sets(sets, &[], &mut text);
            (name, text)
        });
        texts.collect()
    }

    /// The names of the projects as the file lists them.
    #[must_use]
    pub fn project_names(&self) -> Vec<Str<'a>> {
        self.projects.keys().map(|key| project_name(key).into()).collect()
    }

    /// Writes the file.
    ///
    /// - `project_names`: [`Self::project_names`], which a mod may have changed. A project it adds
    ///   without any sets has none.
    /// - `set_names`: the names of the sets of a project (its folder), if mods changed them.
    ///
    /// # Errors
    /// A name is not one of a project.
    pub fn write<'n>(
        &self,
        project_names: &[Str<'_>],
        set_names: impl Fn(&str) -> Option<&'n [Str<'n>]>,
    ) -> Result<String, WriteError> {
        let mut out = String::new();
        write_list(&mut out, project_names);

        for name in project_names {
            let key = project_key(name).ok_or_else(|| WriteError::ProjectName { name: name.to_string() })?;
            match self.projects.get(&key) {
                Some(State::Opened(sets)) => write_sets(sets, set_names(&key).unwrap_or_default(), &mut out),
                Some(State::Text(text)) => out.push_str(text),
                None => {}
            }
        }
        Ok(out)
    }
}

/// Writes the sets in the order of `names`, and those it does not have after them. A name can be of no
/// set: the mod that added it does not have the file for it, and the game would read all wrong.
fn write_sets(sets: &AnimSets<'_>, names: &[Str<'_>], out: &mut String) {
    let mut seen: HashSet<&str> = HashSet::default();
    let names = names.iter().chain(sets.keys()).map(|name| &**name);
    let sets: Vec<_> = names.filter(|name| seen.insert(*name)).filter_map(|name| sets.get_key_value(name)).collect();
    if sets.is_empty() {
        return;
    }
    out.line(sets.len());
    for (name, _) in &sets {
        out.line(name);
    }
    for (_, set) in &sets {
        set.write(out);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;

    static VANILLA: LazyLock<String> = LazyLock::new(|| {
        std::fs::read_to_string(test_data::xml_template("meshes/animationsetdatasinglefile.txt")).unwrap()
    });

    #[test]
    fn the_file_of_the_game_stays_the_same() {
        let anim_set_file = AnimSetFile::parse(&VANILLA).unwrap_or_else(|e| panic!("{e}"));
        let written = anim_set_file.write(&anim_set_file.project_names(), |_| None).unwrap();
        // `==`: a difference would print all of both.
        assert!(written.lines().eq(VANILLA.lines()));
    }

    #[test]
    fn the_template_is_written_as_it_was_and_so_is_an_opened_project() {
        let texts = AnimSetFile::parse(&VANILLA).unwrap_or_else(|e| panic!("{e}")).to_texts();
        let bytes = Packed { projects: texts.iter().map(|(name, text)| (&**name, &**text)).collect() }.to_bytes();
        let bytes = bytes.unwrap();
        let mut anim_set_file = AnimSetFile::from_packed(&Packed::read(&bytes).unwrap()).unwrap();
        anim_set_file.projects.open("DefaultMaleData~DefaultMale").unwrap_or_else(|e| panic!("{e}"));

        let written = anim_set_file.write(&anim_set_file.project_names(), |_| None).unwrap();
        assert!(written.lines().eq(VANILLA.lines()));
        assert_eq!(anim_set_file.projects.opened.len(), 1);
    }

    /// All that tells an entry from the next list is seen from its lines, so the numbers are not needed.
    #[test]
    fn the_sets_of_the_game_are_read_without_the_numbers() {
        let anim_set_file = AnimSetFile::parse(&VANILLA).unwrap_or_else(|e| panic!("{e}"));
        for (name, set) in anim_set_file.projects.opened.values().flatten() {
            let mut text = String::new();
            set.write(&mut text);
            let lines: Vec<&str> = text.lines().skip(1).collect();
            let mut lines = Lines::new(&text, &lines);
            let read = AnimSet {
                triggers: read_list(&mut lines, "", Counts::Ignored).unwrap(),
                conditions: read_list(&mut lines, "", Counts::Ignored).unwrap(),
                attacks: read_list(&mut lines, "", Counts::Ignored).unwrap(),
                anim_infos: read_list(&mut lines, "", Counts::Ignored).unwrap(),
            };
            assert_eq!(read, *set, "{name}");
        }
    }

    #[test]
    fn the_names_of_a_project() {
        assert_eq!(project_key("DefaultMaleData\\DefaultMale.txt").as_deref(), Some("DefaultMaleData~DefaultMale"));
        assert_eq!(project_name("DefaultMaleData~DefaultMale"), "DefaultMaleData\\DefaultMale.txt");
        assert_eq!(project_key("A\\B\\C.txt"), None);
        assert_eq!(project_key("A\\B"), None);
    }

    #[test]
    fn sets_are_written_once_and_by_the_list() {
        let sets: AnimSets<'_> = ["a", "b", "new"].map(|name| (name.into(), AnimSet::default())).into_iter().collect();
        let anim_set_file = AnimSetFile { projects: std::iter::once(("D~P".into(), sets)).collect() };
        let names: [Str<'_>; 4] = ["a".into(), "new".into(), "of no set".into(), "a".into()];
        let written =
            anim_set_file.write(&anim_set_file.project_names(), |key| (key == "D~P").then_some(&names[..])).unwrap();
        let written = AnimSetFile::parse(&written).unwrap_or_else(|e| panic!("{e}"));
        assert!(written.projects.opened["D~P"].keys().eq(["a", "new", "b"]));
    }

    #[test]
    fn a_project_without_sets_has_no_number() {
        let anim_set_file = AnimSetFile::default();
        assert_eq!(anim_set_file.write(&["D\\P.txt".into()], |_| None).unwrap(), "1\r\nD\\P.txt\r\n");
        assert!(anim_set_file.write(&["P".into()], |_| None).is_err());
    }

    #[test]
    fn a_crc32_from_text() {
        assert_eq!(crc32_macro("$crc32[some/path\\path]$"), Some("some/path\\path"));
        assert_eq!(crc32_macro("$crc32[some"), None);
        let lines = ["$CRC32[meshes\\actors\\dragon\\animations]$", "$crc32[ground_bite]$", "7891816"];
        let text = lines.join("\n");
        let lines: Vec<&str> = text.lines().collect();
        let info = AnimInfo::read(&mut Lines::new(&text, &lines), Counts::Exact).unwrap();
        assert_eq!(
            info,
            AnimInfo { hashed_path: 3692944883, hashed_file_name: 3191128947, ascii_extension: AnimInfo::HKX }
        );
    }
}
