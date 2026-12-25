//! Animation flags parsing: simple flags and parameterized flags

use crate::{
    error::{Problem, Wrong},
    line::Trigger,
    reader::Words,
};

/// Combination of simple bitflags and parameterized flags.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FNISAnimFlagSet<'a> {
    /// Collection of simple on/off flags.
    pub flags: FNISAnimFlags,
    /// Blend time in seconds (e.g. `B1.5`). Of more than one, FNIS takes the last.
    pub blend_time: Option<f32>,

    /// Trigger event at given time (e.g. `TJump/2.0`).
    pub triggers: Vec<Trigger<'a>>,
    /// Animation variable set/inverse (e.g. `AVfoo`, `AVIbar`).
    ///
    /// A capital `I` after `AV` is always the mark of the inverse: `AVIsRF_Talk` is the inverse of `sRF_Talk`. So FNIS
    /// has no way to set a variable whose name begins with it. `AViState` sets `iState`.
    ///
    /// This variable likely needs to be registered below.
    /// - `hkbBehaviorGraphStringData.variableNames`
    /// - `hkbVariableValueSet.wordVariableValues`
    /// - `hkbBehaviorGraphData.variableInfos`
    pub anim_vars: Vec<AnimVar<'a>>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnimVar<'a> {
    pub name: &'a str,
    pub inverse: bool,
}

/// The options of `pa` and `km`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FNISPairAndKillMoveAnimFlagSet<'a> {
    /// Collection of simple on/off flags.
    pub flags: FNISAnimFlags,

    /// Animation duration (e.g. `D1.5`).
    pub duration: f32,

    /// Triggers of the form `T<event>/<time>`.
    pub triggers: Vec<Trigger<'a>>,

    /// Triggers of the form `T2_<event>/<time>`.
    /// Note: the stored `event` string includes the `"2_"` prefix.
    pub triggers2: Vec<Trigger<'a>>,
}

bitflags::bitflags! {
    /// FNIS animation modifier flags from `<option>` syntax.
    ///
    /// **based on and quoted from** _Fore's_ **"FNIS for Modders_V6.2.pdf"(© Fore)**,
    /// which is part of the FNIS (Fores New Idles in Skyrim) modding documentation.
    #[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Hash)]
    pub struct FNISAnimFlags: u32 {
        /// No special options.
        const NONE = 0;
        /// **a** – Acyclic: plays only once (default is cyclic loop).
        const Acyclic = 1;
        /// **o** – Animation uses one or more AnimObjects.
        const AnimObjects = 1 << 1;
        /// **ac** – Animated Camera: allows camera control via `Camera3rd [Cam3]` bone.
        ///
        /// The parser adds `ac1` and `ac0` to it, as FNIS does (`ReadAnimationFile` of 7.6). So to generate
        /// something, look only at these two.
        const AnimatedCamera = 1 << 2;
        /// **ac1** – Animated Camera Set: enable animated camera at animation start.
        const AnimatedCameraSet = 1 << 3;
        /// **ac0** – Animated Camera Reset: disable animated camera at animation end.
        const AnimatedCameraReset = 1 << 4;
        /// **bsa** – Animation file is part of a BSA archive (excluded from consistency check).
        const BSA = 1 << 5;
        /// **h** – Headtracking ON (default is OFF).
        const HeadTracking = 1 << 6;
        /// **k** – "Known" animation (vanilla or from another mod; excluded from consistency check).
        const Known = 1 << 7;
        /// **md** — Motion is driven by actor AI instead of animation data.
        ///
        /// - "motion driven" = motion from actor's package or player input.
        /// - "animation driven" = motion from animation's motion data.
        /// Most animations default to "animation driven" which disables AI movement.
        /// Use `-md` to keep AI movement active.
        const MotionDriven = 1 << 8;
        /// **st** —  sticky AO. Animation Object will not be unequipped at the end of animation.
        const Sticky = 1 << 9;
        /// **Tn** — Character keeps position after `-a` animation (no IdleForceDefaultState).
        const TransitionNext = 1 << 10;
    }
}

