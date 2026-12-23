use hkx::{read_xml, write_xml};

use super::*;

const XML: &str = r##"
<hkpackfile classversion="8" contentsversion="hk_2010.2.0-r1" toplevelobject="#0010">
<hksection name="__data__">
<hkobject name="#0010" class="hkRootLevelContainer" signature="0x2772c11e">
    <hkparam name="namedVariants" numelements="1">
        <hkobject>
            <hkparam name="name">graph</hkparam>
            <hkparam name="className">hkbStateMachine</hkparam>
            <hkparam name="variant">#0011</hkparam>
        </hkobject>
    </hkparam>
</hkobject>
<hkobject name="#0011" class="hkbStateMachine" signature="0x816c1dcb">
    <hkparam name="name">Machine</hkparam>
    <hkparam name="states" numelements="2">#0012 #0013</hkparam>
</hkobject>
<hkobject name="#0012" class="hkbStateMachineStateInfo" signature="0xed7f9d0">
    <hkparam name="name">A</hkparam>
</hkobject>
<hkobject name="#0013" class="hkbStateMachineStateInfo" signature="0xed7f9d0">
    <hkparam name="name">B</hkparam>
</hkobject>
<hkobject name="#0014" class="hkbStateMachineTransitionInfoArray" signature="0xe397b11e">
    <hkparam name="transitions" numelements="1">
        <hkobject><hkparam name="eventId">3</hkparam></hkobject>
    </hkparam>
</hkobject>
<hkobject name="#0015" class="hkbBoneWeightArray" signature="0xcd902b77">
    <hkparam name="boneWeights" numelements="3">0.000000 1.000000 2.000000</hkparam>
</hkobject>
<hkobject name="#0016" class="hkbFootIkControlsModifier" signature="0x29b2d4b7">
    <hkparam name="errorOutTranslation">(1.000000 2.000000 3.000000 4.000000)</hkparam>
</hkobject>
</hksection>
</hkpackfile>"##;

fn patcher() -> Patcher<'static> {
    Patcher::new(read_xml(XML).unwrap())
}

/// Applies all edits of a Nemesis patch, as one mod.
fn apply<'a>(patcher: &mut Patcher<'a>, patch: &'a str) -> Vec<PatchError> {
    let patch = parse_nemesis(patch).unwrap_or_else(|error| panic!("{error}"));
    let mut arrays: Vec<(Place<'a>, Vec<_>)> = Vec::new();
    let mut errors = Vec::new();
    for (place, edit) in patch.edits {
        match edit {
            Edit::Object(object) => patcher.set_object(place.into_object_name(), object),
            Edit::Value(value) => errors.extend(patcher.set(&place, value).err()),
            Edit::Array(edit) => match arrays.iter_mut().find(|(other, _)| *other == place) {
                Some((_, edits)) => edits.push(Ranked::new(edit, 0)),
                None => arrays.push((place, vec![Ranked::new(edit, 0)])),
            },
        }
    }
    for (place, edits) in arrays {
        errors.extend(patcher.edit_array(&place, edits));
    }
    errors
}

/// The lines of an object in the XML, without the ignored fields.
fn object_xml(patcher: Patcher<'_>, name: &str) -> String {
    let xml = write_xml(&patcher.into_document()).unwrap();
    let start = xml.find(&format!("<hkobject name=\"{name}\"")).unwrap();
    let end = xml[start..].find("\n\t\t</hkobject>").unwrap();
    xml[start..start + end].to_owned()
}

#[test]
fn a_new_object_can_be_used_before_it_is_added() {
    let mut patcher = patcher();
    let states = r##"<hkobject name="#0011" class="hkbStateMachine" signature="0x816c1dcb">
        <hkparam name="states" numelements="4">
            #0012 #0013
<!-- MOD_CODE ~mod~ OPEN -->
            #mod$1 null
<!-- CLOSE -->
        </hkparam>
    </hkobject>"##;
    let new = r##"<hkobject name="#mod$1" class="hkbStateMachineStateInfo" signature="0xed7f9d0">
        <hkparam name="name">New</hkparam>
        <hkparam name="stateId">7</hkparam>
    </hkobject>"##;
    assert_eq!(apply(&mut patcher, states), []);
    assert!(!patcher.document.check().is_empty(), "#mod$1 is not there yet");
    assert_eq!(apply(&mut patcher, new), []);
    assert!(patcher.document.check().is_empty());
    assert_eq!(patcher.get("#mod$1").unwrap().get("stateId"), Some(&Value::I32(7)));
    assert!(object_xml(patcher, "#0011").contains("#0012 #0013 #mod$1 null"));
}

