//! `animationdatasinglefile.txt`: the clips of each project, and how they move.
//!
//! ```text
//! 429                                 how many projects
//! ChickenProject.txt                  their names
//! ..
//! (each project, in that order)
//! 93                                  how many lines follow, up to the movements
//! 1                                   always 1
//! 3                                   how many files the project has
//! Behaviors\ChickenBehavior.hkx
//! ..
//! 1                                   does it have movements?
//! TurnRight                           a [`Clip`] ..
//! 18
//! ..
//!                                     .. and an empty line after each
//! 50                                  how many lines the movements have
//! 18                                  a [`Motion`] ..
//! ..
//!                                     .. and an empty line after each
//! ```

mod order;
mod patch;

use std::borrow::Cow;

use fast_hash::{HashMap, HashSet};
use serde::Serialize;

pub use self::{
    order::{FileOrder, OrderDifference},
    patch::{ClipPatch, HeaderPatch, MotionPatch},
};
use crate::{
    Counts, Projects, Result, Str,
    lines::{Lines, WriteLine as _},
    opened::{State, read_all},
    packed::Packed,
    patch::{Entry, read_list, write_list},
};

/// See the module docs.
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
#[serde(transparent)]
pub struct AnimDataFile<'a> {
    /// By the folder of a project in a Nemesis patch: `DefaultMale~1` for the first project that is
    /// named `DefaultMale.txt`, `DefaultMale~2` for the next one.
    pub projects: Projects<'a, Project<'a>>,
}

#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct Project<'a> {
    pub header: Header<'a>,
    /// Clips whose id is given when the file is written. They come before the others.
    pub new_clips: Vec<Clip<'a>>,
    pub clips: Vec<Clip<'a>>,
    /// The movements of [`Self::new_clips`], with the same made up ids.
    pub new_motions: Vec<Motion<'a>>,
    pub motions: Vec<Motion<'a>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Header<'a> {
    /// Unknown. It is 1 in every project.
    pub lead_int: i32,
    /// The files of the project. e.g. `Behaviors\ChickenBehavior.hkx`
    pub project_assets: Vec<Str<'a>>,
}

impl Default for Header<'_> {
    fn default() -> Self {
        Self { lead_int: 1, project_assets: Vec::new() }
    }
}

/// How a clip is played. Numbers stay as they are written.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Clip<'a> {
    pub name: Str<'a>,
    /// Links it to its [`Motion`]. Of a new clip it is a made up name, e.g. `slide$0`.
    pub clip_id: Str<'a>,
    /// f32
    pub play_back_speed: Str<'a>,
    /// f32
    pub crop_start_local_time: Str<'a>,
    /// f32
    pub crop_end_local_time: Str<'a>,
    /// `<event>:<time: f32>`, e.g. `arrowRelease:0.133333`
    pub trigger_names: Vec<Str<'a>>,
}

/// How a clip moves the actor.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Motion<'a> {
    pub clip_id: Str<'a>,
    /// Seconds, f32.
    pub duration: Str<'a>,
    /// `<x> <y> <z>` at a time.
    pub translations: Vec<Key<'a>>,
    /// `<x> <y> <z> <w>`, a quaternion, at a time.
    pub rotations: Vec<Key<'a>>,
}

/// What is so at a time.
///
/// The text is numbers in the files of the game. Animation Motion Revolution (AMR) writes its
/// annotations there too: `0.3 animmotion 0.0 0.0 0.0`. So nothing is said about it here.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
pub struct Key<'a> {
    /// Seconds, f32.
    pub time: Str<'a>,
    pub text: Str<'a>,
}

impl<'a> Entry<'a> for Key<'a> {
    fn starts_with(line: &str) -> bool {
        line.trim().split_once(char::is_whitespace).is_some_and(|(time, _)| time.parse::<f32>().is_ok())
    }

    fn read(lines: &mut Lines<'_, 'a>, _: Counts) -> Result<Self> {
        let line = lines.next_if("<time: f32> <text: str>", Self::starts_with)?.trim();
        let (time, text) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        Ok(Self { time: time.into(), text: text.trim_start().into() })
    }

    fn write(&self, out: &mut String) {
        out.line(format_args!("{} {}", self.time, self.text));
    }
}