impl FNISAnimFlags {
    /// Whether the animation file has to be added to `animationNames` of the character: not with `-k`, as the game or
    /// another mod has it already.
    ///
    /// With `-bsa` it has to, as in FNIS: that option is only about where the file is.
    #[inline]
    pub const fn should_register_anim_file(&self) -> bool {
        !self.contains(Self::Known)
    }
}

/// One option.
#[derive(Debug, PartialEq)]
enum AnimOption<'a> {
    Flag(FNISAnimFlags),
    BlendTime(f32),
    /// `D1.5`, only of `pa` and `km`
    Duration(f32),
    Trigger(Trigger<'a>),
    /// `TMyEvent/D`: when the animation ends. Only of `pa` and `km`, that have a duration
    TriggerAtEnd(&'a str),
    AnimVar(AnimVar<'a>),
}

/// The options of one actor. `-` is still there. e.g. `-a,B0.5,TJump/2.0`
pub(crate) fn read_flags<'a>(words: &mut Words<'a>) -> Result<FNISAnimFlagSet<'a>, Wrong<'a>> {
    let mut set = FNISAnimFlagSet::default();
    read_options(words, |word, option| {
        match option {
            AnimOption::Flag(flag) => set.flags |= flag,
            AnimOption::BlendTime(time) => set.blend_time = Some(time),
            AnimOption::Trigger(trigger) => set.triggers.push(trigger),
            AnimOption::AnimVar(anim_var) => set.anim_vars.push(anim_var),
            AnimOption::Duration(_) => return Err(Problem::DurationOfOneActor.at(word)),
            AnimOption::TriggerAtEnd(_) => return Err(Problem::Trigger.at(word)),
        }
        Ok(())
    })?;
    Ok(set)
}

/// The options of `pa` and `km`. `D<time>` must be one of them.
///
/// FNIS reads `B` and `AV` too, but its templates of these animations have no place for them.
pub(crate) fn read_paired_flags<'a>(words: &mut Words<'a>) -> Result<FNISPairAndKillMoveAnimFlagSet<'a>, Wrong<'a>> {
    /// The time of `T<event>/D` until the duration is known: `D` can come later. No time in a list is infinite.
    const AT_END: f32 = f32::INFINITY;

    let place = words.first().unwrap_or_else(|| words.rest());
    let mut set = FNISPairAndKillMoveAnimFlagSet::default();
    let mut duration = None;

    read_options(words, |_, option| {
        let trigger = match option {
            AnimOption::Trigger(trigger) => trigger,
            AnimOption::TriggerAtEnd(event) => Trigger { event, time: AT_END },
            AnimOption::Flag(flag) => {
                set.flags |= flag;
                return Ok(());
            }
            AnimOption::Duration(time) => {
                duration = Some(time);
                return Ok(());
            }
            AnimOption::BlendTime(_) | AnimOption::AnimVar(_) => return Ok(()),
        };
        let is_of_second = trigger.event.starts_with("2_");
        if is_of_second { &mut set.triggers2 } else { &mut set.triggers }.push(trigger);
        Ok(())
    })?;

    set.duration = duration.ok_or_else(|| Problem::MissingDuration.at(place))?;
    for trigger in set.triggers.iter_mut().chain(&mut set.triggers2).filter(|trigger| trigger.time.is_infinite()) {
        trigger.time = set.duration;
    }
    Ok(set)
}

