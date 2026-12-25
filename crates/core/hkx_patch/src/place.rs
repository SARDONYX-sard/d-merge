//! What a patch changes: an object, a field of it, or something in that field.
use core::fmt;
use std::borrow::Cow;

use hkx::schema::{Class, Field, HK2010, Kind, Shape};

use crate::error::{Reason, Result};

/// The path to what a patch changes. It is resolved with the class table, so it has no typing errors.
///
/// | written as                                                | what it is                     |
/// | --------------------------------------------------------- | ------------------------------ |
/// | `#mod$1`                                                  | a whole object, of any class   |
/// | `#0106/hkbStateMachine/startStateId`                      | a field                        |
/// | `#0205/hkbStateMachineTransitionInfoArray/transitions/[3]/eventId` | a field in an array   |
/// | `#0016/hkbFootIkControlsModifier/errorOutTranslation/z`   | a number of a math type        |
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Place<'a> {
    /// e.g. `#0106`
    object: Cow<'a, str>,
    /// The class that the patch was made for. `None` for a whole object: two mods that add one name as
    /// different classes are in conflict, so they must have the same place.
    class: Option<&'static Class>,
    steps: Vec<Step>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Step {
    /// Position in [`Class::fields`].
    Field(usize),
    /// Element of an array.
    Index(usize),
    /// Position of a number in the memory of a math type.
    Number(usize),
}

/// What a [`Place`] ends in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Object,
    /// The whole field. It is an array if its shape is not [`Shape::One`].
    Field,
    /// One element of the array.
    Element,
    /// One number of a math type.
    Number,
}

impl<'a> Place<'a> {
    /// A whole object, e.g. `#mod$1`.
    #[must_use]
    pub const fn object(name: Cow<'a, str>) -> Self {
        Self { object: name, class: None, steps: Vec::new() }
    }

    /// Something in an object of `class`. It must get a field with [`Self::enter_field`].
    pub(crate) const fn inside(name: Cow<'a, str>, class: &'static Class) -> Self {
        Self { object: name, class: Some(class), steps: Vec::new() }
    }

    /// A field of an object.
    ///
    /// # Errors
    /// There is no such class or field.
    pub fn field(object: impl Into<Cow<'a, str>>, class: &str, field: &str) -> Result<Self> {
        let Some(class) = HK2010.find(class) else {
            return Err(Reason::UnknownClass { class: class.to_owned() });
        };
        let Some((index, _)) = class.field(field) else {
            return Err(Reason::NoSuchField { class: class.name, field: field.to_owned() });
        };
        let mut place = Self::inside(object.into(), class);
        place.enter_field(index);
        Ok(place)
    }

    /// A field of an element of the array that this is, e.g. `.../transitions/[3]/flags`.
    ///
    /// # Errors
    /// This is not an array of structs, or they have no such field.
    pub fn in_element(mut self, element: usize, field: &str) -> Result<Self> {
        let class = self.innermost_field().filter(|_| self.is_array()).and_then(|field| field.class);
        let class = class.ok_or(Reason::NotAnArray)?;
        let Some((index, _)) = class.field(field) else {
            return Err(Reason::NoSuchField { class: class.name, field: field.to_owned() });
        };
        self.enter_index(element);
        self.enter_field(index);
        Ok(self)
    }

    pub(crate) fn enter_field(&mut self, index: usize) {
        self.steps.push(Step::Field(index));
    }

    pub(crate) fn enter_index(&mut self, index: usize) {
        self.steps.push(Step::Index(index));
    }

    pub(crate) fn enter_number(&mut self, index: usize) {
        self.steps.push(Step::Number(index));
    }

    pub(crate) fn leave(&mut self) {
        self.steps.pop();
    }

    /// e.g. `#0106`
    #[must_use]
    pub fn object_name(&self) -> &str {
        &self.object
    }