impl<'a> Clip<'a> {
    /// The names of the lines before the triggers.
    const LINES: [&'static str; 5] =
        ["name", "clip_id", "play_back_speed", "crop_start_local_time", "crop_end_local_time"];

    fn read(lines: &mut Lines<'_, 'a>, counts: Counts) -> Result<Self> {
        Ok(Self {
            name: lines.next("name: str")?.into(),
            clip_id: lines.next("clip_id: str")?.into(),
            play_back_speed: lines.f32_text("play_back_speed: f32")?.into(),
            crop_start_local_time: lines.f32_text("crop_start_local_time: f32")?.into(),
            crop_end_local_time: lines.f32_text("crop_end_local_time: f32")?.into(),
            trigger_names: read_list(lines, "trigger_names", counts)?,
        })
    }

    /// Reads a patch that is a whole clip.
    ///
    /// # Errors
    /// It is not a clip.
    pub fn parse(patch: &'a str, counts: Counts) -> Result<Self> {
        read_whole(patch, counts, "trigger_names", |lines| Self::read(lines, counts))
    }

    /// Is it the clip of `<name>~<clip_id>`, as the file name of a patch has it? (Windows does not tell
    /// the case of file names apart.)
    fn is(&self, name_and_id: &str) -> bool {
        name_and_id
            .rsplit_once('~')
            .is_some_and(|(name, id)| self.clip_id == id && name.eq_ignore_ascii_case(&self.name))
    }

    /// `id`: in place of its own.
    fn write(&self, id: Option<u16>, out: &mut String) {
        out.line(&self.name);
        write_id(id, &self.clip_id, out);
        out.line(&self.play_back_speed);
        out.line(&self.crop_start_local_time);
        out.line(&self.crop_end_local_time);
        write_list(out, &self.trigger_names);
        out.line("");
    }

    /// The lines [`Self::write`] writes.
    const fn line_count(&self) -> usize {
        self.trigger_names.len().saturating_add(7)
    }
}

impl<'a> Motion<'a> {
    /// The names of the lines before the keys.
    const LINES: [&'static str; 2] = ["clip_id", "duration"];

    fn read(lines: &mut Lines<'_, 'a>, counts: Counts) -> Result<Self> {
        Ok(Self {
            clip_id: lines.next("clip_id: str")?.into(),
            duration: lines.f32_text("duration: f32")?.into(),
            translations: read_list(lines, "translations", counts)?,
            rotations: read_list(lines, "rotations", counts)?,
        })
    }

    /// Reads a patch that is a whole movement.
    ///
    /// # Errors
    /// It is not a movement.
    pub fn parse(patch: &'a str, counts: Counts) -> Result<Self> {
        read_whole(patch, counts, "rotations", |lines| Self::read(lines, counts))
    }

    /// `id`: in place of its own.
    fn write(&self, id: Option<u16>, out: &mut String) {
        write_id(id, &self.clip_id, out);
        out.line(&self.duration);
        write_list(out, &self.translations);
        write_list(out, &self.rotations);
        out.line("");
    }

    /// The lines [`Self::write`] writes.
    const fn line_count(&self) -> usize {
        self.translations.len().saturating_add(self.rotations.len()).saturating_add(5)
    }
}

fn write_id(id: Option<u16>, own: &str, out: &mut String) {
    match id {
        Some(id) => out.line(id),
        None => out.line(own),
    }
}

/// Reads a patch that is a whole entry of the file. `last`: the list it ends with.
fn read_whole<'a, T>(
    patch: &'a str,
    counts: Counts,
    last: &str,
    read: impl FnOnce(&mut Lines<'_, 'a>) -> Result<T>,
) -> Result<T> {
    let lines: Vec<&str> = patch.lines().skip_while(|line| line.trim().is_empty()).collect();
    let mut lines = Lines::new(patch, &lines);
    let entry = read(&mut lines)?;
    if counts == Counts::Exact {
        lines.finish(format_args!("too many {last}: there are more than their number says"))?;
    }
    Ok(entry)
}

impl<'a> crate::Project<'a> for Project<'a> {
    fn read_text(text: &'a str) -> Result<Self> {
        read_all(text, "project", Self::read)
    }
}

