//! What the patches of [`super::AnimSetFile`] change.

use std::{collections::BTreeMap, ops::Range};

use array_patch::{ArrayEdit, OutOfRange, Ranked};
use serde::Serialize;

use super::{AnimInfo, AnimSet, Attack, Condition, is_version};
use crate::{
    Result, Str,
    lines::is_count,
    patch::{ChangeReader, FieldEdit, List, ListPatch, MarkedFile, Written, written_list},
};

/// Changes of an [`AnimSet`].
#[derive(Debug, Default, Clone, PartialEq, Serialize)]
pub struct SetPatch<'a> {
    #[serde(skip_serializing_if = "ListPatch::is_empty")]
    triggers: ListPatch<Str<'a>>,
    #[serde(skip_serializing_if = "ListPatch::is_empty")]
    conditions: ListPatch<Condition<'a>>,
    #[serde(skip_serializing_if = "ListPatch::is_empty")]
    attacks: ListPatch<Attack<'a>>,
    /// Of the attacks of the template, by their index.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    clip_names: BTreeMap<usize, ListPatch<Str<'a>>>,
    #[serde(skip_serializing_if = "ListPatch::is_empty")]
    anim_infos: ListPatch<AnimInfo>,
}

/// What the game takes for an attack. Another name is a mistake.
const ATTACK_TRIGGERS: [&str; 4] = ["attackStart", "attackPowerStart", "bashStart", "bashPowerStart"];

fn is_attack_trigger(line: &str) -> bool {
    ATTACK_TRIGGERS.iter().any(|start| line.get(..start.len()).is_some_and(|line| line.eq_ignore_ascii_case(start)))
}

impl<'a> SetPatch<'a> {
    /// More hkx to load with the set.
    #[must_use]
    pub fn push_anim_infos(values: Vec<AnimInfo>, priority: usize) -> Self {
        let entries = vec![Ranked::new(ArrayEdit::Push { values }, priority)];
        Self { anim_infos: ListPatch { fields: Vec::new(), entries }, ..Self::default() }
    }

    /// # Errors
    /// The patch does not fit to the lines of a set.
    pub fn parse(patch: &'a str, priority: usize) -> Result<Self> {
        let file = MarkedFile::parse(patch, priority)?;
        let mut template = file.sections();
        template.line(|lines| lines.next_if("version: V3", is_version))?;
        let triggers = template.list::<Str<'_>>("triggers")?;
        let conditions = template.list::<Condition<'_>>("conditions")?;
        let attacks = template.list::<Attack<'_>>("attacks")?;
        let anim_infos = template.list::<AnimInfo>("anim_infos")?;
        template.finish()?;

        let mut set = Self::default();
        file.for_each_change(|change| {
            change.list(&triggers, &mut set.triggers)?;
            change.list(&conditions, &mut set.conditions)?;

            if let Some(attack) = attacks.entry_with_part(change.range()) {
                return set.change_attack(change, attack, attacks.lines_of(attack..attack.saturating_add(1)));
            }
            // After an attack: more clips of it, new attacks, or both in this order.
            if let Some(attack) = attacks.entry_before(change.range()) {
                let added = change.new_lines();
                let is_clip = |at: &usize| {
                    let rest = added.get(*at..).unwrap_or_default();
                    rest.first().is_some_and(|line| !is_count(line)) && !Attack::starts_at(rest)
                };
                let clip_count = (0..added.len()).take_while(is_clip).count();
                let mut clips = change.split_off(clip_count);
                set.change_attack(&mut clips, attack, attacks.lines_of(attack..attack.saturating_add(1)))?;
            }
            change.list(&attacks, &mut set.attacks)?;
            change.list(&anim_infos, &mut set.anim_infos)
        })?;
        Ok(set)
    }

