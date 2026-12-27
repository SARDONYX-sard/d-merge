//! Finds what is wrong between the objects of a merged behavior. Each patch can be right, and what they make together not.
//!
//! | what                                          | in the game                                 |
//! | --------------------------------------------- | ------------------------------------------- |
//! | a pointer to an object of a wrong class       | it takes the object for what it is not      |
//! | a `stateId` that two states of a machine have | nobody knows which one is meant             |
//! | a `toStateId` that no state has               | it crashes once the transition is taken     |
//!
//! Not here:
//! - A pointer to no object: such a file cannot be written, so that is an error of the merge.
//! - `startStateId`, `toNestedStateId` and `fromNestedStateId` of no state: the game itself and working mods have them.
//!
//! The editor has the same rules, for the text of one mod: `patch_editor_core::editor::ids`.
use fast_hash::{HashMap, HashSet};
use hkx::{Document, ObjId, Object, Value};

/// What is wrong with an object of a behavior.
#[derive(Debug, Default)]
pub struct ObjectProblem {
    /// e.g. `#0106 hkbStateMachine: ...`
    pub message: String,
    /// The mods that add or change its objects, by their labels. Empty: none was found.
    pub mods: Vec<String>,
    /// The names of the objects. e.g. `#zcbe$17`
    pub(crate) objects: Vec<String>,
    /// What the patch of the mod to blame has in it, if that is known. e.g. `>3001<`
    pub(crate) written: Option<String>,
}

pub(crate) fn problems(document: &Document<'_>) -> Vec<ObjectProblem> {
    let mut found = wrong_pointers(document);
    for (id, object) in document.objects() {
        if object.class.name == "hkbStateMachine" {
            StateMachine::new(document, id, object).check(&mut found);
        }
    }
    found
}

fn wrong_pointers(document: &Document<'_>) -> Vec<ObjectProblem> {
    let problems = document.check().into_iter().filter(|problem| problem.is_error());
    problems
        .map(|problem| ObjectProblem {
            message: problem.to_string(),
            objects: vec![problem.place.object, problem.target],
            ..Default::default()
        })
        .collect()
}

struct StateMachine<'d, 'a> {
    document: &'d Document<'a>,
    id: ObjId,
    object: &'d Object<'a>,
    states: Vec<(ObjId, &'d Object<'a>)>,
}

impl<'d, 'a> StateMachine<'d, 'a> {
    fn new(document: &'d Document<'a>, id: ObjId, object: &'d Object<'a>) -> Self {
        let states = match object.get("states") {
            Some(Value::Array(states)) => states.iter().filter_map(|state| target(document, Some(state))).collect(),
            _ => Vec::new(),
        };
        Self { document, id, object, states }
    }

    fn check(&self, found: &mut Vec<ObjectProblem>) {
        let mut states_by_id: HashMap<i32, Vec<ObjId>> = HashMap::default();
        for &(id, state) in &self.states {
            let Some(&Value::I32(state_id)) = state.get("stateId") else { continue };
            let states = states_by_id.entry(state_id).or_default();
            if !states.contains(&id) {
                states.push(id); // Some lists have a state more than once.
            }
        }
        let mut same: Vec<_> = states_by_id.iter().filter(|(_, states)| states.len() > 1).collect();
        same.sort_unstable();
        found.extend(same.into_iter().map(|(state_id, states)| self.same_state_id(*state_id, states)));

        let of_states = self.states.iter().map(|(_, state)| state.get("transitions"));
        let arrays = of_states.chain([self.object.get("wildcardTransitions")]);
        let mut seen: HashSet<ObjId> = HashSet::default(); // States can share an array.
        for (id, array) in arrays.filter_map(|array| target(self.document, array)) {
            if !seen.insert(id) {
                continue;
            }
            let mut wrong: Vec<i32> = to_state_ids(self.document, array)
                .filter(|state_id| *state_id >= 0 && !states_by_id.contains_key(state_id)) // `-1`: none
                .collect();
            wrong.sort_unstable();
            wrong.dedup();
            found.extend(wrong.into_iter().map(|state_id| self.no_state(state_id, id)));
        }
    }

