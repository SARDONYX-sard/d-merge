//! What the patches of [`super::AnimDataFile`] change.

use array_patch::{OutOfRange, Ranked};
use serde::ser::{Serialize, SerializeStruct as _, Serializer};

use super::{Clip, Header, Key, Motion};
use crate::{
    Counts, Result, Str,
    lines::Lines,
    patch::{
        LineEdits, ListPatch, MarkedFile, Written, merge_line, merge_lines, serialize_lines, written_lines,
        written_list,
    },
};

/// Changes of a [`Clip`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct ClipPatch<'a> {
    /// See [`Clip::LINES`].
    lines: LineEdits<'a, 5>,
    trigger_names: ListPatch<Str<'a>>,
}

impl<'a> ClipPatch<'a> {
    /// # Errors
    /// The patch does not fit to the lines of a clip.
    pub fn parse(patch: &'a str, priority: usize) -> Result<Self> {
        let file = MarkedFile::parse(patch, priority)?;
        let mut template = file.sections();
        template.line(|lines| lines.next("name: str"))?;
        template.line(|lines| lines.next("clip_id: str"))?;
        for name in Clip::LINES.into_iter().skip(2) {
            template.line(|lines| lines.f32_text(format_args!("{name}: f32")))?;
        }
        let triggers = template.list::<Str<'_>>("trigger_names")?;
        template.finish()?;

        let mut clip = Self::default();
        file.for_each_change(|change| {
            for ((at, name), edit) in Clip::LINES.into_iter().enumerate().zip(&mut clip.lines) {
                let new = change.line(at, |lines| {
                    if at < 2 {
                        lines.next(format_args!("{name}: str"))
                    } else {
                        lines.f32_text(format_args!("{name}: f32"))
                    }
                })?;
                merge_line(edit, new);
            }
            change.list(&triggers, &mut clip.trigger_names)
        })?;
        Ok(clip)
    }

    /// Adds the changes of another mod.
    pub fn merge(&mut self, other: Self) {
        merge_lines(&mut self.lines, other.lines);
        self.trigger_names.merge(other.trigger_names);
    }

    /// Returns what does not fit: all else is applied.
    pub fn apply(self, clip: &mut Clip<'a>) -> Vec<OutOfRange> {
        let [name, clip_id, speed, start, end] = self.lines;
        set(&mut clip.name, name);
        set(&mut clip.clip_id, clip_id);
        set(&mut clip.play_back_speed, speed);
        set(&mut clip.crop_start_local_time, start);
        set(&mut clip.crop_end_local_time, end);
        self.trigger_names.apply(&mut clip.trigger_names)
    }

    /// Each place it changes. e.g. `play_back_speed`
    #[must_use]
    pub fn written(&self) -> Vec<(String, Written)> {
        let mut found = Vec::new();
        written_lines(Clip::LINES, &self.lines, &mut found);
        written_list("trigger_names", &self.trigger_names, &mut found);
        found
    }
}

impl Serialize for ClipPatch<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_struct("ClipPatch", 6)?;
        serialize_lines::<S, 5>(&mut map, Clip::LINES, &self.lines)?;
        if !self.trigger_names.is_empty() {
            map.serialize_field("trigger_names", &self.trigger_names)?;
        }
        map.end()
    }
}

fn set<'a>(line: &mut Str<'a>, edit: Option<Ranked<&'a str>>) {
    if let Some(edit) = edit {
        *line = Str::Borrowed(edit.value);
    }
}

/// Changes of a [`Motion`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct MotionPatch<'a> {
    /// See [`Motion::LINES`].
    lines: LineEdits<'a, 2>,
    translations: ListPatch<Key<'a>>,
    rotations: ListPatch<Key<'a>>,
}