impl<'a> Project<'a> {
    fn read(lines: &mut Lines<'_, 'a>) -> Result<Self> {
        let line_count: usize = lines.number("anim_line_len: usize")?;
        let end = lines.position().saturating_add(line_count);
        let header = Header {
            lead_int: lines.number("lead_int: i32")?,
            project_assets: read_list(lines, "project_assets", Counts::Exact)?,
        };
        let has_motions = lines.flag("has_motion_data: 1 | 0")?;

        let mut project = Self { header, ..Self::default() };
        while lines.position() < end {
            project.clips.push(Clip::read(lines, Counts::Exact)?);
            lines.next_if("an empty line", str::is_empty)?;
        }
        if has_motions {
            let line_count: usize = lines.number("motion_line_len: usize")?;
            let end = lines.position().saturating_add(line_count);
            while lines.position() < end {
                project.motions.push(Motion::read(lines, Counts::Exact)?);
                lines.next_if("an empty line", str::is_empty)?;
            }
        }
        Ok(project)
    }

    /// The index in `clips`. `name_and_id`: e.g. `Jump~42`
    #[must_use]
    pub fn find_clip(&self, name_and_id: &str) -> Option<usize> {
        self.clips.iter().position(|clip| clip.is(name_and_id))
    }

    /// The index in `clips` of the clip with the same name and id.
    #[must_use]
    pub fn find_same_clip(&self, clip: &Clip<'_>) -> Option<usize> {
        self.clips.iter().position(|own| own.clip_id == clip.clip_id && own.name.eq_ignore_ascii_case(&clip.name))
    }

    /// The index in `motions`.
    #[must_use]
    pub fn find_motion(&self, clip_id: &str) -> Option<usize> {
        self.motions.iter().position(|motion| motion.clip_id == clip_id)
    }

    fn write<'s>(&'s self, ids: &mut ClipIds<'s>, out: &mut String) -> Result<(), WriteError> {
        let clip_lines = self.new_clips.iter().chain(&self.clips).map(Clip::line_count).sum::<usize>();
        let motion_lines = self.new_motions.iter().chain(&self.motions).map(Motion::line_count).sum::<usize>();
        let has_motions = !(self.new_motions.is_empty() && self.motions.is_empty());

        let Header { lead_int, project_assets } = &self.header;
        out.line(project_assets.len().saturating_add(3).saturating_add(clip_lines));
        out.line(lead_int);
        write_list(out, project_assets);
        out.line(u8::from(has_motions));

        ids.given.clear();
        for clip in &self.new_clips {
            clip.write(Some(ids.of(&clip.clip_id)?), out);
        }
        for clip in &self.clips {
            clip.write(None, out);
        }
        if has_motions {
            out.line(motion_lines);
        }
        for motion in &self.new_motions {
            motion.write(Some(ids.of(&motion.clip_id)?), out);
        }
        for motion in &self.motions {
            motion.write(None, out);
        }
        Ok(())
    }
}

/// Gives new clips their ids.
struct ClipIds<'s> {
    last: u16,
    /// Ids that are not to be given: a mod wrote them into its clips.
    used: HashSet<u16>,
    /// By the made up ones, of this project.
    given: HashMap<&'s str, u16>,
}

impl<'s> ClipIds<'s> {
    /// The highest id in the file of Skyrim SE.
    const VANILLA_MAX: u16 = 1655;
    /// The game reads an i16.
    const MAX: u16 = 32767;

    /// A project that is not opened is one of the game: its ids are up to [`Self::VANILLA_MAX`].
    fn new(anim_data_file: &'s AnimDataFile<'_>) -> Self {
        let clips = anim_data_file.projects.opened.values().flat_map(|project| &project.clips);
        let ids = clips.filter_map(|clip| clip.clip_id.parse::<u16>().ok());
        Self {
            last: Self::VANILLA_MAX,
            used: ids.filter(|id| *id > Self::VANILLA_MAX).collect(),
            given: HashMap::default(),
        }
    }

    /// The id of a clip or its movement. Clips of one name in one project share one, and its movement.
    /// (e.g. `1HM_Equip_Attack~skice$0` and `1HM_Dual_Equip_Attack~skice$0`; the game's own do that too.)
    fn of(&mut self, name: &'s str) -> Result<u16, WriteError> {
        if let Some(id) = self.given.get(name) {
            return Ok(*id);
        }
        let id = (self.last..=Self::MAX).skip(1).find(|id| !self.used.contains(id)).ok_or(WriteError::NoMoreClipIds)?;
        self.last = id;
        self.given.insert(name, id);
        Ok(id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, snafu::Snafu)]
pub enum WriteError {
    /// The mods add too many clips: the game can have ids up to 32767 only.
    NoMoreClipIds,

    /// `{name}` is in the list of projects, but there is no data for it.
    MissingProject { name: String },