/// Gives each option of the next word to `take`, if that word begins with `-`.
///
/// Spaces around the commas are not possible in FNIS, but were always read here: `-Tn , md`
fn read_options<'a>(
    words: &mut Words<'a>,
    mut take: impl FnMut(&'a str, AnimOption<'a>) -> Result<(), Wrong<'a>>,
) -> Result<(), Wrong<'a>> {
    if !words.first().is_some_and(|word| word.starts_with('-')) {
        return Ok(());
    }

    let mut word = words.expect(Problem::UnknownOption)?;
    let mut options = word.strip_prefix('-').unwrap_or(word);
    if options.is_empty() {
        return Err(Problem::UnknownOption.at(word));
    }
    loop {
        for option in options.split(',').filter(|option| !option.is_empty()) {
            take(option, read_option(option).map_err(|problem| problem.at(option))?)?;
        }
        if !word.ends_with(',') && !words.first().is_some_and(|next| next.starts_with(',')) {
            return Ok(());
        }
        word = words.expect(Problem::UnknownOption)?;
        options = word;
    }
}

/// e.g. `a`, `B0.5`, `TJump/1.5`, `AVIbMyVariable`
fn read_option(option: &str) -> Result<AnimOption<'_>, Problem> {
    if let Some(flag) = read_flag(option) {
        return Ok(AnimOption::Flag(flag));
    }
    if let Some(name) = strip_name(option, "AV") {
        let (name, inverse) = name.strip_prefix('I').map_or((name, false), |name| (name, true));
        let anim_var = AnimOption::AnimVar(AnimVar { name, inverse });
        return if name.is_empty() { Err(Problem::VariableOption) } else { Ok(anim_var) };
    }
    if let Some(trigger) = strip_name(option, "T") {
        return match trigger.split_once('/') {
            Some((event, "D")) if !event.is_empty() => Ok(AnimOption::TriggerAtEnd(event)),
            Some((event, time)) if !event.is_empty() => {
                let time = read_number(time).ok_or(Problem::Trigger)?;
                Ok(AnimOption::Trigger(Trigger { event, time }))
            }
            _ => Err(Problem::Trigger),
        };
    }
    let time_of = |name| strip_name(option, name).and_then(read_number);
    time_of("B")
        .map(AnimOption::BlendTime)
        .or_else(|| time_of("D").map(AnimOption::Duration))
        .ok_or(Problem::UnknownOption)
}

fn read_flag(option: &str) -> Option<FNISAnimFlags> {
    Some(match option {
        "a" => FNISAnimFlags::Acyclic,
        "h" => FNISAnimFlags::HeadTracking,
        "k" => FNISAnimFlags::Known,
        "o" => FNISAnimFlags::AnimObjects,
        "st" => FNISAnimFlags::Sticky,
        "md" => FNISAnimFlags::MotionDriven,
        "Tn" => FNISAnimFlags::TransitionNext,
        "bsa" => FNISAnimFlags::BSA,
        "ac" => FNISAnimFlags::AnimatedCamera | FNISAnimFlags::AnimatedCameraSet | FNISAnimFlags::AnimatedCameraReset,
        "ac0" => FNISAnimFlags::AnimatedCameraReset,
        "ac1" => FNISAnimFlags::AnimatedCameraSet,
        _ => return None,
    })
}

/// What follows the name of an option, in any case. e.g. (`B0.5`, `B`) -> `0.5`
fn strip_name<'a>(option: &'a str, name: &str) -> Option<&'a str> {
    let (start, value) = option.split_at_checked(name.len())?;
    start.eq_ignore_ascii_case(name).then_some(value)
}

