//! Which edits a patch file has. `check` compares them as text: the place, the edit and its values.
use super::*;
use crate::{element_text, field_text, object_text};

fn edits(text: &str) -> Vec<String> {
    let patch = parse_nemesis(text).unwrap_or_else(|error| panic!("{error}"));
    let to_text = |(place, edit): &(Place<'_>, Edit<'_>)| {
        let list = |values: &[Value<'_>]| {
            let field = place.innermost_field().unwrap();
            values.iter().map(|value| element_text(field, value)).collect::<Vec<_>>().join(", ")
        };
        match edit {
            Edit::Object(object) => format!("{place} = {}", object_text(object)),
            Edit::Value(Value::F32(number)) => format!("{place} = {number}"),
            Edit::Value(value) => format!("{place} = {}", field_text(place.innermost_field().unwrap(), value)),
            Edit::Array(ArrayEdit::Replace { range, values }) => format!("{place} {range:?} = {}", list(values)),
            Edit::Array(ArrayEdit::Remove { range }) => format!("{place} {range:?} removed"),
            Edit::Array(ArrayEdit::Insert { at, values }) => format!("{place} at {at} + {}", list(values)),
            Edit::Array(ArrayEdit::Push { values }) => format!("{place} + {}", list(values)),
        }
    };
    patch.edits.iter().map(to_text).collect()
}

/// `fields`: with `[` for `MOD_CODE`, `|` for `ORIGINAL` and `]` for `CLOSE`, each on its own line.
fn object(class: &str, fields: &str) -> String {
    let lines = fields.lines().map(|line| match line.trim() {
        "[" => "<!-- MOD_CODE ~mod~ OPEN -->",
        "|" => "<!-- ORIGINAL -->",
        "]" => "<!-- CLOSE -->",
        _ => line,
    });
    let fields = lines.collect::<Vec<_>>().join("\r\n");
    format!("\t\t<hkobject name=\"#0009\" class=\"{class}\" signature=\"0x0\">\r\n{fields}\r\n\t\t</hkobject>\r\n")
}

#[track_caller]
fn check(class: &str, fields: &str, expected: &[&str]) {
    let expected: Vec<String> = expected.iter().map(|edit| format!("#0009/{class}/{edit}")).collect();
    assert_eq!(edits(&object(class, fields)), expected);
}

#[track_caller]
fn check_error(class: &str, fields: &str, expected: &str) {
    let error = parse_nemesis(&object(class, fields)).unwrap_err().to_string();
    assert!(error.contains(expected), "{error}");
}

#[test]
fn a_field_is_replaced() {
    check(
        "hkbProjectData",
        r#"
            <hkparam name="worldUpWS">(0.000000 0.000000 1.000000 0.000000)</hkparam>
        [
            <hkparam name="stringData">$id</hkparam>
        |
            <hkparam name="stringData">#0009</hkparam>
        ]
            <hkparam name="defaultEventMode">EVENT_MODE_IGNORE_FROM_GENERATOR</hkparam>"#,
        &["stringData = $id"],
    );
}

/// The parser before this one lost all but the first field.
#[test]
fn every_field_of_a_block_is_read() {
    check(
        "hkbStateMachine",
        r##"
        [
            <hkparam name="startStateId">$variableID[a b]$</hkparam>
            <hkparam name="wrapAroundStateId">true</hkparam>
            <hkparam name="name"> a &lt;b&gt;</hkparam>
        |
            <hkparam name="startStateId">0</hkparam>
        ]"##,
        &["startStateId = $variableID[a b]$", "wrapAroundStateId = true", "name =  a &lt;b&gt;"],
    );
}

#[test]
fn a_new_object_is_one_edit() {
    let text = r##"<hkobject name="#aaaa$1" class="hkbStringEventPayload" signature="0xed04256a">
        <hkparam name="data">Hello</hkparam>
    </hkobject>"##;
    assert_eq!(edits(text), ["#aaaa$1 = hkbStringEventPayload {data: Hello}"]);
}