impl<'a> MotionPatch<'a> {
    /// # Errors
    /// The patch does not fit to the lines of a movement.
    pub fn parse(patch: &'a str, priority: usize) -> Result<Self> {
        let file = MarkedFile::parse(patch, priority)?;
        let mut template = file.sections();
        let id_line = template.line(|lines| lines.next("clip_id: str"))?;
        let duration_line = template.line(|lines| lines.f32_text("duration: f32"))?;
        let translation_lines = template.list::<Key<'_>>("translations")?;
        let rotation_lines = template.list::<Key<'_>>("rotations")?;
        template.finish()?;

        let mut motion = Self::default();
        let Self { lines: [clip_id, duration], translations, rotations } = &mut motion;
        file.for_each_change(|change| {
            merge_line(clip_id, change.line(id_line, |lines| lines.next("clip_id: str"))?);
            merge_line(duration, change.line(duration_line, |lines| lines.f32_text("duration: f32"))?);
            change.list(&translation_lines, translations)?;
            change.list(&rotation_lines, rotations)
        })?;
        Ok(motion)
    }

    /// Adds the changes of another mod.
    pub fn merge(&mut self, other: Self) {
        merge_lines(&mut self.lines, other.lines);
        self.translations.merge(other.translations);
        self.rotations.merge(other.rotations);
    }

    /// Returns what does not fit: all else is applied.
    pub fn apply(self, motion: &mut Motion<'a>) -> Vec<OutOfRange> {
        let [clip_id, duration] = self.lines;
        set(&mut motion.clip_id, clip_id);
        set(&mut motion.duration, duration);
        let mut errors = self.translations.apply(&mut motion.translations);
        errors.extend(self.rotations.apply(&mut motion.rotations));
        errors
    }

    /// Each place it changes. e.g. `duration`
    #[must_use]
    pub fn written(&self) -> Vec<(String, Written)> {
        let mut found = Vec::new();
        written_lines(Motion::LINES, &self.lines, &mut found);
        written_list("translations", &self.translations, &mut found);
        written_list("rotations", &self.rotations, &mut found);
        found
    }
}

impl Serialize for MotionPatch<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_struct("MotionPatch", 4)?;
        serialize_lines::<S, 2>(&mut map, Motion::LINES, &self.lines)?;
        for (name, keys) in [("translations", &self.translations), ("rotations", &self.rotations)] {
            if !keys.is_empty() {
                map.serialize_field(name, keys)?;
            }
        }
        map.end()
    }
}

/// Changes of a [`Header`].
#[derive(Debug, Default, Clone, PartialEq, serde::Serialize)]
pub struct HeaderPatch<'a> {
    lead_int: Option<Ranked<i32>>,
    project_assets: ListPatch<Str<'a>>,
}

impl<'a> HeaderPatch<'a> {
    /// # Errors
    /// The patch does not fit to the lines of a header.
    pub fn parse(patch: &'a str, priority: usize) -> Result<Self> {
        let file = MarkedFile::parse(patch, priority)?;
        let mut template = file.sections();
        let lead_line = template.line(|lines| lines.number::<i32>("lead_int: i32"))?;
        let asset_lines = template.list::<Str<'_>>("project_assets")?;
        // Whether it has movements is seen from its movements.
        let flag_line = template.line(|lines| lines.flag("has_motion_data: 1 | 0"))?;
        template.finish()?;

        let mut header = Self::default();
        file.for_each_change(|change| {
            merge_line(&mut header.lead_int, change.line(lead_line, |lines| lines.number("lead_int: i32"))?);
            change.list(&asset_lines, &mut header.project_assets)?;
            change.line(flag_line, |lines| lines.flag("has_motion_data: 1 | 0")).map(|_| ())
        })?;
        Ok(header)
    }

    /// Adds the changes of another mod.
    pub fn merge(&mut self, other: Self) {
        merge_line(&mut self.lead_int, other.lead_int);
        self.project_assets.merge(other.project_assets);
    }

    /// Returns what does not fit: all else is applied.
    pub fn apply(self, header: &mut Header<'a>) -> Vec<OutOfRange> {
        if let Some(lead_int) = self.lead_int {
            header.lead_int = lead_int.value;
        }
        self.project_assets.apply(&mut header.project_assets)
    }
}

