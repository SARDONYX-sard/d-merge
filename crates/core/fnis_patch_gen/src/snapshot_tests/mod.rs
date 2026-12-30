//! Pins what the patch generators produce for each FNIS list syntax.
//!
//! # Why
//! The generators are long tables of Havok classes with few branches. A wrong index in one of them
//! compiles, and shows up only in the game. These tests make any change to the output visible, as a
//! diff of `snapshots/*.txt`.
//!
//! # When a test fails
//! Read the diff. If the change is what you meant, write the new snapshots and commit them:
//! ```text
//! $env:UPDATE_FNIS_SNAPSHOTS = 1; cargo test -p fnis_patch_gen snapshot
//! ```
//!
//! # Format
//! Everything in `dump` is sorted or written in a fixed order, as the maps have none. Objects have all
//! their fields, also the ones that a generator leaves out: these have their defaults.
use std::{fmt::Write as _, path::Path};

use array_patch::{ArrayEdit, Ranked};
use behavior_merge_types::patches::{array_edit_text, edit_text};
use behavior_table::fnis::{BehaviorEntry, ENTRIES};
use hkx_patch::{Edit, Place, Value, field_text};

use crate::{
    anim_data::AnimDataPatch, anim_set::AnimSetPatch, collect::owned::OwnedFnisInjection, config::Config,
    generate::collect_borrowed_patches, patches::PatchCollection,
};

fn write_patch(out: &mut String, place: &Place<'_>, Ranked { priority, value }: &Ranked<Edit<'_>>) {
    let Edit::Object(object) = value else {
        writeln!(out, "  priority={priority} {}", edit_text(place, value)).unwrap();
        return;
    };
    writeln!(out, "  priority={priority} {} {{", object.class.name).unwrap();
    for (field, value) in object.class.fields.iter().zip(&object.fields).filter(|(field, _)| !field.ignored) {
        writeln!(out, "    {}: {}", field.name, field_text(field, value)).unwrap();
    }
    out.push_str("  }\n");
}

fn write_array_patch(out: &mut String, place: &Place<'_>, edit: &Ranked<ArrayEdit<Value<'_>>>) {
    let (action, values) = match array_edit_text(place, &edit.value) {
        ArrayEdit::Replace { range, values } => (format!("replace {range:?}"), values),
        ArrayEdit::Remove { range } => (format!("remove {range:?}"), Vec::new()),
        ArrayEdit::Insert { at, values } => (format!("insert {at}"), values),
        ArrayEdit::Push { values } => ("push".to_owned(), values),
    };
    writeln!(out, "  priority={} {action} [", edit.priority).unwrap();
    for text in values {
        writeln!(out, "    {text}").unwrap();
    }
    out.push_str("  ]\n");
}