#[test]
fn a_field_in_an_array_of_structs() {
    let mut patcher = patcher();
    let patch = r##"<hkobject name="#0014" class="hkbStateMachineTransitionInfoArray" signature="0xe397b11e">
        <hkparam name="transitions" numelements="1">
            <hkobject>
<!-- MOD_CODE ~mod~ OPEN -->
                <hkparam name="eventId">$eventID[jump]$</hkparam>
                <hkparam name="flags">FLAG_DISABLE_CONDITION|0x1</hkparam>
<!-- ORIGINAL -->
                <hkparam name="eventId">3</hkparam>
                <hkparam name="flags">0</hkparam>
<!-- CLOSE -->
            </hkobject>
        </hkparam>
    </hkobject>"##;
    assert_eq!(apply(&mut patcher, patch), []);
    let xml = object_xml(patcher, "#0014");
    assert!(xml.contains(r#"<hkparam name="eventId">$eventID[jump]$<"#), "{xml}");
    assert!(xml.contains(r#"<hkparam name="flags">FLAG_DISABLE_CONDITION|1<"#) || xml.contains("|FLAG_"), "{xml}");
}

#[test]
fn numbers_of_vectors_and_arrays() {
    let mut patcher = patcher();
    let vector = r##"<hkobject name="#0016" class="hkbFootIkControlsModifier" signature="0x29b2d4b7">
        <hkparam name="errorOutTranslation">(1.0 2.0
<!-- MOD_CODE ~mod~ OPEN -->
        9.0
<!-- ORIGINAL -->
        3.0
<!-- CLOSE -->
        4.0)</hkparam>
    </hkobject>"##;
    let weights = r##"<hkobject name="#0015" class="hkbBoneWeightArray" signature="0xcd902b77">
        <hkparam name="boneWeights" numelements="3">
<!-- MOD_CODE ~mod~ OPEN -->
<!-- ORIGINAL -->
            0.0
<!-- CLOSE -->
<!-- MOD_CODE ~mod~ OPEN -->
            0.5
<!-- ORIGINAL -->
            1.0
<!-- CLOSE -->
            2.0
<!-- MOD_CODE ~mod~ OPEN -->
            7.0
<!-- CLOSE -->
        </hkparam>
    </hkobject>"##;
    assert_eq!(apply(&mut patcher, vector), []);
    assert_eq!(apply(&mut patcher, weights), []);
    let xml = write_xml(&patcher.into_document()).unwrap();
    assert!(xml.contains("(1.000000 2.000000 9.000000 4.000000)"), "{xml}");
    assert!(xml.contains("0.500000 2.000000 7.000000"), "{xml}");
}

#[test]
fn errors_say_what_is_wrong() {
    let machine = |object: &str, class: &str| Place::field(object.to_owned(), class, "name").unwrap();
    let text = || Value::String(Some("a".into()));
    let mut state = Place::field("#0011", "hkbStateMachine", "states").unwrap();
    state.enter_index(2);
    let cases = [
        (machine("#0099", "hkbStateMachine"), text(), "the template has no such object"),
        (machine("#0012", "hkbStateMachine"), text(), "the object is a `hkbStateMachineStateInfo` in"),
        (state, Value::Named("#0012".into()), "element 2 is not there: the array has 2"),
    ];
    for (place, value, expected) in cases {
        let error = patcher().set(&place, value).unwrap_err().to_string();
        assert!(error.starts_with(expected), "{error}");
        assert!(error.ends_with(&format!("\n  in {place}")), "{error}");
    }

    let place = Place::field("#0011", "hkbStateMachine", "states").unwrap();
    let errors = patcher().edit_array(&place, vec![Ranked::new(ArrayEdit::Remove { range: 1..3 }, 0)]);
    assert!(errors[0].to_string().starts_with("elements 1..3 cannot be removed: the array has 2"));
}

#[test]
fn objects_of_hkx_are_found_by_number() {
    let mut document = read_xml(XML).unwrap();
    let ids: Vec<_> = document.objects().map(|(id, _)| id).collect();
    for (id, number) in ids.iter().zip([106, 90, 12_345]) {
        document.rename(*id, Name::Number(number));
    }
    let patcher = Patcher::new(document);
    for (name, expected) in
        [("#0106", Some(0)), ("#0090", Some(1)), ("#12345", Some(2)), ("#0107", None), ("#+106", None)]
    {
        assert_eq!(patcher.ids.get(name), expected.map(|index: usize| ids[index]), "{name}");
    }
}

#[test]
fn values_as_text() {
    let field = |class: &str, name: &str| {
        let class = hkx::schema::HK2010.find(class).unwrap();
        class.field(name).unwrap().1
    };
    let transitions = field("hkbStateMachineEventPropertyArray", "events");
    let events = hkx_value!([{ "id": 20, "payload": "#0000" }, { "id": "$eventID[a]$", "payload": "#mod$1" }]);
    assert_eq!(
        field_text(transitions, &Value::Array(events.into_elements(transitions))),
        "[{id: 20, payload: null}, {id: $eventID[a]$, payload: #mod$1}]"
    );
    let weights = field("hkbBoneWeightArray", "boneWeights");
    assert_eq!(field_text(weights, &Value::Array(vec![Value::F32(0.5)])), "[0.500000]");
}