impl<'a> Header<'a> {
    /// The text of a header without the number of lines that Pandora has before it. See [`Self::parse`].
    ///
    /// e.g. `4\n1\n1\nPig.hkx\n1` -> `1\n1\nPig.hkx\n1`
    #[must_use]
    pub fn without_line_count(patch: &str) -> &str {
        match patch.split_once('\n') {
            Some((first, rest)) if is_line_count(first) => rest,
            _ => patch,
        }
    }

    /// Reads the header of a project that the template does not have.
    ///
    /// ```text
    /// 6                       Pandora syntax, not in Nemesis: how many lines follow
    /// 1                       `lead_int`
    /// 3                       `project_assets`
    /// Behaviors\PigBehavior.hkx
    /// Characters\PigCharacter.hkx
    /// Character Assets\skeleton.hkx
    /// 1                       does it have movements?
    /// ```
    ///
    /// # Errors
    /// It is not a header.
    pub fn parse(patch: &'a str, counts: Counts) -> Result<Self> {
        super::read_whole(patch, Counts::Exact, "lines", |lines| {
            let line_count = read_line_count(lines, counts)?;
            let start = lines.position();
            let header = Self {
                lead_int: lines.number("lead_int: i32")?,
                project_assets: crate::patch::read_list(lines, "project_assets", Counts::Exact)?,
            };
            lines.flag("has_motion_data: 1 | 0")?;

            let read = lines.position().saturating_sub(start);
            match line_count {
                Some(count) if count != read => {
                    Err(lines
                        .error(format_args!("the first line says that {count} lines follow, but there are {read}")))
                }
                _ => Ok(header),
            }
        })
    }
}

/// Is the first line of a header its number of lines? `lead_int` is always 1, and a header is never so short.
fn is_line_count(first_line: &str) -> bool {
    first_line.trim().parse::<usize>().is_ok_and(|number| number > 1)
}

/// The number of lines before a header, if there is one.
///
/// [`Counts::Ignored`]: it is passed, but not told.
fn read_line_count(lines: &mut Lines<'_, '_>, counts: Counts) -> Result<Option<usize>> {
    if !lines.peek().is_some_and(is_line_count) {
        return Ok(None);
    }
    let count = lines.number("line_count: usize")?;
    Ok((counts == Counts::Exact).then_some(count))
}

#[cfg(test)]
mod tests {
    use array_patch::ArrayEdit;

    use super::*;