fn read_number(text: &str) -> Option<f32> {
    text.parse().ok().filter(|number: &f32| number.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_register_anim_file() {
        assert!(FNISAnimFlags::empty().should_register_anim_file());
        assert!(FNISAnimFlags::BSA.should_register_anim_file());
        assert!(!FNISAnimFlags::Known.should_register_anim_file());
        assert!(!(FNISAnimFlags::BSA | FNISAnimFlags::Known).should_register_anim_file());
    }

    #[test]
    fn parse_multiple_flags() {
        let actual = read_flags(&mut Words::new("-a,ac0,B1.5,TJump/2.0,AVfoo,AVIbar"));
        let expected = FNISAnimFlagSet {
            flags: FNISAnimFlags::Acyclic | FNISAnimFlags::AnimatedCameraReset,
            blend_time: Some(1.5),
            triggers: vec![Trigger { event: "Jump", time: 2.0 }],
            anim_vars: vec![AnimVar { name: "foo", inverse: false }, AnimVar { name: "bar", inverse: true }],
        };
        assert_eq!(actual, Ok(expected));
    }

    #[test]
    fn parse_multiple_flags_with_spaces() {
        let mut words = Words::new("-Tn , md , B1.0 , TRun/3.0 , AVx, AVIy MyEvent");
        let expected = FNISAnimFlagSet {
            flags: FNISAnimFlags::TransitionNext | FNISAnimFlags::MotionDriven,
            blend_time: Some(1.0),
            triggers: vec![Trigger { event: "Run", time: 3.0 }],
            anim_vars: vec![AnimVar { name: "x", inverse: false }, AnimVar { name: "y", inverse: true }],
        };
        assert_eq!(read_flags(&mut words), Ok(expected));
        assert_eq!(words.next_word(), Some("MyEvent"));
    }

    #[test]
    fn camera_is_set_and_reset_by_one_option() {
        let all = FNISAnimFlags::AnimatedCamera | FNISAnimFlags::AnimatedCameraSet | FNISAnimFlags::AnimatedCameraReset;
        assert_eq!(read_option("ac"), Ok(AnimOption::Flag(all)));
    }

    /// Only a capital `I` is the inverse, and names have `_`.
    #[test]
    fn variables_have_any_name() {
        let anim_var = |name, inverse| Ok(AnimOption::AnimVar(AnimVar { name, inverse }));
        assert_eq!(read_option("AViState"), anim_var("iState", false));
        assert_eq!(read_option("AVIIsRF_Talk"), anim_var("IsRF_Talk", true));
    }

    #[test]
    fn a_wrong_option_says_why() {
        for (option, problem) in [
            ("invalid", Problem::UnknownOption),
            ("b1x", Problem::UnknownOption),
            ("Babc", Problem::UnknownOption),
            ("AV", Problem::VariableOption),
            ("AVI", Problem::VariableOption),
            ("TJump", Problem::Trigger),
            ("TJump/xyz", Problem::Trigger),
            ("T/1.0", Problem::Trigger),
        ] {
            assert_eq!(read_option(option), Err(problem), "{option}");
        }

        assert_eq!(read_flags(&mut Words::new("-a,D1.0,k")), Err(Problem::DurationOfOneActor.at("D1.0")));
        assert_eq!(read_flags(&mut Words::new("-TJump/D")), Err(Problem::Trigger.at("TJump/D")));
        assert_eq!(read_flags(&mut Words::new("- MyEvent")), Err(Problem::UnknownOption.at("-")));
    }

    #[test]
    fn options_of_two_actors() {
        let actual = read_paired_flags(&mut Words::new("-TEnd/D,bsa,B0.2,D1.5,TJump/1.0,T2_killactor/1.333"));
        let expected = FNISPairAndKillMoveAnimFlagSet {
            flags: FNISAnimFlags::BSA,
            duration: 1.5,
            triggers: vec![Trigger { event: "End", time: 1.5 }, Trigger { event: "Jump", time: 1.0 }],
            triggers2: vec![Trigger { event: "2_killactor", time: 1.333 }],
        };
        assert_eq!(actual, Ok(expected));
    }

    #[test]
    fn two_actors_need_a_duration() {
        let missing = |line, place| {
            assert_eq!(read_paired_flags(&mut Words::new(line)), Err(Problem::MissingDuration.at(place)));
        };
        missing("-bsa,TJump/1.0 MyHug", "-bsa,TJump/1.0");
        missing("MyHug hug.hkx", "MyHug");
    }
}
