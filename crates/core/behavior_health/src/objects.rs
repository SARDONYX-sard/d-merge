//! Finds what is wrong between the objects of a merged behavior. Each patch can be right, and what they make together not.
//!
//! | what                                          | in the game                                 |
//! | --------------------------------------------- | ------------------------------------------- |
//! | a pointer to an object of a wrong class       | it takes the object for what it is not      |
//! | a `stateId` that two states of a machine have | only one of them is used: see below         |
//! | a `toStateId` that no state has               | it crashes once the transition is taken     |
//!
//! # Two states with one `stateId`
//! The game has none, but mods that add to the same machine do. It did not crash with those of real mods, so it is no
//! danger. What it does depends on the states ([`ProblemKind`]):
//!
//! | the states                                     | kind          | e.g.                                        |
//! | ---------------------------------------------- | ------------- | ------------------------------------------- |
//! | play the same, and have no transitions         | `SameContent` | two mods add the dagger that draugrs lack   |
//! | are chosen by a variable, not by a transition  | `OneUnused`   | `startStateId` is bound to `iRightHandType` |
//! | else                                           | `Mixed`       | a dodge of a mod, and a jump of another     |
//!
//! Not here:
//! - A pointer to no object: such a file cannot be written, so that is an error of the merge.
//! - `startStateId`, `toNestedStateId` and `fromNestedStateId` of no state: the game itself and working mods have them.
//!
//! The editor has the same rules, for the text of one mod: `patch_editor_core::editor::ids`.
use fast_hash::{HashMap, HashSet};
use hkx::{Document, ObjId, Object, Value};

/// How bad something is. The worst is the greatest.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    Passed,
    /// The game runs, but not all does what its mod wants.
    Warning,
    /// The game can crash.
    Danger,
}

/// What a problem does in the game.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    /// A pointer or a transition to what is not right.
    #[default]
    Broken,
    /// States with the same `stateId`, that play the same: it does not matter which one is taken.
    SameContent,
    /// States with the same `stateId`, that a variable chooses. The number has a meaning (e.g. `2`: a dagger), so
    /// another number is no way out.
    OneUnused,
    /// States with the same `stateId`, that do different things: one motion can be replaced by the other.
    Mixed,
}

impl ProblemKind {
    #[inline]
    #[must_use]
    pub const fn level(self) -> Level {
        match self {
            Self::Broken => Level::Danger,
            Self::OneUnused | Self::Mixed => Level::Warning,
            Self::SameContent => Level::Passed,
        }
    }
}

/// What is wrong with an object of a behavior.
#[derive(Debug, Default)]
pub struct ObjectProblem {
    pub kind: ProblemKind,
    /// e.g. `#0106 hkbStateMachine: ...`
    pub message: String,
    /// The mods that add or change its objects, by their labels. Empty: none was found.
    pub mods: Vec<String>,
    /// The names of the objects. e.g. `#zcbe$17`
    pub(crate) objects: Vec<String>,
    /// What the patch of the mod to blame has in it, if that is known. e.g. `>3001<`
    pub(crate) written: Option<String>,
}