    /// There is data for the project `{name}`, but it is not in the list of projects.
    UnlistedProject { name: String },
}

/// The folder of the project in a Nemesis patch. `counts`: how many had each name so far.
///
/// e.g. `DefaultMale.txt` -> `DefaultMale~1`
fn project_key<'n>(name: &'n str, counts: &mut HashMap<&'n str, usize>) -> String {
    let name = name.strip_suffix(".txt").unwrap_or(name);
    let count = counts.entry(name).or_default();
    *count = count.saturating_add(1);
    format!("{name}~{count}")
}

/// Is this the name of a movement's file, which is the id of its clip? All others are of clips.
///
/// e.g. `50`, but not `TurnRight` or `TurnRight~50`
#[must_use]
#[inline]
pub const fn is_clip_id(stem: &str) -> bool {
    let mut rest = stem.as_bytes();
    while let [b'0'..=b'9', after @ ..] = rest {
        rest = after;
    }
    rest.is_empty() && !stem.is_empty()
}

impl<'a> AnimDataFile<'a> {
    /// Opens the project of a mod's folder. See [`Projects::open`].
    ///
    /// Pandora syntax, not in Nemesis: the number of the first of a name can be left out, `DefaultMale` is
    /// `DefaultMale~1`.
    ///
    /// # Errors
    /// The text of the template is wrong.
    pub fn open(&mut self, folder: &'a str) -> Result<usize> {
        self.projects.open(match folder.contains('~') {
            true => Cow::Borrowed(folder),
            false => Cow::Owned(format!("{folder}~1")),
        })
    }

    /// Reads the file.
    ///
    /// # Errors
    /// The text is not as the module docs say.
    pub fn parse(text: &'a str) -> Result<Self> {
        read_all(text, "project", |lines| {
            let names: Vec<Str<'_>> = read_list(lines, "project_names", Counts::Exact)?;
            let mut counts = HashMap::default();
            let projects = names.iter().map(|name| Ok((project_key(name, &mut counts).into(), Project::read(lines)?)));
            Ok(Self { projects: projects.collect::<Result<_>>()? })
        })
    }

    /// Takes the template. No project of it is read yet.
    #[must_use]
    pub fn from_packed(packed: &Packed<'a>) -> Self {
        let mut counts = HashMap::default();
        let texts = packed.projects.iter().map(|(name, text)| (project_key(name, &mut counts).into(), *text));
        Self { projects: Projects::from_texts(texts) }
    }

    /// The names and texts for a [`Packed`].
    ///
    /// # Errors
    /// There are too many new clips.
    pub fn to_texts(&self) -> Result<Vec<(Str<'a>, String)>, WriteError> {
        let mut ids = ClipIds::new(self);
        let texts = self.project_names().into_iter().zip(self.projects.opened.values()).map(|(name, project)| {
            let mut text = String::new();
            project.write(&mut ids, &mut text)?;
            Ok((name, text))
        });
        texts.collect()
    }