/// Writes all that `collect_borrowed_patches` returned, in an order that does not depend on the maps.
pub(super) fn dump(
    patches: &PatchCollection<'_>,
    anim_data_patches: &[AnimDataPatch<'_>],
    anim_set_patches: &[AnimSetPatch<'_>],
    errors: &[crate::Error],
) -> String {
    let mut out = String::new();

    let mut templates: Vec<_> = patches.borrowed_patches.0.iter().collect();
    templates.sort_unstable_by_key(|(key, _)| key.to_string());
    for (key, maps) in templates {
        writeln!(out, "# template {key}").unwrap();

        let mut one: Vec<_> = maps.one.clone().into_winners().collect();
        one.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        for (path, patch) in &one {
            writeln!(out, "one {path}").unwrap();
            write_patch(&mut out, path, patch);
        }

        // The order inside of a `seq` is what is generated, and it comes first to last: not sorted.
        let mut seq: Vec<_> = maps.seq.groups().collect();
        seq.sort_unstable_by(|a, b| a.0.cmp(b.0));
        for (path, patches) in seq {
            writeln!(out, "seq {path}").unwrap();
            for patch in patches {
                write_array_patch(&mut out, path, patch);
            }
        }
    }

    let mut indexes: Vec<_> = patches.behavior_index_map.0.iter().collect();
    indexes.sort_unstable_by_key(|(key, _)| key.to_string());
    for (key, index) in indexes {
        writeln!(out, "# index {key} {index:?}").unwrap();
    }

    for patch in anim_data_patches {
        writeln!(out, "# anim_data {patch:?}").unwrap();
    }
    for patch in anim_set_patches {
        writeln!(out, "# anim_set {patch:?}").unwrap();
    }
    for error in errors {
        writeln!(out, "# error {error}").unwrap();
    }
    out
}

fn injection(list_content: &str, behavior_object: &str, namespace: &str) -> OwnedFnisInjection {
    let behavior_entry =
        BehaviorEntry::get(behavior_object).unwrap_or_else(|| panic!("unknown behavior object: {behavior_object}"));
    OwnedFnisInjection::new(
        Path::new("meshes/actors/character/animations").join(namespace),
        behavior_entry,
        namespace.to_string(),
        7,
        list_content.to_string(),
        format!("Behaviors\\FNIS_{namespace}_Behavior.hkx"),
    )
}

fn generated(list_content: &str, behavior_object: &str) -> String {
    let injections = [injection(list_content, behavior_object, "Sample")];
    let config = Config::default();
    let (patches, anim_data_patches, anim_set_patches, _jobs, errors) = collect_borrowed_patches(&injections, &config);
    let mut out = dump(&patches, &anim_data_patches, &anim_set_patches, &errors);
    // How many classes were generated: the next index has to stay the same as well.
    writeln!(out, "# next class {}", injections[0].next_class_name_attribute()).unwrap();
    out
}

#[track_caller]
fn check(name: &str, list_content: &str, behavior_object: &str) {
    let actual = generated(list_content, behavior_object);

    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src/snapshot_tests/snapshots").join(name).with_extension("txt");
    if std::env::var_os("UPDATE_FNIS_SNAPSHOTS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    // git may have checked it out with CRLF.
    let expected = expected.replace("\r\n", "\n");
    assert!(
        actual == expected,
        "snapshot {name} differs: see the head of this file\n{}",
        first_difference(&actual, &expected)
    );
}

/// The first line that differs: the snapshots are too long to print whole.
fn first_difference(actual: &str, expected: &str) -> String {
    let different = actual.lines().zip(expected.lines()).enumerate().find(|(_, (a, b))| a != b);
    match different {
        Some((line, (a, b))) => format!("line {}:\n  actual:   {a}\n  expected: {b}", line.saturating_add(1)),
        None => format!("line counts: actual {}, expected {}", actual.lines().count(), expected.lines().count()),
    }
}

#[test]
fn snapshot_basic() {
    check("basic", "Version V1.0\nb -a,Tsound.play/1.5 sample_idle sample_idle.hkx\n", "character");
}

#[test]
fn snapshot_basic_with_motion_data() {
    check(
        "basic_motion",
        "b sample_walk sample_walk.hkx\nMD 2.9333 0 0 30\nMD 3.5 1 2 40\nRD 2.9333 0\nRD 3.5 0 0 0.7 0.7\n",
        "character",
    );
}

#[test]
fn snapshot_basic_of_the_first_person() {
    check("basic_1stperson", "b sample_idle sample_idle.hkx\n", "character/_1stperson");
}

#[test]
fn snapshot_basic_of_a_creature() {
    check("basic_creature", "b sample_idle sample_idle.hkx\n", "draugr");
}

/// Without its way back, the troll plays an animation only once. See `way_back`.
#[test]
fn snapshot_basic_of_a_troll() {
    check("basic_troll", "b sample_idle sample_idle.hkx\n", "troll");
}

/// The behaviors of mods for the chaurus end with an event that the game does not have. See `way_back`.
#[test]
fn snapshot_basic_of_a_chaurus() {
    check("basic_chaurus", "b sample_idle sample_idle.hkx\n", "chaurus");
}

#[test]
fn the_way_back_is_added_once_for_all_mods() {
    let list = "b sample_idle sample_idle.hkx\n";
    for creature in ["troll", "dwarvenspider"] {
        let injections = [injection(list, creature, "One"), injection(list, creature, "Two")];
        let config = Config::default();
        let (patches, anim_data, anim_set, _jobs, errors) = collect_borrowed_patches(&injections, &config);
        let dump = dump(&patches, &anim_data, &anim_set, &errors);
        assert_eq!(dump.matches("/flags").count(), 1, "{dump}");
        let of_fnis = usize::from(creature == "dwarvenspider");
        assert_eq!(dump.lines().filter(|line| line.trim() == "FNISDefault").count(), of_fnis, "{dump}");
    }
}

/// The creature as the second actor, in the state machine of its kill moves. See `list::paired::creature`.
#[test]
fn snapshot_kill_move_of_a_creature() {
    check("kill_move_creature", "km -D3.5,Tsound.play/1.5 sample_kill sample_kill.hkx\n", "troll");
}

#[test]
fn snapshot_paired_of_a_creature() {
    check("paired_creature", "pa -D2.0 sample_pair sample_pair.hkx\n", "troll");
}

/// A state of its own beside that of the kill moves of the game.
#[test]
fn snapshot_kill_move_of_a_falmer() {
    check("kill_move_falmer", "km -D3.5,Tsound.play/1.5 sample_kill sample_kill.hkx\n", "falmer");
}

/// The same in `quadrupedbehavior`. The master has only the events.
#[test]
fn snapshot_paired_of_a_quadruped() {
    check("paired_quadruped", "pa -D2.0,Tsound.play/1.5 sample_pair sample_pair.hkx\n", "bear");
}

/// A creature without kill moves in the game: an error.
#[test]
fn a_kill_move_of_an_unknown_creature_is_an_error() {
    let dump = generated("km -D3.5 sample_kill sample_kill.hkx\n", "chicken");
    assert!(dump.contains("# error "), "{dump}");
}

#[test]
fn snapshot_anim_object() {
    check("anim_object", "o -a,Tsound.play/4.5 sample_eat sample_eat.hkx _AnimObjectBread\n", "character");
}

#[test]
fn snapshot_sequenced() {
    check(
        "sequenced",
        "s -a,Tsound.play/1.7 sample_first sample_first.hkx\n+ sample_second sample_second.hkx\n+ -a sample_last sample_last.hkx\n",
        "character",
    );
}

#[test]
fn snapshot_offset_arm() {
    check("offset_arm", "ofa -a,o sample_drink sample_drink.hkx _AnimObjectMead\n", "character");
}

#[test]
fn snapshot_offset_arm_with_options() {
    check(
        "offset_arm_options",
        "ofa -a,o,B1.5 sample_eat sample_eat.hkx _AnimObjectMead _AnimObjectBread\n",
        "character",
    );
}

#[test]
fn snapshot_chair() {
    check(
        "chair",
        "ch -o,Tsound.play/2.4 sample_sit sample_sit.hkx _AnimObjectStew\n+ dummy2 sample_sit2.hkx\n+ dummy3 sample_sit3.hkx\n+ dummy4 sample_sit4.hkx\n",
        "character",
    );
}

/// It would patch `mt_behavior` of the 3rd person `character`, which is not theirs.
#[test]
fn a_chair_is_only_of_the_third_person() {
    let chair = "ch sample_sit sample_sit.hkx\n+ d2 sample_sit2.hkx\n+ d3 sample_sit3.hkx\n+ d4 sample_sit4.hkx\n";
    for behavior_object in ["draugr", "character/_1stperson"] {
        let dump = generated(chair, behavior_object);
        assert!(dump.contains("# error ") && dump.contains("furniture(fu, fuo, ch)"), "{dump}");
        assert!(!dump.contains("mt_behavior"), "{dump}");
    }
}

#[test]
fn snapshot_furniture() {
    check(
        "furniture",
        "fu -a sample_enter sample_enter.hkx\n+ -Tsound.play/1.5 sample_loop sample_loop.hkx\n+ -a sample_exit sample_exit.hkx\n",
        "character",
    );
}

#[test]
fn snapshot_furniture_with_anim_objects() {
    check(
        "furniture_objects",
        "fuo -a,o sample_enter sample_enter.hkx _AnimObjectMead\n+ -o sample_loop sample_loop.hkx _AnimObjectMead\n+ -a,o sample_exit sample_exit.hkx _AnimObjectMead\n",
        "character",
    );
}

#[test]
fn snapshot_furniture_with_options() {
    check(
        "furniture_options",
        "fu -a,AVSampleOn sample_enter sample_enter.hkx\n+ -o,B1.2,AVISampleOff sample_loop sample_loop.hkx _AnimObjectMead _AnimObjectBread\n+ -a sample_exit sample_exit.hkx\n",
        "character",
    );
}

#[test]
fn snapshot_paired() {
    check(
        "paired",
        "pa -o,D3.466667,Tnpcsoundplay.npckillchop/2.555,T2_killactor/3.333 sample_hug sample_hug.hkx AnimObjectSword/1 AnimObjectAxe/2\n",
        "character",
    );
}

#[test]
fn snapshot_kill_move() {
    check(
        "kill_move",
        "km -o,D6.266666,TSoundPlay.NPCKillClutch/0.900,TNPCHitFrame/4.633,T2_KillActor/5.867 sample_kill sample_kill.hkx AnimObjectSword/1\n",
        "character",
    );
}

#[test]
fn snapshot_all_in_one_list() {
    check(
        "all_in_one_list",
        "Version V1.0\n\
AnimVar SampleBool BOOL 1\n\
b sample_idle sample_idle.hkx\n\
o sample_eat sample_eat.hkx _AnimObjectBread\n\
s sample_first sample_first.hkx\n+ sample_last sample_last.hkx\n\
ofa -a,o sample_drink sample_drink.hkx _AnimObjectMead\n\
ch sample_sit sample_sit.hkx\n+ dummy2 sample_sit2.hkx\n+ dummy3 sample_sit3.hkx\n+ dummy4 sample_sit4.hkx\n\
fu -a sample_enter sample_enter.hkx\n+ sample_loop sample_loop.hkx\n+ -a sample_exit sample_exit.hkx\n\
pa -D3.4,Tsample_trigger/1.0 sample_hug sample_hug.hkx\n\
km -D6.2 sample_kill sample_kill.hkx\n",
        "character",
    );
}

/// What FNIS itself writes, read from its output for real mods. The snapshots pin everything, but do not say
/// which of it is known to be right.
mod as_fnis {
    use super::*;

    /// What comes after `key` in a dump, searched after each of `anchors` in turn. e.g. `3` of `stateId: 3`
    #[track_caller]
    fn value<'d>(dump: &'d str, anchors: &[&str], key: &str) -> &'d str {
        let rest = anchors.iter().chain([&key]).fold(dump, |rest, anchor| {
            rest.split_once(anchor).unwrap_or_else(|| panic!("no `{anchor}` of {anchors:?} {key}")).1
        });
        rest.split([',', '\n', ' ', '}']).next().unwrap()
    }

    /// Else FNIS Flyer does not move in the game. Its scripts send the event as it is in the list.
    #[test]
    fn the_clips_of_fnis_flyer_have_its_namespace_in_front_but_not_its_events() {
        let list = "b FNISfl_ToggleACon_Fwd FNISfl_Fwd1_acon.hkx\nMD 1.5 0 30 0\n";
        let injections = [injection(list, "character", "FNISFlyer")];
        let config = Config::default();
        let (patches, anim_data, anim_set, _jobs, errors) = collect_borrowed_patches(&injections, &config);
        let dump = dump(&patches, &anim_data, &anim_set, &errors);

        assert!(dump.lines().any(|line| line.trim() == "FNISfl_ToggleACon_Fwd"), "{dump}");
        assert!(!dump.contains("FNISFlyer_FNISfl_ToggleACon_Fwd"), "{dump}");
        assert_eq!(value(&dump, &["AddClip(Clip {"], "name: "), "\"FNISFlyer_FNISfl_Fwd1_acon\"");
    }

    #[test]
    fn a_motion_is_of_the_clip_named_by_its_file() {
        let dump = generated("b sample_event other_file.hkx\nMD 1.5 0 30 0\n", "character");
        assert_eq!(value(&dump, &["AddClip(Clip {"], "name: "), "\"Sample_other_file\"");
    }

    #[test]
    fn the_directory_of_a_file_stays_in_the_name_of_its_clip() {
        let clip = |file: &str| {
            let dump = generated(&format!("b sample_event {file}\nMD 1.5 0 30 0\n"), "character");
            value(&dump, &["AddClip(Clip {"], "name: ").to_owned()
        };
        // `\\`: the dump escapes it.
        assert_eq!(clip(r"sub\run.hkx"), r#""Sample_sub\\run""#);
        assert_eq!(clip(r"..\run.HKX"), r#""Sample_..\\run""#);
    }

    #[test]
    fn the_plain_event_of_a_pair_is_the_npcs() {
        for (kind, transitions) in [("km", "#0789"), ("pa", "#0725")] {
            let dump = generated(&format!("{kind} -D6.2 sample sample.hkx\n"), "character");
            let goes_to = |event: &str| value(&dump, &[&format!("seq {transitions}/"), event], "toStateId: ");
            let state_of = |role: &str| value(&dump, &[&format!("name: {role}_FNIS{kind}")], "stateId: ");

            assert_eq!(goes_to("$eventID[sample]$"), state_of("NPC"), "{kind}");
            assert_eq!(goes_to("$eventID[pa_sample]$"), state_of("Player"), "{kind}");
        }
    }

    #[test]
    fn an_offset_arm_animation_is_a_state_of_both_arms() {
        let dump = generated("ofa sample sample.hkx\n", "character");
        for (arm, transitions, state) in [("#5138", "#4038", "Right"), ("#5183", "#5141", "Left")] {
            let index = value(&dump, &[&format!("seq {arm}/"), "push ["], "    ");
            let state_id = value(&dump, &[&format!("one {index}\n")], "stateId: ");

            assert!(value(&dump, &[&format!("one {index}\n")], "name: ").starts_with(&format!("FNIS_{state}Offset")));
            assert_eq!(value(&dump, &[&format!("seq {transitions}/")], "toStateId: "), state_id, "{state}");
        }
    }

    /// The enter events, the exit events and the triggers of the clip of an animation of furniture.
    #[track_caller]
    fn events_of<'d>(dump: &'d str, animation: &str) -> [Vec<&'d str>; 3] {
        let state = format!("name: {animation}\n");
        let head = dump.split_once(&state).unwrap_or_else(|| panic!("no {animation}")).0;
        let state = &head[head.rfind("one ").unwrap()..];
        let clip = value(dump, &[&format!("animationName: Animations\\Sample\\{animation}.hkx\n")], "triggers: ");

        let ids = |class: &str| {
            let Some((_, rest)) = dump.split_once(&format!("one {class}\n")) else {
                return vec![];
            };
            let class = rest.split("\none ").next().unwrap();
            class.split("{id: ").skip(1).map(|id| id.split(',').next().unwrap()).collect()
        };
        [ids(value(state, &[], "enterNotifyEvents: ")), ids(value(state, &[], "exitNotifyEvents: ")), ids(clip)]
    }

    /// `ZazPoleDance` and others: only the animation in the middle has an object.
    #[test]
    fn furniture_shows_the_object_of_one_animation_only_in_it() {
        let list = "fu -a start start.hkx\n+ -o loop loop.hkx _AnimObjectMead\n+ -a end end.hkx\n";
        let dump = generated(list, "character");

        assert_eq!(events_of(&dump, "start"), [vec!["20"], vec!["165", "14"], vec!["$eventID[loop]$"]]);
        assert_eq!(events_of(&dump, "loop"), [vec!["393", "394"], vec!["165"], vec![]]);
        assert_eq!(events_of(&dump, "end"), [vec![], vec!["165", "18"], vec!["130", "$eventID[end_DONE]$", "5"]]);
    }

    /// Else the first animation of furniture is cut off as soon as it starts.
    #[test]
    fn furniture_goes_on_when_the_first_animation_ends() {
        let dump = generated("fu -a start start.hkx\n+ loop loop.hkx\n+ -a end end.hkx\n", "character");
        let trigger =
            dump.lines().find(|line| line.contains("triggers: ") && line.contains("$eventID[loop]$")).unwrap();
        assert!(trigger.contains("localTime: -0.300000"), "{trigger}");
        assert!(trigger.contains("relativeToEndOfClip: true"), "{trigger}");
    }

    #[test]
    fn a_negative_trigger_of_furniture_counts_from_the_end() {
        let list = "fu -a start start.hkx\n+ -Tnear_end/-0.5,Tsoon/0.5 loop loop.hkx\n+ -a end end.hkx\n";
        let dump = generated(list, "character");
        let of = |event: &str| value(&dump, &["triggers: ", &format!("$eventID[{event}]$")], "relativeToEndOfClip: ");
        assert_eq!([of("near_end"), of("soon")], ["true", "false"]);
    }

    /// `-ac` is `-ac1` and `-ac0` together, for the second actor of a kill move too.
    #[test]
    fn the_animated_camera_is_on_for_both_actors() {
        let of = |option: &str| generated(&format!("km -{option},D6.2 sample sample.hkx\n"), "character");
        assert_eq!(of("ac"), of("ac1,ac0"));

        let dump = of("ac");
        for (role, enter) in [("Player", "2530"), ("NPC", "2534")] {
            let head = dump.split_once(&format!("name: {role}_FNISkm")).unwrap().0;
            let state = &head[head.rfind("one ").unwrap()..];
            assert_eq!(value(state, &[], "enterNotifyEvents: "), format!("#FNIS_aa_global_auto_gen{enter}"));
            assert_eq!(value(state, &[], "exitNotifyEvents: "), "#FNIS_aa_global_auto_gen2532");
        }
    }

    #[test]
    fn the_animated_camera_is_on_in_furniture() {
        let list = "fu -a,ac start start.hkx\n+ -h loop loop.hkx\n+ -a end end.hkx\n";
        let [enter, exit, _] = events_of(&generated(list, "character"), "start").map(|ids| ids.join(" "));
        assert_eq!((enter.as_str(), exit.as_str()), ("20 461", "18 14 462"));
    }

    /// Else an animation in a BSA is not known to the game.
    #[test]
    fn an_animation_in_a_bsa_is_registered_but_a_known_one_is_not() {
        let registers = |option: &str| {
            let dump = generated(&format!("b -{option} sample sample.hkx\n"), "character");
            dump.lines().any(|line| line.trim() == "Animations\\Sample\\sample.hkx")
        };
        assert_eq!(["a", "bsa", "k"].map(registers), [true, true, false]);
    }

    #[test]
    fn a_kill_move_is_also_in_the_sets_of_bare_hands() {
        let sets = |kind: &str| {
            let dump = generated(&format!("{kind} -D6.2 sample sample.hkx\n"), "character");
            ["H2HDual.txt", "H2HSolo.txt"].map(|set| dump.matches(&format!("EditSet {{ file_name: {set:?}")).count())
        };
        assert_eq!(sets("km"), [2, 2]); // The female and the male.
        assert_eq!(sets("pa"), [0, 0]);
    }

    #[test]
    fn a_motion_is_as_long_as_its_last_md() {
        let duration = |motion: &str| {
            let dump = generated(&format!("b sample sample.hkx\n{motion}"), "character");
            value(&dump, &["AddMotion("], "duration: ").to_owned()
        };
        assert_eq!(duration("MD 1.5 0 30 0\nRD 2.5 90\n"), "\"1.5\"");
    }

    /// Only the behavior of the mod itself has them, from FNIS for modders. `-AV` does not take the type and the value
    /// of such a line either: a variable that `mt_behavior.xml` does not know is `BOOL 0`.
    #[test]
    fn a_declared_variable_changes_nothing() {
        let declared = "AnimVar SampleBool BOOL 1\nAnimVar SampleInt INT32 42\nAnimVar SampleReal REAL 1.5\n";
        let furniture = "fu -a sample_enter sample_enter.hkx\n+ -AVSampleInt sample_loop sample_loop.hkx\n\
+ -a sample_exit sample_exit.hkx\n";

        for list in ["", "b sample sample.hkx\n", furniture] {
            for behavior_object in ["character", "character/_1stperson", "bear"] {
                assert_eq!(
                    generated(&format!("{declared}{list}"), behavior_object),
                    generated(list, behavior_object),
                    "{behavior_object}: {list}"
                );
            }
        }
    }

    #[test]
    fn a_variable_of_furniture_is_a_bool_of_mt_behavior() {
        let list = "AnimVar Sample INT32 7\nfu -a sample_enter sample_enter.hkx\n+ -AVSample sample_loop sample_loop.hkx\n\
+ -a sample_exit sample_exit.hkx\n";
        let dump = generated(list, "character");
        let (master, mt_behavior) = dump.split_once("behaviors/mt_behavior.hkx").unwrap();

        assert!(!master.contains("/variableNames"), "{master}");
        assert!(mt_behavior.contains("/variableNames\n  priority=7 push [\n    Sample\n  ]"), "{mt_behavior}");
        assert_eq!(value(mt_behavior, &["/wordVariableValues"], "value: "), "0");
        assert_eq!(value(mt_behavior, &["/variableInfos"], "type: "), "VARIABLE_TYPE_BOOL");
    }
}

/// `anim_data_key` is written by hand: a wrong one sends the motion of a creature to another one.
#[test]
fn the_animation_data_of_a_behavior_is_of_a_project_in_its_folder() {
    let projects = skyrim_anim_data::projects::vanilla_projects();
    // The rest (`tail`, `caveworm`..) are no actors: the animation data of the game has no project of them.
    for entry in ENTRIES.iter().filter(|entry| entry.base_dir.starts_with("actors/")) {
        let dir = entry.base_dir.replace('/', "\\");
        let of_folder: Vec<String> = projects
            .iter()
            .filter(|project| project.behavior_path.rsplit_once('\\').is_some_and(|(parent, _)| parent == dir))
            .map(|project| format!("{}~1", project.name))
            .collect();
        for key in entry.characters.iter().map(|character| character.anim_data_key) {
            assert!(
                of_folder.iter().any(|known| known == key),
                "{}: {key} is not one of {of_folder:?}",
                entry.behavior_object
            );
        }
    }
}