    #[must_use]
    pub fn into_object_name(self) -> Cow<'a, str> {
        self.object
    }

    /// `None`: this is a whole object.
    #[must_use]
    pub const fn class(&self) -> Option<&'static Class> {
        self.class
    }

    pub(crate) fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// How deep in the object this is.
    #[must_use]
    pub const fn depth(&self) -> usize {
        self.steps.len()
    }

    #[must_use]
    pub fn end(&self) -> End {
        match self.steps.last() {
            None => End::Object,
            Some(Step::Field(_)) => End::Field,
            Some(Step::Index(_)) => End::Element,
            Some(Step::Number(_)) => End::Number,
        }
    }

    /// The innermost field. `None`: this is a whole object.
    #[must_use]
    pub fn innermost_field(&self) -> Option<&'static Field> {
        let mut class = self.class;
        let mut innermost = None;
        for step in &self.steps {
            if let Step::Field(index) = step {
                innermost = class?.fields.get(*index);
                class = innermost?.class;
            }
        }
        innermost
    }

    /// Is this a whole array?
    #[must_use]
    pub fn is_array(&self) -> bool {
        self.end() == End::Field && self.innermost_field().is_some_and(|field| field.shape != Shape::One)
    }
}

impl fmt::Display for Place<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.object)?;
        let Some(mut class) = self.class else { return Ok(()) };
        write!(f, "/{}", class.name)?;
        let mut kind = Kind::Void;
        for step in &self.steps {
            match step {
                Step::Field(index) => {
                    let Some(field) = class.fields.get(*index) else { return Ok(()) };
                    write!(f, "/{}", field.name)?;
                    kind = field.kind;
                    if let Some(inner) = field.class {
                        class = inner;
                    }
                }
                Step::Index(index) => write!(f, "/[{index}]")?,
                Step::Number(index) => {
                    let (row, column) = number_name(kind, *index);
                    if let Some(row) = row {
                        write!(f, "/{row}")?;
                    }
                    write!(f, "/{column}")?;
                }
            }
        }
        Ok(())
    }
}

/// The row and the name of a number of a math type. e.g. `(Some("scale"), "x")`
fn number_name(kind: Kind, index: usize) -> (Option<&'static str>, &'static str) {
    const COLUMNS: [&str; 4] = ["x", "y", "z", "w"];
    const QUATERNION: [&str; 4] = ["x", "y", "z", "scaler"];

    let (row, column) = (index.div_euclid(4), index.rem_euclid(4));
    let rows: &[&str] = match kind {
        Kind::QsTransform => &["transition", "quaternion", "scale"],
        Kind::Transform => &["rotation/x", "rotation/y", "rotation/z", "transition"],
        Kind::Matrix3 | Kind::Rotation | Kind::Matrix4 => &COLUMNS,
        _ => &[],
    };
    let columns = match (kind, row) {
        (Kind::Quaternion, _) | (Kind::QsTransform, 1) => QUATERNION,
        _ => COLUMNS,
    };
    (rows.get(row).copied(), columns.get(column).copied().unwrap_or("?"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_written_as_its_path() {
        assert_eq!(Place::object("#mod$1".into()).to_string(), "#mod$1");
        let array = Place::field("#0205", "hkbStateMachineTransitionInfoArray", "transitions").unwrap();
        assert!(array.is_array());
        let mut place = array.clone();
        place.enter_index(3);
        assert_eq!(place.end(), End::Element);
        let transition = place.innermost_field().and_then(|field| field.class).unwrap();
        place.enter_field(transition.field("eventId").unwrap().0);
        assert_eq!(place.to_string(), "#0205/hkbStateMachineTransitionInfoArray/transitions/[3]/eventId");
        assert_eq!(place.innermost_field().map(|field| field.name), Some("eventId"));
        assert_eq!(array.clone().in_element(3, "eventId").unwrap(), place);
        assert!(array.in_element(3, "event").is_err());
        assert!(place.in_element(0, "eventId").is_err());

        let mut place = Place::field("#0016", "hkbFootIkControlsModifier", "errorOutTranslation").unwrap();
        place.enter_number(2);
        assert_eq!(place.to_string(), "#0016/hkbFootIkControlsModifier/errorOutTranslation/z");
        assert!(Place::field("#1", "hkbStateMachine", "nam").is_err());
    }

    #[test]
    fn numbers_of_math_types_have_names() {
        assert_eq!(number_name(Kind::QsTransform, 7), (Some("quaternion"), "scaler"));
        assert_eq!(number_name(Kind::Transform, 12), (Some("transition"), "x"));
        assert_eq!(number_name(Kind::Matrix3, 5), (Some("y"), "y"));
        assert_eq!(number_name(Kind::Vector4, 3), (None, "w"));
    }
}
