//! What is known of the behaviors of the game before one is read: where they are, and the ids of the objects that all mods
//! change.
//!
//! ```text
//! behaviors   path -> ids                 0_master.hkx: #0106, #0107, #0108
//!   ^    ^
//!   |   nemesis   directory of a patch    0_master          -> that behavior
//!   fnis          behavior object         character, wolf   -> characters, master behavior, animation data
//! ```
//! Each id is written once, in [`behaviors`]. The others name a behavior by its path, which is looked up when this crate
//! is compiled: a wrong one is a compile error.
//!
//! A crate of its own, as it is only data: it is compiled once for all that use it, and seldom again.
//!
//! # To add a behavior
//! Add its row to [`BEHAVIORS`], and then to `nemesis` or `fnis`. This compares all with the game:
//! ```text
//! cargo xtask gen templates
//! cargo test -p behavior_table -- --ignored
//! ```
pub mod behaviors;
pub mod fnis;
pub mod nemesis;

use core::cmp::Ordering;

pub use crate::behaviors::BEHAVIORS;

/// A behavior, and its objects that have the names of the events and variables. What belongs to a name is at the same
/// position of the other arrays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Behavior {
    /// e.g. `meshes/actors/character/behaviors/0_master.hkx`
    pub path: &'static str,
    /// `hkbBehaviorGraphStringData`: `eventNames`, `variableNames`. e.g. `#0106`
    pub string_data: &'static str,
    /// `hkbVariableValueSet`: `wordVariableValues`. e.g. `#0107`
    pub value_set: &'static str,
    /// `hkbBehaviorGraphData`: `eventInfos`, `variableInfos`. e.g. `#0108`
    pub graph_data: &'static str,
}

impl Behavior {
    /// The one at `path`. For a constant: a wrong path does not compile.
    ///
    /// # Panics
    /// It is not in [`BEHAVIORS`].
    #[must_use]
    pub const fn known(path: &str) -> &'static Self {
        match find(path) {
            Some(behavior) => behavior,
            None => panic!("not in `BEHAVIORS`"),
        }
    }
}

/// `0_master` of the 3rd person.
pub const MASTER: &Behavior = Behavior::known("meshes/actors/character/behaviors/0_master.hkx");
/// `mt_behavior` of the 3rd person.
pub const MT_BEHAVIOR: &Behavior = Behavior::known("meshes/actors/character/behaviors/mt_behavior.hkx");

/// The one at `path` in [`BEHAVIORS`]. A binary search, as `slice::binary_search_by` is not `const`.
const fn find(path: &str) -> Option<&'static Behavior> {
    let (mut from, mut to) = (0, BEHAVIORS.len());
    while from < to {
        let middle = usize::midpoint(from, to);
        match compare(BEHAVIORS[middle].path, path) {
            Ordering::Less => from = middle.saturating_add(1),
            Ordering::Equal => return Some(&BEHAVIORS[middle]),
            Ordering::Greater => to = middle,
        }
    }
    None
}

/// `str::cmp` is not `const`.
const fn compare(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut at = 0;
    while at < a.len() && at < b.len() {
        if a[at] != b[at] {
            return if a[at] < b[at] { Ordering::Less } else { Ordering::Greater };
        }
        at = at.saturating_add(1);
    }
    // One begins with the other: the shorter is first.
    if a.len() == b.len() {
        Ordering::Equal
    } else if a.len() < b.len() {
        Ordering::Less
    } else {
        Ordering::Greater
    }
}

// `find` needs the order: a row in the wrong place, or there twice, does not compile.
const _: () = {
    let mut at = 1;
    while at < BEHAVIORS.len() {
        let before = BEHAVIORS[at.saturating_sub(1)].path;
        assert!(matches!(compare(before, BEHAVIORS[at].path), Ordering::Less), "`BEHAVIORS` must be sorted by path");
        at = at.saturating_add(1);
    }
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_behavior_is_found_by_its_path() {
        for behavior in BEHAVIORS {
            assert_eq!(find(behavior.path), Some(behavior));
        }
        for unknown in ["", "meshes/actors/character/behaviors/0_master", "zzz"] {
            assert_eq!(find(unknown), None);
        }
    }

    #[test]
    fn paths_are_compared_as_str_does() {
        for (a, b) in [("a", "b"), ("a", "a"), ("a", "ab"), ("", "a"), ("x/_1st", "x/behaviors")] {
            assert_eq!(compare(a, b), a.cmp(b), "{a} {b}");
            assert_eq!(compare(b, a), b.cmp(a), "{b} {a}");
        }
    }
}
