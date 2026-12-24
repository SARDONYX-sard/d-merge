//! The patches of one template.
use array_patch::{ArrayEdit, Ranked};
use hkx_patch::{Edit, Place};

use super::{list_map::ListMap, priority_map::PriorityMap};

/// What all mods do to one template.
///
/// Not concurrent: a template has one writer at a time. See `priority_map`.
#[derive(Debug, Clone, Default)]
pub struct HkxPatchMaps<'a> {
    /// Objects and fields: the mod with the highest priority wins, and the ones that lost are kept for the
    /// conflict check. [`Edit::Array`] is never here.
    ///
    /// Two mods that add one id as different classes (e.g. two versions of one mod) have the same place.
    pub one: PriorityMap<Place<'a>, Ranked<Edit<'a>>>,
    /// Arrays: the edits of all mods are applied.
    pub seq: ListMap<Place<'a>, Ranked<ArrayEdit<hkx_patch::Value<'a>>>>,
}

impl<'a> HkxPatchMaps<'a> {
    #[inline]
    pub const fn len(&self) -> usize {
        self.one.len().saturating_add(self.seq.len())
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn insert(&mut self, place: Place<'a>, edit: Edit<'a>, priority: usize) {
        match edit {
            Edit::Array(edit) => self.seq.insert(place, Ranked::new(edit, priority)),
            edit => self.one.insert(place, Ranked::new(edit, priority)),
        }
    }

    pub fn merge(&mut self, other: Self) {
        self.one.merge(other.one);
        self.seq.merge(other.seq);
    }
}

impl<'a> Extend<(Place<'a>, Ranked<Edit<'a>>)> for HkxPatchMaps<'a> {
    fn extend<I: IntoIterator<Item = (Place<'a>, Ranked<Edit<'a>>)>>(&mut self, patches: I) {
        for (place, Ranked { priority, value }) in patches {
            self.insert(place, value, priority);
        }
    }
}

#[cfg(test)]
mod tests {
    use hkx_patch::hkx_value;

    use super::*;

    /// Two versions of a mod add `#aaaa$1` as other classes: one place, so one object.
    #[test]
    fn an_object_added_as_two_classes_is_one_of_them() {
        let object = |class| Edit::Object(hkx_value!({}).into_object(class));
        let mut map = HkxPatchMaps::default();
        map.insert(Place::object("#aaaa$1".into()), object("hkbStateMachine"), 9);
        map.insert(Place::object("#aaaa$1".into()), object("hkbClipGenerator"), 3);

        let entries: Vec<_> = map.one.entries().collect();
        assert_eq!(entries.len(), 1);
        assert_eq!((entries[0].winner.priority, entries[0].losers.len()), (9, 1));
    }

    #[test]
    fn every_edit_of_an_array_is_kept() {
        let place = || Place::field("#1", "hkbStateMachine", "states").unwrap();
        let mut map = HkxPatchMaps::default();
        map.insert(place(), Edit::Array(ArrayEdit::Remove { range: 0..1 }), 1);
        map.insert(place(), Edit::Array(ArrayEdit::Remove { range: 1..2 }), 1);
        assert_eq!(map.len(), 1);
        assert_eq!(map.seq.into_groups().next().unwrap().1.len(), 2);
    }
}
