//! The projects of a file, which are read when they are needed.

use std::fmt;

use fast_hash::RandomState;
use indexmap::IndexMap;
use serde::{Serialize, Serializer};

use crate::{Result, Str};

/// What a file has for a project.
pub trait Project<'a>: Default {
    /// Reads its text in the file.
    ///
    /// # Errors
    /// The text is not such a project.
    fn read_text(text: &'a str) -> Result<Self>;
}

/// The projects of a file by their folder in a Nemesis patch, e.g. `DefaultMale~1`.
#[derive(Debug, Clone, PartialEq)]
pub struct Projects<'a, T> {
    /// All of the template, in its order. This is what is written of those that are not opened.
    texts: IndexMap<Str<'a>, &'a str, RandomState>,
    /// Those that a merge needs, and new ones. The index of one never changes.
    pub opened: IndexMap<Str<'a>, T, RandomState>,
}

impl<T> Default for Projects<'_, T> {
    fn default() -> Self {
        Self { texts: IndexMap::default(), opened: IndexMap::default() }
    }
}

/// All are opened.
impl<'a, T> FromIterator<(Str<'a>, T)> for Projects<'a, T> {
    fn from_iter<I: IntoIterator<Item = (Str<'a>, T)>>(projects: I) -> Self {
        Self { texts: IndexMap::default(), opened: projects.into_iter().collect() }
    }
}

/// What is known of a project.
#[derive(Debug, Clone, Copy)]
pub(crate) enum State<'p, 'a, T> {
    Opened(&'p T),
    Text(&'a str),
}

impl<'a, T> Projects<'a, T> {
    /// None is opened. `texts`: the folder and the text of each.
    pub(crate) fn from_texts(texts: impl IntoIterator<Item = (Str<'a>, &'a str)>) -> Self {
        Self { texts: texts.into_iter().collect(), opened: IndexMap::default() }
    }

    pub(crate) fn get(&self, key: &str) -> Option<State<'_, 'a, T>> {
        let text = || self.texts.get(key).copied().map(State::Text);
        self.opened.get(key).map(State::Opened).or_else(text)
    }

    /// Is the project at `index` of [`Self::opened`] of a mod, and not of the template?
    #[must_use]
    pub fn is_new(&self, index: usize) -> bool {
        self.opened.get_index(index).is_some_and(|(key, _)| !self.texts.contains_key(key))
    }

    /// The folders of all: those of the template first, in its order.
    pub fn keys(&self) -> impl Iterator<Item = &Str<'a>> {
        let new = self.opened.keys().filter(|key| !self.texts.contains_key(&**key));
        self.texts.keys().chain(new)
    }
}

impl<'a, T: Project<'a>> Projects<'a, T> {
    /// Opens the project of a mod's folder, and tells its index in [`Self::opened`]. A new one, if there
    /// is none.
    ///
    /// # Errors
    /// The text of the template is wrong.
    pub fn open(&mut self, folder: impl Into<Str<'a>>) -> Result<usize> {
        let folder = folder.into();
        if let Some(at) = find(&self.opened, &folder) {
            return Ok(at);
        }
        let template = find(&self.texts, &folder).and_then(|at| self.texts.get_index(at));
        let (key, project) = match template {
            Some((key, text)) => (key.clone(), T::read_text(text)?),
            None => (folder, T::default()),
        };
        Ok(self.opened.insert_full(key, project).0)
    }

    /// Opens all, for one who wants to see everything.
    ///
    /// # Errors
    /// The text of the template is wrong.
    pub fn open_all(&mut self) -> Result<()> {
        for (key, text) in &self.texts {
            if !self.opened.contains_key(key) {
                self.opened.insert(key.clone(), T::read_text(text)?);
            }
        }
        Ok(())
    }
}

/// Those that are opened as they are, the others as their text.
impl<T: Serialize> Serialize for Projects<'_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.keys().filter_map(|key| Some((key, self.get(key)?))))
    }
}

impl<T: Serialize> Serialize for State<'_, '_, T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Opened(project) => project.serialize(serializer),
            Self::Text(text) => text.serialize(serializer),
        }
    }
}

/// The entry that the file or folder `name` of a mod is for: Windows does not tell the case of these apart.
/// e.g. `fullcharacter.txt` is `FullCharacter.txt`
pub fn find<V>(entries: &IndexMap<Str<'_>, V, RandomState>, name: &str) -> Option<usize> {
    let ignoring_case = || entries.keys().position(|key| key.eq_ignore_ascii_case(name));
    entries.get_index_of(name).or_else(ignoring_case)
}

/// Reads all of `text`. `what`: e.g. `project`
pub(crate) fn read_all<'a, T>(
    text: &'a str,
    what: impl fmt::Display,
    read: impl FnOnce(&mut crate::lines::Lines<'_, 'a>) -> Result<T>,
) -> Result<T> {
    let lines: Vec<&str> = text.lines().collect();
    let mut lines = crate::lines::Lines::new(text, &lines);
    let value = read(&mut lines)?;
    lines.finish(format_args!("this line is not a part of any {what}"))?;
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    impl<'a> Project<'a> for u8 {
        fn read_text(text: &'a str) -> Result<Self> {
            read_all(text, "project", |lines| lines.number("a number"))
        }
    }

    fn projects() -> Projects<'static, u8> {
        Projects::from_texts([("A~1".into(), "1"), ("B~1".into(), "2"), ("C~1".into(), "wrong")])
    }

    #[test]
    fn only_what_is_needed_is_read() {
        let mut projects = projects();
        assert_eq!(projects.open("b~1").unwrap(), 0, "the case of a folder does not matter");
        assert_eq!(projects.open("New~1").unwrap(), 1);
        assert_eq!(projects.open("B~1").unwrap(), 0);
        assert!(projects.opened.iter().eq([(&"B~1".into(), &2), (&"New~1".into(), &0)]));
        assert!(!projects.is_new(0) && projects.is_new(1));
        assert!(projects.keys().eq(["A~1", "B~1", "C~1", "New~1"]), "the order of the template stays");
        assert!(matches!(projects.get("A~1"), Some(State::Text("1"))));
        assert!(matches!(projects.get("B~1"), Some(State::Opened(2))));
    }

    #[test]
    fn a_wrong_text_is_an_error_when_it_is_read() {
        assert!(projects().open("C~1").is_err());
        assert!(projects().open_all().is_err());
    }
}