    fn same_state_id(&self, state_id: i32, states: &[ObjId]) -> ObjectProblem {
        let objects: Vec<String> = states.iter().map(|id| self.document.name(*id).to_string()).collect();
        let machine = self.document.name(self.id);
        ObjectProblem {
            message: format!(
                "{}: have the same stateId {state_id}, in the state machine {machine}",
                objects.join(", ")
            ),
            objects,
            ..Default::default()
        }
    }

    fn no_state(&self, state_id: i32, transitions: ObjId) -> ObjectProblem {
        let transitions = self.document.name(transitions).to_string();
        let machine = self.document.name(self.id);
        ObjectProblem {
            message: format!(
                "{transitions}: goes to the stateId {state_id}, which the state machine {machine} does not have"
            ),
            objects: vec![transitions],
            written: Some(format!(">{state_id}<")),
            ..Default::default()
        }
    }
}

fn target<'d, 'a>(document: &'d Document<'a>, pointer: Option<&Value<'_>>) -> Option<(ObjId, &'d Object<'a>)> {
    let Some(Value::Pointer(Some(id))) = pointer else { return None };
    Some((*id, document.get(*id)?))
}

/// `array`: a `hkbStateMachineTransitionInfoArray`
fn to_state_ids(document: &Document<'_>, array: &Object<'_>) -> impl Iterator<Item = i32> {
    let class = document.schema.find("hkbStateMachineTransitionInfo");
    let index = class.and_then(|class| class.field("toStateId")).map(|(index, _)| index);
    let transitions = match array.get("transitions") {
        Some(Value::Array(transitions)) => transitions.as_slice(),
        _ => &[],
    };
    transitions.iter().filter_map(move |transition| match transition {
        Value::Struct(fields) => match fields.get(index?)? {
            Value::I32(state_id) => Some(*state_id),
            _ => None,
        },
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `#m` with the states `#a` and `#b` that have these ids. `#a` has the transitions `#t` to the state `to`.
    fn messages(state_ids: [i32; 2], to: i32, generator: &str) -> Vec<String> {
        let xml = format!(
            r##"<hkpackfile classversion="8" contentsversion="hk_2010.2.0-r1" toplevelobject="#m"><hksection name="__data__">
<hkobject name="#m" class="hkbStateMachine"><hkparam name="states" numelements="2">#a #b</hkparam></hkobject>
<hkobject name="#a" class="hkbStateMachineStateInfo">
  <hkparam name="stateId">{}</hkparam><hkparam name="transitions">#t</hkparam><hkparam name="generator">#g</hkparam>
</hkobject>
<hkobject name="#b" class="hkbStateMachineStateInfo"><hkparam name="stateId">{}</hkparam></hkobject>
<hkobject name="#t" class="hkbStateMachineTransitionInfoArray"><hkparam name="transitions" numelements="1">
  <hkobject><hkparam name="toStateId">{to}</hkparam></hkobject>
</hkparam></hkobject>
<hkobject name="#g" class="{generator}"></hkobject>
</hksection></hkpackfile>"##,
            state_ids[0], state_ids[1]
        );
        let found =
            hkx_io::with_document(xml.as_bytes(), std::path::Path::new("a.xml"), |document| problems(&document));
        found.unwrap().into_iter().map(|problem| problem.message).collect()
    }

    #[test]
    fn a_right_state_machine_has_no_problem() {
        assert!(messages([0, 1], 1, "hkbClipGenerator").is_empty());
        assert!(messages([0, 1], -1, "hkbClipGenerator").is_empty(), "`-1` is none");
    }

    #[test]
    fn state_ids_are_checked() {
        assert_eq!(
            messages([3, 3], 3, "hkbClipGenerator"),
            ["#a, #b: have the same stateId 3, in the state machine #m"]
        );
        assert_eq!(
            messages([0, 1], 7, "hkbClipGenerator"),
            ["#t: goes to the stateId 7, which the state machine #m does not have"]
        );
    }

    #[test]
    fn the_class_of_a_target_is_checked() {
        let found = messages([0, 1], 1, "hkbTimerModifier");
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(
            found[0].starts_with("#a hkbStateMachineStateInfo.generator -> #g: expected hkbGenerator"),
            "{found:?}"
        );
    }
}