    /// The names of the projects as the file lists them. e.g. `DefaultMale.txt`
    #[must_use]
    pub fn project_names(&self) -> Vec<Str<'a>> {
        let name =
            |key: &Str<'a>| key.rsplit_once('~').map_or_else(|| key.clone(), |(name, _)| format!("{name}.txt").into());
        self.projects.keys().map(name).collect()
    }

    /// Takes the names without a project out, as the game would read all after them wrong. Tells these,
    /// and the projects without a name: they are not written.
    pub fn check_names(&self, names: &mut Vec<Str<'_>>) -> Vec<WriteError> {
        let mut counts = HashMap::default();
        let keys: Vec<String> = names.iter().map(|name| project_key(name, &mut counts)).collect();
        let has_project = |key: &&String| self.projects.get(key).is_some();

        let missing = keys.iter().filter(|key| !has_project(key));
        let mut errors: Vec<_> = missing.map(|key| WriteError::MissingProject { name: key.clone() }).collect();
        let mut key = keys.iter();
        names.retain(|_| key.next().is_some_and(|key| has_project(&key)));

        let listed: HashSet<&str> = keys.iter().map(String::as_str).collect();
        let unlisted = self.projects.keys().filter(|key| !listed.contains(&***key));
        errors.extend(unlisted.map(|key| WriteError::UnlistedProject { name: key.to_string() }));
        errors
    }

    /// Writes the file. `names`: [`Self::project_names`], which a mod may have changed.
    ///
    /// # Errors
    /// A name has no project, or there are too many new clips.
    pub fn write(&self, names: &[Str<'_>]) -> Result<String, WriteError> {
        let mut out = String::new();
        write_list(&mut out, names);

        let mut ids = ClipIds::new(self);
        let mut counts = HashMap::default();
        for name in names {
            let key = project_key(name, &mut counts);
            match self.projects.get(&key) {
                Some(State::Opened(project)) => project.write(&mut ids, &mut out)?,
                Some(State::Text(text)) => out.push_str(text),
                None => return Err(WriteError::MissingProject { name: key }),
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::LazyLock;

    use super::*;

    static VANILLA: LazyLock<String> = LazyLock::new(|| {
        std::fs::read_to_string(test_data::xml_template("meshes/animationdatasinglefile.txt")).unwrap()
    });

    #[test]
    fn the_file_of_the_game_stays_the_same() {
        let anim_data_file = AnimDataFile::parse(&VANILLA).unwrap_or_else(|e| panic!("{e}"));
        let written = anim_data_file.write(&anim_data_file.project_names()).unwrap();
        // `==`: a difference would print all of both.
        assert!(written.lines().eq(VANILLA.lines()));

        let ids = anim_data_file
            .projects
            .opened
            .values()
            .flat_map(|project| &project.clips)
            .map(|clip| clip.clip_id.parse::<u16>());
        assert_eq!(ids.map(Result::unwrap).max(), Some(ClipIds::VANILLA_MAX));
    }

    #[test]
    fn the_template_is_written_as_it_was_and_so_is_an_opened_project() {
        let texts = AnimDataFile::parse(&VANILLA).unwrap_or_else(|e| panic!("{e}")).to_texts().unwrap();
        let bytes = Packed { projects: texts.iter().map(|(name, text)| (&**name, &**text)).collect() }.to_bytes();
        let bytes = bytes.unwrap();
        let mut anim_data_file = AnimDataFile::from_packed(&Packed::read(&bytes).unwrap());
        anim_data_file.projects.open("DefaultMale~1").unwrap_or_else(|e| panic!("{e}"));

        let written = anim_data_file.write(&anim_data_file.project_names()).unwrap();
        assert!(written.lines().eq(VANILLA.lines()));
        assert_eq!(anim_data_file.projects.opened.len(), 1);
    }

    #[test]
    fn projects_of_one_name_are_numbered() {
        let project = "3\n1\n0\n0\n";
        let text = format!("3\nWalk.txt\nRun.txt\nWalk.txt\n{project}{project}{project}");
        let anim_data_file = AnimDataFile::parse(&text).unwrap_or_else(|e| panic!("{e}"));
        assert!(anim_data_file.projects.keys().eq(["Walk~1", "Run~1", "Walk~2"]));
        assert_eq!(anim_data_file.project_names(), ["Walk.txt", "Run.txt", "Walk.txt"]);
        assert_eq!(anim_data_file.write(&anim_data_file.project_names()).unwrap().replace("\r\n", "\n"), text);
    }

    #[test]
    fn new_clips_get_ids_that_nothing_uses() {
        let clip = |id: &'static str| Clip {
            name: "name".into(),
            clip_id: id.into(),
            play_back_speed: "1".into(),
            crop_start_local_time: "0".into(),
            crop_end_local_time: "0".into(),
            trigger_names: Vec::new(),
        };
        let motion = |id: &'static str| Motion { clip_id: id.into(), duration: "1".into(), ..Motion::default() };
        let project = Project {
            new_clips: vec![clip("m$0"), clip("m$1"), clip("m$0")],
            clips: vec![clip("7"), clip("1656")],
            new_motions: vec![motion("m$1"), motion("m$0"), motion("m$9")],
            ..Project::default()
        };
        let anim_data_file = AnimDataFile { projects: std::iter::once(("P~1".into(), project)).collect() };
        let written = anim_data_file.write(&anim_data_file.project_names()).unwrap();
        let written = AnimDataFile::parse(&written).unwrap_or_else(|e| panic!("{e}"));
        let project = &written.projects.opened["P~1"];
        assert!(project.clips.iter().map(|clip| &*clip.clip_id).eq(["1657", "1658", "1657", "7", "1656"]));
        assert!(project.motions.iter().map(|motion| &*motion.clip_id).eq(["1658", "1657", "1659"]));
    }

    #[test]
    fn a_folder_without_a_number_is_the_first_of_its_name() {
        let mut anim_data_file =
            AnimDataFile { projects: ["A~1", "A~2"].map(|key| (key.into(), Project::default())).into_iter().collect() };
        assert_eq!(
            [
                anim_data_file.open("a").unwrap(),
                anim_data_file.open("A~2").unwrap(),
                anim_data_file.open("New").unwrap()
            ],
            [0, 1, 2]
        );
        assert!(anim_data_file.projects.keys().eq(["A~1", "A~2", "New~1"]));
    }

    #[test]
    fn a_file_named_by_a_number_is_a_movement() {
        assert!(is_clip_id("0") && is_clip_id("348"));
        assert!(!["", "Run", "Run~348", "m$0", "360Turn"].into_iter().any(is_clip_id));
    }

    #[test]
    fn a_name_without_a_project_is_an_error() {
        let error = AnimDataFile::default().write(&["New.txt".into()]).unwrap_err();
        assert_eq!(error, WriteError::MissingProject { name: "New~1".into() });
    }

    #[test]
    fn names_and_projects_must_fit() {
        let projects = ["A~1", "A~2", "B~1"].map(|key| (key.into(), Project::default()));
        let anim_data_file = AnimDataFile { projects: projects.into_iter().collect() };
        let mut names = ["A.txt", "New.txt", "A.txt", "A.txt"].map(Str::from).to_vec();
        let errors = anim_data_file.check_names(&mut names);
        assert_eq!(names, ["A.txt", "A.txt"]);
        let missing = |name: &str| WriteError::MissingProject { name: name.into() };
        assert_eq!(errors, [missing("New~1"), missing("A~3"), WriteError::UnlistedProject { name: "B~1".into() }]);
    }

    const CLIP: &str = "name\namco$0\n1.33\n0.0\n1.33\n2\nevent_a\nevent_b\n";

    #[test]
    fn a_whole_clip() {
        let clip = Clip::parse(CLIP, Counts::Exact).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((&*clip.name, &*clip.clip_id, &*clip.play_back_speed), ("name", "amco$0", "1.33"));
        assert_eq!((&*clip.crop_start_local_time, &*clip.crop_end_local_time), ("0.0", "1.33"));
        assert_eq!(clip.trigger_names, ["event_a", "event_b"]);
        assert!(clip.is("name~amco$0"));
        assert!(clip.is("Name~amco$0"));
        assert!(!clip.is("name~amco$1") && !clip.is("nam~amco$0") && !clip.is("amco$0"));
    }

    /// `(line, message)` of the error of `Exact`, and what `Ignored` takes.
    fn wrong_count<T>(text: &str, parse: impl Fn(&str, Counts) -> Result<T>) -> ((usize, String), T) {
        let Err(error) = parse(text, Counts::Exact) else { panic!("the count is wrong: {text}") };
        let taken = parse(text, Counts::Ignored).unwrap_or_else(|e| panic!("{e}"));
        ((error.line_column().0, error.message().to_owned()), taken)
    }

    #[test]
    fn a_wrong_number_of_triggers() {
        let check = |number: &str, more: &str| {
            let text = format!("{}{more}", CLIP.replace("\n2\n", &format!("\n{number}\n")));
            wrong_count(&text, |text, counts| Clip::parse(text, counts).map(|clip| clip.trigger_names.len()))
        };
        let few = "expected 3 trigger_names, but there are only 2";
        assert_eq!(check("3", ""), ((7, few.into()), 2));
        assert_eq!(check("3", "\n\n"), ((8, few.into()), 2), "a blank line is no trigger");
        let many = "too many trigger_names: there are more than their number says";
        assert_eq!(check("1", ""), ((7, many.into()), 2));
        assert_eq!(check("0", ""), ((6, many.into()), 2));
    }

    #[test]
    fn a_wrong_number_of_keys() {
        let check = |translations: &str, rotations: &str| {
            let text = format!("a$0\n1.33\n{translations}\n1.33 0 0 0\n{rotations}\n1 0 0 0 1\n2 animrotation 1");
            let (error, taken) = wrong_count(&text, |text, counts| {
                Motion::parse(text, counts).map(|motion| (motion.translations.len(), motion.rotations.len()))
            });
            assert_eq!(taken, (1, 2));
            error
        };
        assert_eq!(check("1", "3"), (6, "expected 3 rotations, but there are only 2".into()));
        assert_eq!(check("1", "1").0, 6);
        assert_eq!(check("2", "2"), (4, "expected <time: f32> <text: str>".into()));
    }
}