/// The indexes are those of the template, whatever is added before. All blocks of an array are kept.
#[test]
fn blocks_of_one_array() {
    check(
        "hkbProjectStringData",
        r#"
            <hkparam name="characterFilenames" numelements="9">
                <hkcstring>0</hkcstring>
        [
                <hkcstring>a</hkcstring>
                <hkcstring>b</hkcstring>
        ]
                <hkcstring>1</hkcstring>
                <hkcstring>2</hkcstring>
        [
        |
                <hkcstring>3</hkcstring>
                <hkcstring>4</hkcstring>
        ]
        [
                <hkcstring>c</hkcstring>
        |
                <hkcstring>5</hkcstring>
        ]
                <hkcstring>6</hkcstring>
        [
                <hkcstring>d</hkcstring>
        ]
            </hkparam>"#,
        &[
            "characterFilenames at 1 + a, b",
            "characterFilenames 3..5 removed",
            "characterFilenames 5..6 = c",
            "characterFilenames + d",
        ],
    );
}

#[test]
fn a_replace_can_shrink_or_grow() {
    let weights = |fields: &str, expected: &[&str]| check("hkbBoneWeightArray", fields, expected);
    weights(
        r#"<hkparam name="boneWeights" numelements="4">
        [
            0.5
        |
            1.0 2.0 3.0
        ]
            4.0
            </hkparam>"#,
        &["boneWeights 0..3 = 0.500000"],
    );
    weights(
        r#"<hkparam name="boneWeights" numelements="4">
        [
            0.5 0.6
        |
            1.0
        ]
            4.0
        [
            0.7 0.8
        |
            2.0
        ]
            </hkparam>"#,
        &[
            "boneWeights 0..1 = 0.500000",
            "boneWeights at 1 + 0.600000",
            "boneWeights 2..3 = 0.700000",
            "boneWeights + 0.800000",
        ],
    );
}

#[test]
fn elements_that_are_structs() {
    check(
        "hkRootLevelContainer",
        r##"
            <hkparam name="namedVariants" numelements="3">
        [
                <hkobject>
                    <hkparam name="name">new</hkparam>
                </hkobject>
        |
                <hkobject>
                    <hkparam name="name">old</hkparam>
                </hkobject>
                <hkobject>
                    <hkparam name="name">old</hkparam>
                </hkobject>
        ]
                <hkobject>
        [
                    <hkparam name="name">a</hkparam>
        |
                    <hkparam name="name">hkbProjectData</hkparam>
        ]
                    <hkparam name="className">hkbProjectData</hkparam>
        [
                    <hkparam name="variant">#0011</hkparam>
        |
                    <hkparam name="variant">#0010</hkparam>
        ]
                </hkobject>
            </hkparam>"##,
        &[
            "namedVariants 0..2 = {name: new, className: &#9216;, variant: null}",
            "namedVariants/[2]/name = a",
            "namedVariants/[2]/variant = #0011",
        ],
    );
}

/// `numelements="0"` in the template: all elements are added, so that several mods can do it.
#[test]
fn an_array_that_was_empty_is_a_push() {
    let class = "hkbBoneWeightArray";
    let expected = ["boneWeights + 0.500000, 1.000000"];
    check(
        class,
        r#"
        [
            <hkparam name="boneWeights" numelements="2">
                0.500000 1.000000
            </hkparam>
        |
            <hkparam name="boneWeights" numelements="0"></hkparam>
        ]"#,
        &expected,
    );
    // Not XML, but this is how Nemesis writes it. e.g. `Precision Creatures`
    check(
        class,
        r#"
            <hkparam name="boneWeights" numelements="0"></hkparam>
        [
                0.500000 1.000000
            </hkparam>
        ]"#,
        &expected,
    );
    check(
        class,
        r#"
        [
            <hkparam name="boneWeights" numelements="1">
                0.500000
            </hkparam>
        |
            <hkparam name="boneWeights" numelements="1">
                1.000000
            </hkparam>
        ]"#,
        &["boneWeights = [0.500000]"],
    );
}

/// e.g. `ADXP MCO`
#[test]
fn a_block_after_an_empty_array_can_be_the_next_field() {
    check(
        "hkbStateMachineStateInfo",
        r##"
            <hkparam name="listeners" numelements="0"></hkparam>
        [
            <hkparam name="enterNotifyEvents">#amco$17</hkparam>
        |
            <hkparam name="enterNotifyEvents">null</hkparam>
        ]
            <hkparam name="exitNotifyEvents">null</hkparam>"##,
        &["enterNotifyEvents = #amco$17"],
    );
}

