//! The checks and edits on a real template: the largest, `0_master`.
#![expect(clippy::unwrap_used, reason = "a test")]
use fast_hash as _;
use imara_diff as _;
use nemesis_diff::{objects, validate};

/// `0_master` of the 3rd person.
fn template() -> String {
    std::fs::read_to_string(test_data::xml_template("meshes/actors/character/behaviors/0_master.xml")).unwrap()
}

/// The template itself has no unknown class / field names, no wrong value, and lacks no field (no false positives).
#[test]
fn template_fields_are_known() {
    let template = template();
    let problems: Vec<_> = objects(&template)
        .iter()
        .flat_map(|o| {
            let nemesis_diff::Structure { tags, fields } = nemesis_diff::check_structure(o.text);
            let problems = nemesis_diff::check_fields(o.text).into_iter().chain(nemesis_diff::check_values(o.text));
            tags.into_iter()
                .chain(fields)
                .chain(problems)
                .map(|p| p.message)
                .map(|message| format!("{}: {message}", o.id))
        })
        .collect();
    assert!(problems.is_empty(), "{} problems, e.g. {:?}", problems.len(), &problems[..problems.len().min(5)]);
}

/// Adding an event and a variable to a real template gives patches d-merge's parser accepts.
#[test]
fn an_added_event_and_variable_can_be_read() {
    use nemesis_diff::vars::{VariableType, add_event, add_variable, names};
    let template = template();
    let all = objects(&template);
    let of = |class: &str| all.iter().find(|o| o.class == class).unwrap().text;
    let (string_data, graph_data, value_set) =
        (of("hkbBehaviorGraphStringData"), of("hkbBehaviorGraphData"), of("hkbVariableValueSet"));

    let (s, g) = add_event(string_data, graph_data, "MyEvent").unwrap();
    let (s, g, v) = add_variable(&s, &g, value_set, "myVar", VariableType::Real, 1_045_220_557).unwrap();
    assert_eq!(names(&s, "eventNames").last().copied(), Some("MyEvent"));
    assert_eq!(names(&s, "variableNames").last().copied(), Some("myVar"));

    // string / graph data: the event and the variable arrays; value set: the value.
    for (original, edited, blocks) in [(string_data, &s, 2), (graph_data, &g, 2), (value_set, &v, 1)] {
        let patch = nemesis_diff::object_patch("mymod", original, edited).unwrap();
        validate(&patch).unwrap_or_else(|e| panic!("{e}\n{patch}"));
        assert_eq!(patch.matches("<!-- CLOSE -->").count(), blocks, "{patch}");
    }
}

/// The template's own pointers all point to objects of the right class (no false positives).
#[test]
fn template_pointers_are_valid() {
    let template = template();
    let all = objects(&template);
    let classes: fast_hash::HashMap<&str, &str> = all.iter().map(|o| (o.id, o.class)).collect();
    let class_of = |id: &str| classes.get(id).copied();
    let problems: Vec<_> = all
        .iter()
        .flat_map(|o| {
            nemesis_diff::schema::check_pointers(o.text, "", &class_of)
                .into_iter()
                .map(|p| format!("{}: {}", o.id, p.message))
        })
        .collect();
    assert!(problems.is_empty(), "{} problems, e.g. {:?}", problems.len(), &problems[..problems.len().min(5)]);
}
