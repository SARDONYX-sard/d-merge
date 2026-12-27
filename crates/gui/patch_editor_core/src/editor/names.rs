//! What the panels and the completion know about a behavior: its events, variables and
//! the pointers between its objects. Kept up to date object by object.
//!
//! e.g., typing in `#0106` re-reads that one object; `hkbBehaviorGraphStringData`, which holds the
//! event and variable names, `hkbBehaviorGraphData`, which holds the variable types, and
//! `hkbVariableValueSet`, which holds their initial values, are only parsed again when they are the
//! object that changed.

use std::rc::Rc;

use fast_hash::HashMap;
use nemesis_diff::vars;

use crate::{
    tree::Graph,
    vars_edit::{GRAPH_DATA, VALUE_SET},
    workspace::{Behavior, STRING_DATA},
};

/// The [`Names`] of the behaviors asked for, each kept up to date object by object.
///
/// ```text
/// cache.changed(0, "#0106")    an object of behavior 0 was edited, added or deleted: only it is read again
/// cache.get(0, &behavior)      the names of behavior 0: built, or the changes taken in
/// cache.reset()                the behaviors themselves changed (loaded, closed): built again
/// ```
/// Asked for every frame: an `Rc`, so the thousands of strings are not copied each time.
///
/// Of each behavior, not of the last one only: two editor groups ask for two behaviors in every frame,
/// and to build the names of one reads all of its objects.
#[derive(Debug, Default)]
pub struct NamesCache {
    /// By the behavior's index.
    of: HashMap<usize, Cached>,
}

#[derive(Debug)]
struct Cached {
    names: Rc<Names>,
    /// Objects changed since `names` last looked.
    changed: Vec<String>,
}

impl NamesCache {
    /// The names of behavior `index` (`behavior`), with the changes since the last call taken in.
    pub fn get(&mut self, index: usize, behavior: &Behavior) -> Rc<Names> {
        let build = || Cached { names: Rc::new(Names::new(behavior)), changed: Vec::new() };
        let Cached { names, changed } = self.of.entry(index).or_insert_with(build);
        if !changed.is_empty() {
            Rc::make_mut(names).apply_changes(behavior, changed);
            changed.clear();
        }
        Rc::clone(names)
    }

    /// Object `id` of behavior `index` was edited, added or deleted.
    pub fn changed(&mut self, index: usize, id: &str) {
        // Not built yet: it will be, with the change.
        let Some(Cached { changed, .. }) = self.of.get_mut(&index) else { return };
        if !changed.iter().any(|changed| changed == id) {
            changed.push(id.to_owned());
        }
    }

    /// Built again on the next [`Self::get`].
    pub fn reset(&mut self) {
        self.of.clear();
    }
}

/// See the module docs.
#[derive(Debug, Clone, Default)]
pub struct Names {
    pub events: Vec<String>,
    pub variables: Vec<String>,
    /// The type of each variable by index, e.g. `REAL`.
    pub variable_types: Vec<Box<str>>,
    /// The initial value of each variable by index, as written: see [`vars::VariableType::show`].
    ///
    /// e.g. `1045220557` (`0.2` of a `REAL`)
    pub variable_words: Vec<i64>,
    /// `events` and `variables` with those of the referenced mods: what can be used, while only the
    /// others can be edited.
    pub usable_events: Vec<String>,
    pub usable_variables: Vec<String>,
    /// How many of each the template has (the rest are this mod's).
    pub template_events: usize,
    pub template_variables: usize,
    pub graph: Graph,
}

impl Names {
    pub fn new(behavior: &Behavior) -> Self {
        let mut names = Self { graph: Graph::new(behavior), ..Self::default() };
        if let Some(id) = behavior.object_of_class(STRING_DATA) {
            let template = behavior.template_object(id).map(|o| o.text).unwrap_or_default();
            names.template_events = vars::names(template, "eventNames").len();
            names.template_variables = vars::names(template, "variableNames").len();
            names.read_names(behavior.text(id).unwrap_or_default());
        }
        names.read_usable(behavior);
        if let Some(id) = behavior.object_of_class(GRAPH_DATA) {
            names.read_types(behavior.text(id).unwrap_or_default());
        }
        if let Some(id) = behavior.object_of_class(VALUE_SET) {
            names.variable_words = vars::word_values(behavior.text(id).unwrap_or_default());
        }
        names
    }

    /// Takes in the objects with these ids, which changed since the last call.
    pub fn apply_changes(&mut self, behavior: &Behavior, changed: &[String]) {
        for id in changed {
            let object = behavior.object_text(id);
            self.graph.update(id, object);
            match object {
                Some(object) if object.class == STRING_DATA => self.read_names(object.text),
                Some(object) if object.class == GRAPH_DATA => self.read_types(object.text),
                Some(object) if object.class == VALUE_SET => self.variable_words = vars::word_values(object.text),
                _ => {}
            }
        }
        self.read_usable(behavior);
        self.graph.finish_updates();
    }

    fn read_usable(&mut self, behavior: &Behavior) {
        self.usable_events.clone_from(&self.events);
        self.usable_events.extend_from_slice(&behavior.ref_events);
        self.usable_variables.clone_from(&self.variables);
        self.usable_variables.extend_from_slice(&behavior.ref_variables);
    }

    fn read_types(&mut self, graph_data: &str) {
        self.variable_types = vars::variable_types(graph_data).into_iter().map(Box::from).collect();
    }

    fn read_names(&mut self, string_data: &str) {
        self.events = vars::names(string_data, "eventNames").into_iter().map(str::to_owned).collect();
        self.variables = vars::names(string_data, "variableNames").into_iter().map(str::to_owned).collect();
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    /// Added with the panel or typed into the object: the list has it.
    #[test]
    #[ignore = "needs the template of the repository's resource"]
    fn an_added_event_is_listed() {
        let path = Path::new("../../../resource/assets/templates/meshes/actors/character/behaviors/0_master.hkx");
        let mut behavior = Behavior::open(path).unwrap();
        let mut names = Names::new(&behavior);
        let before = names.events.len();
        let string_data = behavior.object_of_class(STRING_DATA).unwrap().to_owned();
        let graph_data = behavior.object_of_class(GRAPH_DATA).unwrap().to_owned();

        let (string_text, graph_text) =
            vars::add_event(behavior.text(&string_data).unwrap(), behavior.text(&graph_data).unwrap(), "myEvent")
                .unwrap();
        behavior.set_text(&string_data, &string_text);
        behavior.set_text(&graph_data, &graph_text);
        names.apply_changes(&behavior, &[string_data.clone(), graph_data]);
        assert_eq!(names.events.len(), before + 1);
        assert_eq!(names.events.last().map(String::as_str), Some("myEvent"));

        let typed = string_text.replace(
            "<hkcstring>myEvent</hkcstring>",
            "<hkcstring>myEvent</hkcstring>\n\t\t\t\t<hkcstring>typed</hkcstring>",
        );
        behavior.set_text(&string_data, &typed);
        names.apply_changes(&behavior, &[string_data]);
        assert_eq!(names.events.last().map(String::as_str), Some("typed"));
    }
}