    /// `lines`: of the attack in the template's file.
    fn change_attack(&mut self, change: &mut ChangeReader<'_, 'a>, attack: usize, lines: Range<usize>) -> Result<()> {
        let (trigger_line, flag_line) = (lines.start, lines.start.saturating_add(1));
        let clips = List::of_lines(lines.start.saturating_add(3)..lines.end, true);

        let trigger = change.line(trigger_line, |lines| {
            lines.next_if(format_args!("attack_trigger: starts with {}", ATTACK_TRIGGERS.join(", ")), is_attack_trigger)
        })?;
        if let Some(Ranked { priority, value }) = trigger {
            let from = Attack { attack_trigger: value.into(), ..Attack::default() };
            self.attacks.fields.push(Ranked::new(FieldEdit { entry: attack, field: 0, from }, priority));
        }
        let flag = change.line(flag_line, |lines| lines.flag("uses_movement_speed: 0 | 1"))?;
        if let Some(Ranked { priority, value }) = flag {
            let from = Attack { uses_movement_speed: value, ..Attack::default() };
            self.attacks.fields.push(Ranked::new(FieldEdit { entry: attack, field: 1, from }, priority));
        }

        let mut clip_names = ListPatch::default();
        change.list(&clips, &mut clip_names)?;
        if !clip_names.is_empty() {
            self.clip_names.entry(attack).or_default().merge(clip_names);
        }
        change.finish()
    }

    /// Adds the changes of another mod.
    pub fn merge(&mut self, other: Self) {
        self.triggers.merge(other.triggers);
        self.conditions.merge(other.conditions);
        self.attacks.merge(other.attacks);
        for (attack, clip_names) in other.clip_names {
            self.clip_names.entry(attack).or_default().merge(clip_names);
        }
        self.anim_infos.merge(other.anim_infos);
    }

    /// Returns what does not fit: all else is applied.
    pub fn apply(self, set: &mut AnimSet<'a>) -> Vec<OutOfRange> {
        let mut errors = self.triggers.apply(&mut set.triggers);
        errors.extend(self.conditions.apply(&mut set.conditions));
        // Before the attacks move. A mod that replaces the whole attack wins over these.
        for (index, clip_names) in self.clip_names {
            if let Some(attack) = set.attacks.get_mut(index) {
                errors.extend(clip_names.apply(&mut attack.clip_names));
            } else {
                let priority = clip_names.entries.first().map_or(0, |edit| edit.priority);
                let range = index..index.saturating_add(1);
                errors.push(OutOfRange { range, len: set.attacks.len(), priority });
            }
        }
        errors.extend(self.attacks.apply(&mut set.attacks));
        errors.extend(self.anim_infos.apply(&mut set.anim_infos));
        errors
    }