    fn key(line: &str) -> Key<'_> {
        let (time, text) = line.split_once(' ').unwrap();
        Key { time: time.into(), text: text.into() }
    }

    fn keys<'a>(lines: &[&'a str]) -> Vec<Key<'a>> {
        lines.iter().map(|line| key(line)).collect()
    }

    fn edits<T: Clone>(patch: &ListPatch<T>) -> Vec<ArrayEdit<T>> {
        assert!(patch.fields.is_empty());
        patch.entries.iter().map(|edit| edit.value.clone()).collect()
    }

    fn clip(patch: &str) -> ClipPatch<'_> {
        ClipPatch::parse(patch, 0).unwrap_or_else(|e| panic!("{e}"))
    }

    fn motion(patch: &str) -> MotionPatch<'_> {
        MotionPatch::parse(patch, 0).unwrap_or_else(|e| panic!("{e}"))
    }

    fn change(new: &str, old: &str) -> String {
        format!("<!-- MOD_CODE ~test~ OPEN -->\n{new}\n<!-- ORIGINAL -->\n{old}\n<!-- CLOSE -->")
    }

    fn add(new: &str) -> String {
        format!("<!-- MOD_CODE ~test~ OPEN -->\n{new}\n<!-- CLOSE -->")
    }

    #[test]
    fn a_line_and_a_trigger_of_a_clip() {
        let name = change("TurnRight[test]", "TurnRight");
        let trigger = change("clipEnd:8.1234", "clipEnd:6.65767");
        let text = format!("\n{name}\n18\n1\n0\n0\n2\nclipStart:6.65767\n{trigger}\n");
        let patch = clip(&text);
        assert_eq!(patch.lines, [Some(Ranked::new("TurnRight[test]", 0)), None, None, None, None]);
        assert_eq!(
            edits(&patch.trigger_names),
            [ArrayEdit::Replace { range: 1..2, values: vec!["clipEnd:8.1234".into()] }]
        );

        let mut target = Clip { trigger_names: vec!["a:0".into(), "b:1".into()], ..Clip::default() };
        assert!(patch.apply(&mut target).is_empty());
        assert_eq!(
            (&*target.name, target.trigger_names),
            ("TurnRight[test]", vec!["a:0".into(), "clipEnd:8.1234".into()])
        );
    }

    #[test]
    fn triggers_of_a_clip_without_any() {
        let text = format!("TurnRight\n18\n1\n0\n0\n0\n{}\n", add("clipStart:6\nclipEnd:7"));
        let values = vec!["clipStart:6".into(), "clipEnd:7".into()];
        assert_eq!(edits(&clip(&text).trigger_names), [ArrayEdit::Push { values }]);
    }

    #[test]
    fn lines_of_a_motion() {
        let (id, duration) = (change("100", "93"), change("1.25", "2"));
        let rotations = change("6 0 0 0 5\n7 0 0 0 5\n8 0 0 0 5", "2 0 0 0 1");
        let text = format!("{id}\n{duration}\n1\n2 0 0 0\n1\n{rotations}\n");
        let patch = motion(&text);
        assert_eq!(patch.lines, [Some(Ranked::new("100", 0)), Some(Ranked::new("1.25", 0))]);
        assert!(patch.translations.is_empty());
        assert_eq!(
            edits(&patch.rotations),
            [
                ArrayEdit::Replace { range: 0..1, values: keys(&["6 0 0 0 5"]) },
                ArrayEdit::Push { values: keys(&["7 0 0 0 5", "8 0 0 0 5"]) },
            ]
        );
    }

    /// The entries that are there say how many there are.
    #[test]
    fn a_number_alone_changes_nothing() {
        let text = format!("100\n2\n{}\n0 0 0 0\n0 0 0 0\n1\n0 0 0 0 1\n", change("3", "2"));
        assert_eq!(motion(&text), MotionPatch::default());
    }

    /// As `tkuc` has them.
    #[test]
    fn an_addition_right_before_a_change() {
        let (added, changed) = (add("0.25 10 20 30\n0.75 40 50 60"), change("1.25 70 80 90\n1.75 1 2 3", "1.50 1 2 3"));
        let text = format!("200\n0.5\n1\n{added}\n{changed}\n1\n9.99 7 8 9 10\n");
        let patch = motion(&text);
        assert!(patch.rotations.is_empty());
        let mut target = Motion { translations: keys(&["1.50 1 2 3"]), ..Motion::default() };
        assert!(patch.apply(&mut target).is_empty());
        assert_eq!(target.translations, keys(&["0.25 10 20 30", "0.75 40 50 60", "1.25 70 80 90", "1.75 1 2 3"]));
    }

    /// As `Precision Creatures` has them.
    #[test]
    fn a_change_from_the_number_on() {
        let changed = change("2\n0.25 10 20 30\n0.75 40 50 60", "1\n0.50 1 2 3");
        let text = format!("200\n3\n{changed}\n1\n9.99 7 8 9 10");
        assert_eq!(
            edits(&motion(&text).translations),
            [
                ArrayEdit::Replace { range: 0..1, values: keys(&["0.25 10 20 30"]) },
                ArrayEdit::Push { values: keys(&["0.75 40 50 60"]) },
            ]
        );
    }

    /// The tools of the mods write a change of the last entry and of the next number as one block.
    #[test]
    fn a_change_that_goes_on_in_the_next_list() {
        let changed = change("5 1 1 1\n6 1 1 1\n2\n0 0 0 0 1", "2 0 0 0\n1\n1 0 0 0 1");
        let text = format!("200\n3\n2\n1 0 0 0\n{changed}\n");
        let patch = motion(&text);
        assert_eq!(
            edits(&patch.translations),
            [
                ArrayEdit::Replace { range: 1..2, values: keys(&["5 1 1 1"]) },
                ArrayEdit::Push { values: keys(&["6 1 1 1"]) },
            ]
        );
        assert_eq!(edits(&patch.rotations), [ArrayEdit::Replace { range: 0..1, values: keys(&["0 0 0 0 1"]) }]);

        let added = change("6 1 1 1\n2", "1");
        let text = format!("200\n3\n{added}\n1 0 0 0\n1\n1 0 0 0 1\n");
        assert!(MotionPatch::parse(&text, 0).is_err(), "nothing can be before the first number");
        let text = format!("200\n3\n1\n1 0 0 0\n{added}\n1 0 0 0 1\n");
        let patch = motion(&text);
        assert_eq!(edits(&patch.translations), [ArrayEdit::Push { values: keys(&["6 1 1 1"]) }]);
        assert!(patch.rotations.is_empty());
    }

    #[test]
    fn deleted_lines() {
        let removed = "<!-- MOD_CODE ~test~ OPEN -->\n<!-- ORIGINAL -->\n2 0 0 0 1\n3 0 0 0 1\n<!-- CLOSE -->";
        let marked =
            change("0.0 0 0 0\n//* delete this line *//\n//* delete this line *//", "0.21 1 1 1\n0.44 2 2 2\n1 0 0 0");
        let text = format!("152\n3\n3\n{marked}\n4\n1 0 0 0 1\n{removed}\n4 0 0 0 1\n");
        let patch = motion(&text);
        assert_eq!(edits(&patch.translations), [ArrayEdit::Replace { range: 0..3, values: keys(&["0.0 0 0 0"]) }]);
        assert_eq!(edits(&patch.rotations), [ArrayEdit::Remove { range: 1..3 }]);
    }

    /// The number of the lines that are not marked must be right: else no index would be.
    #[test]
    fn a_template_with_a_wrong_number_is_an_error() {
        let text = format!("100\n{}\n2\n0 0 0 0\n1\n0 0 0 0 1\n", change("3", "2"));
        assert!(MotionPatch::parse(&text, 0).is_err());
    }

    #[test]
    fn an_error_is_at_its_line() {
        let text = format!("100\n{}\n1\n0 0 0 0\n1\n0 0 0 0 1\n", change("fast", "2"));
        let error = MotionPatch::parse(&text, 0).unwrap_err();
        assert_eq!((error.line_column().0, error.message()), (2, "expected duration: f32"));
    }

    #[test]
    fn the_header_of_a_project() {
        let assets = change("Characters\\Test0.hkx\nCharacters\\Test1.hkx", "Characters\\Chicken.hkx\nskeleton.HKX");
        let text = format!("{}\n3\nBehaviors\\Chicken.hkx\n{assets}\n1\n", change("93", "1"));
        let patch = HeaderPatch::parse(&text, 0).unwrap_or_else(|e| panic!("{e}"));
        let mut header = Header { lead_int: 1, project_assets: vec!["a".into(), "b".into(), "c".into()] };
        assert!(patch.apply(&mut header).is_empty());
        assert_eq!(header.lead_int, 93);
        assert_eq!(header.project_assets, ["a", "Characters\\Test0.hkx", "Characters\\Test1.hkx"]);

        let new = Header::parse("1\n1\nBehaviors\\New.hkx\n0\n", Counts::Exact).unwrap();
        assert_eq!(new, Header { lead_int: 1, project_assets: vec!["Behaviors\\New.hkx".into()] });
    }

    #[test]
    fn what_a_patch_writes() {
        let text =
            format!("{}\n2\n1\n{}\n1\n{}\n0 0 0 0 1", change("9", "1"), change("5 1 1 1", "0 0 0 0"), add("0 1 1 1 1"));
        let written = motion(&text).written();
        let place = |name: &str, written| (name.to_owned(), written);
        assert_eq!(
            written,
            [
                place("clip_id", Written::Value("9".into())),
                place("translations", Written::Entries(vec![(0, Some("5 1 1 1".into()))])),
                place("rotations", Written::Added),
            ]
        );
    }
}