/// The worst first.
pub(crate) fn problems(document: &Document<'_>) -> Vec<ObjectProblem> {
    let mut found = wrong_pointers(document);
    for (id, object) in document.objects() {
        if object.class.name == "hkbStateMachine" {
            StateMachine::new(document, id, object).check(&mut found);
        }
    }
    found.sort_by_key(|problem| std::cmp::Reverse(problem.kind.level()));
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
        let of_states = self.states.iter().map(|(_, state)| state.get("transitions"));
        let arrays = of_states.chain([self.object.get("wildcardTransitions")]);
        let mut seen: HashSet<ObjId> = HashSet::default(); // States can share an array.
        let mut gone_to: HashSet<i32> = HashSet::default(); // The states that a transition goes to.
        let mut nowhere = Vec::new();
        for (id, array) in arrays.filter_map(|array| target(self.document, array)) {
            if !seen.insert(id) {
                continue;
            }
            gone_to.extend(to_state_ids(self.document, array));
            let mut wrong: Vec<i32> = to_state_ids(self.document, array)
                .filter(|state_id| *state_id >= 0 && !states_by_id.contains_key(state_id)) // `-1`: none
                .collect();
            wrong.sort_unstable();
            wrong.dedup();
            nowhere.extend(wrong.into_iter().map(|state_id| self.no_state(state_id, id)));
        }

        let mut same: Vec<_> = states_by_id.iter().filter(|(_, states)| states.len() > 1).collect();
        same.sort_unstable();
        found.extend(same.into_iter().map(|(state_id, states)| {
            let kind = self.kind_of_same(states, gone_to.contains(state_id));
            self.same_state_id(*state_id, states, kind)
        }));
        found.append(&mut nowhere);
    }

    /// `states`: have the same `stateId`. `is_gone_to`: a transition of the machine goes to it.
    fn kind_of_same(&self, states: &[ObjId], is_gone_to: bool) -> ProblemKind {
        let states = || states.iter().filter_map(|id| self.document.get(*id));
        let generator = |state: &Object<'_>| target(self.document, state.get("generator")).map(|(id, _)| id);
        let has_transitions = |state: &Object<'_>| {
            let array = target(self.document, state.get("transitions"));
            array.is_some_and(|(_, array)| to_state_ids(self.document, array).next().is_some())
        };

        let first = states().next().and_then(generator);
        if states().all(|state| generator(state) == first && !has_transitions(state)) {
            ProblemKind::SameContent
        } else if !is_gone_to && self.is_chosen_by_variable() {
            ProblemKind::OneUnused
        } else {
            ProblemKind::Mixed
        }
    }

    /// Does a variable of the behavior tell the state? e.g. `startStateId` is bound to `iRightHandType`
    fn is_chosen_by_variable(&self) -> bool {
        let is_synced = matches!(self.object.get("syncVariableIndex"), Some(Value::I32(0..) | Value::VariableId(_)));
        is_synced || is_bound(self.document, self.object, "startStateId")
    }

    fn same_state_id(&self, state_id: i32, states: &[ObjId], kind: ProblemKind) -> ObjectProblem {
        let objects: Vec<String> = states.iter().map(|id| self.document.name(*id).to_string()).collect();
        let machine = self.document.name(self.id);
        ObjectProblem {
            kind,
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

/// Does a variable of the behavior set the `field` of the object? See `hkbVariableBindingSet`.
fn is_bound(document: &Document<'_>, object: &Object<'_>, field: &str) -> bool {
    let class = document.schema.find("hkbVariableBindingSetBinding");
    let Some((index, _)) = class.and_then(|class| class.field("memberPath")) else { return false };
    let Some((_, set)) = target(document, object.get("variableBindingSet")) else { return false };
    let Some(Value::Array(bindings)) = set.get("bindings") else { return false };

    bindings.iter().any(|binding| {
        let Value::Struct(fields) = binding else { return false };
        matches!(fields.get(index), Some(Value::String(Some(path))) if path == field)
    })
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

    /// The kind of the only problem of `#m`, whose states `#a` and `#b` both have the `stateId` 2.
    ///
    /// - `machine`: more fields of `#m`. e.g. `<hkparam name="variableBindingSet">#v</hkparam>`, where `#v` binds
    ///   `startStateId`
    /// - `generators`: of `#a` and `#b`. `#g` or `#h`
    fn kind_of_same(machine: &str, generators: [&str; 2]) -> ProblemKind {
        let [a, b] = generators;
        let xml = format!(
            r##"<hkpackfile classversion="8" contentsversion="hk_2010.2.0-r1" toplevelobject="#m"><hksection name="__data__">
<hkobject name="#m" class="hkbStateMachine">
  {machine}<hkparam name="syncVariableIndex">-1</hkparam><hkparam name="states" numelements="3">#a #b #c</hkparam>
</hkobject>
<hkobject name="#a" class="hkbStateMachineStateInfo"><hkparam name="stateId">2</hkparam><hkparam name="generator">{a}</hkparam></hkobject>
<hkobject name="#b" class="hkbStateMachineStateInfo"><hkparam name="stateId">2</hkparam><hkparam name="generator">{b}</hkparam></hkobject>
<hkobject name="#c" class="hkbStateMachineStateInfo"><hkparam name="stateId">0</hkparam></hkobject>
<hkobject name="#t" class="hkbStateMachineTransitionInfoArray"><hkparam name="transitions" numelements="1">
  <hkobject><hkparam name="toStateId">2</hkparam></hkobject>
</hkparam></hkobject>
<hkobject name="#v" class="hkbVariableBindingSet"><hkparam name="bindings" numelements="1">
  <hkobject><hkparam name="memberPath">startStateId</hkparam><hkparam name="variableIndex">0</hkparam></hkobject>
</hkparam></hkobject>
<hkobject name="#g" class="hkbClipGenerator"></hkobject>
<hkobject name="#h" class="hkbClipGenerator"></hkobject>
</hksection></hkpackfile>"##
        );
        let found =
            hkx_io::with_document(xml.as_bytes(), std::path::Path::new("a.xml"), |document| problems(&document));
        let found = found.unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        found[0].kind
    }

    #[test]
    fn states_with_the_same_id_are_judged_by_what_they_do() {
        const BOUND: &str = r##"<hkparam name="variableBindingSet">#v</hkparam>"##;
        const GONE_TO: &str = r##"<hkparam name="wildcardTransitions">#t</hkparam>"##;

        assert_eq!(kind_of_same(BOUND, ["#g", "#g"]), ProblemKind::SameContent, "as the daggers of draugrs");
        assert_eq!(kind_of_same(GONE_TO, ["#g", "#g"]), ProblemKind::SameContent);
        assert_eq!(kind_of_same(BOUND, ["#g", "#h"]), ProblemKind::OneUnused);
        assert_eq!(kind_of_same("", ["#g", "#h"]), ProblemKind::Mixed);
        assert_eq!(kind_of_same(&[BOUND, GONE_TO].concat(), ["#g", "#h"]), ProblemKind::Mixed, "a transition takes it");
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