    /// Each place it changes. e.g. `conditions/[3]/value_b`, `attacks/[0]/clip_names`
    #[must_use]
    pub fn written(&self) -> Vec<(String, Written)> {
        let mut found = Vec::new();
        written_list("triggers", &self.triggers, &mut found);
        written_list("conditions", &self.conditions, &mut found);
        written_list("attacks", &self.attacks, &mut found);
        for (attack, clip_names) in &self.clip_names {
            written_list(&format!("attacks/[{attack}]/clip_names"), clip_names, &mut found);
        }
        written_list("anim_infos", &self.anim_infos, &mut found);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Counts;

    /// 1 trigger, 1 condition, 2 attacks, 2 infos.
    const LINES: [&str; 20] = [
        "V3",
        "1",
        "trigger",
        "1",
        "iRightHandType",
        "1",
        "4",
        "2",
        "attackStart_A",
        "0",
        "1",
        "A",
        "attackStart_B",
        "0",
        "2",
        "B1",
        "B2",
        "2",
        "10",
        "11",
    ];

    fn template() -> String {
        format!(
            "{}
7891816
20
21
7891816
",
            LINES.join("\n")
        )
    }

    /// The template with lines in place of some of its own.
    fn change(range: Range<usize>, new: &[&str]) -> String {
        let all = template();
        let all: Vec<&str> = all.lines().collect();
        let mut text = vec!["<!-- MOD_CODE ~m~ OPEN -->"];
        text.extend(new);
        if !range.is_empty() {
            text.push("<!-- ORIGINAL -->");
            text.extend(&all[range.clone()]);
        }
        text.push("<!-- CLOSE -->");
        [&all[..range.start], &text, &all[range.end..]].concat().join("\n")
    }

    /// What the patch makes of the template. It must be the same as the template with those lines.
    #[track_caller]
    fn check(range: Range<usize>, new: &[&str]) -> Vec<String> {
        let (text, all) = (change(range.clone(), new), template());
        let patch = SetPatch::parse(&text, 0).unwrap_or_else(|e| panic!("{e}"));
        let places = patch.written().into_iter().map(|(place, _)| place).collect();

        let mut patched = AnimSet::parse(&all).unwrap();
        assert!(patch.apply(&mut patched).is_empty());

        let mut lines: Vec<&str> = all.lines().collect();
        lines.splice(range, new.iter().copied());
        let mut lines = crate::lines::Lines::new(&all, &lines[1..]);
        let expected = AnimSet {
            triggers: crate::patch::read_list(&mut lines, "", Counts::Ignored).unwrap(),
            conditions: crate::patch::read_list(&mut lines, "", Counts::Ignored).unwrap(),
            attacks: crate::patch::read_list(&mut lines, "", Counts::Ignored).unwrap(),
            anim_infos: crate::patch::read_list(&mut lines, "", Counts::Ignored).unwrap(),
        };
        assert_eq!(patched, expected);
        places
    }

    #[test]
    fn a_line_of_an_entry() {
        assert_eq!(check(6..7, &["9"]), ["conditions/[0]/value_b"]);
        assert_eq!(check(4..6, &["iLeftHandType", "2"]), ["conditions/[0]/variable_name", "conditions/[0]/value_a"]);
        assert_eq!(check(18..19, &["5"]), ["anim_infos/[0]/hashed_path"]);
        assert_eq!(
            check(8..10, &["attackStart_C", "1"]),
            ["attacks/[0]/attack_trigger", "attacks/[0]/uses_movement_speed"]
        );
    }

    #[test]
    fn whole_entries() {
        assert_eq!(check(2..3, &["other", "more"]), ["triggers", "triggers"]);
        assert_eq!(check(4..7, &["iLeftHandType", "0", "0"]), ["conditions"]);
        assert_eq!(check(18..21, &["1", "2", "3", "4", "5", "6"]), ["anim_infos", "anim_infos"]);
        assert_eq!(check(18..21, &[]), ["anim_infos"]);
        assert_eq!(check(8..12, &["bashStart", "1", "2", "X", "Y"]), ["attacks"]);
        assert_eq!(check(8..12, &[]), ["attacks"]);
    }

    #[test]
    fn additions_are_of_the_list_before() {
        assert_eq!(check(3..3, &["new"]), ["triggers"]);
        assert_eq!(check(7..7, &["i", "1", "2"]), ["conditions"]);
        assert_eq!(check(24..24, &["1", "2", "3"]), ["anim_infos"]);
        assert_eq!(check(18..18, &["1", "2", "3"]), ["anim_infos"], "before the first one");
        // As `tkuc` has them, after the clips of the last attack.
        assert_eq!(check(17..17, &["attackStartDW", "0", "1", "DW", "attackStartDX", "0", "1", "DX"]), ["attacks"]);
        assert_eq!(check(12..12, &["attackStartDW", "0", "1", "DW"]), ["attacks"]);
    }

    #[test]
    fn clips_of_an_attack() {
        assert_eq!(check(11..12, &["AA"]), ["attacks/[0]/clip_names"]);
        assert_eq!(check(16..17, &[]), ["attacks/[1]/clip_names"]);
        assert_eq!(check(16..16, &["B1.5"]), ["attacks/[1]/clip_names"]);
        assert_eq!(check(14..17, &["1", "B9"]), ["attacks/[1]/clip_names"], "with their number");
        // The same place as a new attack: told by the lines.
        assert_eq!(check(12..12, &["A2"]), ["attacks/[0]/clip_names"]);
        assert_eq!(check(17..17, &["B3"]), ["attacks/[1]/clip_names"]);
        assert_eq!(check(17..17, &["B3", "bashStart", "0", "0"]), ["attacks", "attacks/[1]/clip_names"]);
        assert_eq!(check(12..12, &["A2", "bashStart", "0", "0"]), ["attacks", "attacks/[0]/clip_names"]);
    }

    /// The tools of the mods know lines, not entries.
    #[test]
    fn changes_across_entries() {
        // `10 [11 E 10] 11 E`: an entry was added before the first one.
        assert_eq!(check(19..19, &["91", "7891816", "10"]), ["anim_infos"]);
        assert_eq!(check(19..22, &[]), ["anim_infos"], "two become one");
        assert_eq!(check(11..14, &["A9", "attackStart_Z", "1"]), ["attacks"]);
        // With the number of the next list.
        assert_eq!(check(3..4, &["new", "2"]), ["triggers"]);
        assert_eq!(check(16..18, &["B9", "7"]), ["attacks"]);
        assert_eq!(check(17..18, &["B3", "7"]), ["attacks/[1]/clip_names"]);
        assert_eq!(check(2..5, &["x", "1", "iLeftHandType"]), ["triggers", "conditions/[0]/variable_name"]);
    }

    #[test]
    fn what_does_not_fit_is_an_error() {
        let error = |range, new: &[&str]| {
            let text = change(range, new);
            let error = SetPatch::parse(&text, 0).unwrap_err();
            (error.line_column().0, error.message().to_owned())
        };
        let (line, message) = error(8..9, &["attackStat1"]);
        assert_eq!(line, 9, "{message}");
        assert!(message.contains("attackStart"), "{message}");
        assert_eq!(error(18..19, &["path"]).0, 19);
        assert_eq!(error(1..1, &["1"]).0, 2, "nothing can be before the first number");
        assert_eq!(error(24..24, &["1", "2"]).0, 26);
    }

    #[test]
    fn two_mods_change_one_set() {
        let (texts, all) = ([change(6..7, &["9"]), change(6..7, &["8"]), change(17..17, &["B3"])], template());
        let mut merged = SetPatch::default();
        for (text, priority) in texts.iter().zip([2, 1, 0]) {
            merged.merge(SetPatch::parse(text, priority).unwrap_or_else(|e| panic!("{e}")));
        }
        let mut set = AnimSet::parse(&all).unwrap();
        assert!(merged.apply(&mut set).is_empty());
        assert_eq!(set.conditions[0].value_b, 9);
        assert_eq!(set.attacks[1].clip_names, ["B1", "B2", "B3"]);
    }

    #[test]
    fn anim_infos_of_two_mods_are_pushed() {
        let info = |hashed_path| AnimInfo { hashed_path, hashed_file_name: 1, ascii_extension: AnimInfo::HKX };
        let all = template();
        let mut set = AnimSet::parse(&all).unwrap();
        let mut patch = SetPatch::push_anim_infos(vec![info(91)], 0);
        patch.merge(SetPatch::push_anim_infos(vec![info(92)], 1));
        assert!(patch.apply(&mut set).is_empty());
        assert_eq!(set.anim_infos.iter().map(|info| info.hashed_path).collect::<Vec<_>>(), [10, 20, 91, 92]);
    }

    #[test]
    fn an_edit_of_no_attack_is_an_error() {
        let text = change(11..12, &["AA"]);
        let patch = SetPatch::parse(&text, 4).unwrap_or_else(|e| panic!("{e}"));
        let errors = patch.apply(&mut AnimSet::default());
        assert_eq!(errors, [OutOfRange { range: 0..1, len: 0, priority: 4 }]);
        let replaced = ArrayEdit::Replace { range: 0..1, values: vec![Str::from("AA")] };
        let patch = SetPatch::parse(&text, 4).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(patch.clip_names[&0].entries, [Ranked::new(replaced, 4)]);
    }
}