#[test]
fn a_block_can_be_the_start_tag_or_the_text_alone() {
    check(
        "hkbBoneWeightArray",
        r#"
        [
            <hkparam name="boneWeights" numelements="2">
        |
            <hkparam name="boneWeights" numelements="1">
        ]
                1.0
        [
                2.0
        ]
            </hkparam>"#,
        &["boneWeights + 2.000000"],
    );
    check(
        "hkbStateMachine",
        r#"
            <hkparam name="startStateId">
        [
            5
        |
            0
        ]
            </hkparam>
            <hkparam name="startStateMode">
        [
            START_STATE_MODE_SYNC
        |
            START_STATE_MODE_DEFAULT
        ]
            </hkparam>"#,
        &["startStateId = 5", "startStateMode = START_STATE_MODE_SYNC"],
    );
}

#[test]
fn numbers_of_a_vector_are_changed_alone() {
    check(
        "hkbProjectData",
        r#"
            <hkparam name="worldUpWS">(0.000000 0.000000
        [
            -1.#IND00 5
        |
            1.000000 0.000000
        ]
            )</hkparam>"#,
        &["worldUpWS/z = NaN", "worldUpWS/w = 5"],
    );
}

/// As `Dodge MCO` has them. The end of the block comes right after the last number.
#[test]
fn vectors_without_brackets_are_elements() {
    check(
        "hkbVariableValueSet",
        r#"
            <hkparam name="quadVariableValues" numelements="1">
        [
            1.0
            2.0
            3.0
            4.0
        |
            (0.000000 0.000000 0.000000 0.000000)
        ]
            </hkparam>"#,
        &["quadVariableValues 0..1 = (1.000000 2.000000 3.000000 4.000000)"],
    );
}

#[test]
fn wrong_field_names_of_ragdoll_listeners() {
    check(
        "BSRagdollContactListenerModifier",
        r##"
            <hkparam name="event">
                <hkobject>
        [
                    <hkparam name="id">4294967295</hkparam>
        |
                    <hkparam name="id">100</hkparam>
        ]
                    <hkparam name="payload">null</hkparam>
                </hkobject>
            </hkparam>
            <hkparam name="anotherBoneIndex">#2520</hkparam>"##,
        &["contactEvent/id = -1"],
    );
}

#[test]
fn errors() {
    let class = "hkbStateMachineStateInfo";
    check_error(
        class,
        r#"<hkparam name="nam">a</hkparam>"#,
        "has no field `nam`. Expected one of `variableBindingSet`",
    );
    check_error(class, "[\n<hkparam name=\"stateId\">a</hkparam>\n]", "expected hkInt32");
    check_error(class, "[\n<hkparam name=\"stateId\">1</hkparam>", "has no `<!-- CLOSE -->`");
    check_error(class, "[\n<hkparam name=\"stateId\">1\n]\n</hkparam>", "must have whole fields");
    check_error(class, "[\n[\n]\n]", "has no `<!-- CLOSE -->`");
    check_error(
        class,
        r#"<hkparam name="listeners" numelements="1"><hkparam name="name">a</hkparam></hkparam>"#,
        "expected",
    );
    check_error("hkbNothing", "", "unknown class `hkbNothing`");

    let new = object(class, "[\n]").replace("#0009", "#mod$1");
    assert!(parse_nemesis(&new).unwrap_err().to_string().contains("is not in the template"));
}

/// Else the lines for both cases would be taken, as other comments are skipped.
#[test]
fn a_condition_is_an_error() {
    const NO_MEANING: &str = "`CONDITION` has no meaning in a patch";
    let class = "hkbStateMachineStateInfo";

    check_error(
        class,
        r#"<!-- CONDITION START ^o^ -->
<hkparam name="stateId">1</hkparam>
<!-- CONDITION -->
<hkparam name="stateId">2</hkparam>
<!-- CONDITION END -->"#,
        NO_MEANING,
    );
    // Also where nothing is read: the lines after `ORIGINAL`.
    check_error(
        class,
        "[\n<hkparam name=\"stateId\">1</hkparam>\n<!-- ORIGINAL -->\n<!-- condition end -->\n]",
        NO_MEANING,
    );
    check(class, "<!-- CONDITIONAL is another word -->", &[]);
}

/// Whatever is cut off, the parser ends, and it does not panic.
#[test]
fn a_cut_patch_is_an_error() {
    let text = object(
        "hkbProjectStringData",
        "<hkparam name=\"characterFilenames\" numelements=\"2\">\n[\n<hkcstring>é</hkcstring>\n|\n<hkcstring>b</hkcstring>\n]\n</hkparam>",
    );
    for (end, _) in text.trim_end().char_indices() {
        assert!(parse_nemesis(&text[..end]).is_err(), "{end}");
    }
}
