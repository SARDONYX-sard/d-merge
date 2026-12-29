//! [`hkx_value!`](crate::hkx_value): values of Havok classes, written like JSON.
use std::borrow::Cow;

use havok_document::f32_to_half;
use hkx::{
    Object, Value, parse_names,
    schema::{Class, Field, HK2010, Kind, Shape},
    xml::values::{Limits, integer},
};

/// A value without the type of a field yet. Made by [`hkx_value!`](crate::hkx_value).
#[derive(Debug, Clone, PartialEq)]
pub enum Literal<'a> {
    Bool(bool),
    Integer(i64),
    Real(f32),
    /// A string, the name of an object (`#0106`), an enum (`MODE_LOOPING`) or an event (`$eventID[jump]$`).
    /// What it means depends on the field.
    Text(Cow<'a, str>),
    List(Vec<Self>),
    Fields(Vec<(&'static str, Self)>),
}

/// Writes a [`Literal`](crate::Literal) like JSON. Texts are borrowed.
///
/// A field that is left out has its default. See [`hkx::Value::default_of`].
///
/// ```
/// use hkx_patch::{Literal, hkx_value};
///
/// let state = String::from("#mod$1");
/// let machine = hkx_value!({
///     "name": "Machine",
///     "startStateId": 3,
///     "states": [state.as_str(), "#0012"],
/// });
/// let object = machine.into_object("hkbStateMachine");
/// assert_eq!(object.get("startStateId"), Some(&hkx::Value::I32(3)));
/// ```
#[macro_export]
macro_rules! hkx_value {
    ([ $($element:tt)* ]) => { $crate::hkx_value!(@list [] $($element)*) };
    ({ $($field:tt)* }) => { $crate::hkx_value!(@fields [] $($field)*) };
    ($other:expr) => { $crate::Literal::from($other) };

    (@list [$($done:expr,)*]) => { $crate::Literal::List(::std::vec![$($done,)*]) };
    (@list [$($done:expr,)*] [ $($inner:tt)* ] $(, $($rest:tt)*)?) => {
        $crate::hkx_value!(@list [$($done,)* $crate::hkx_value!([ $($inner)* ]),] $($($rest)*)?)
    };
    (@list [$($done:expr,)*] { $($inner:tt)* } $(, $($rest:tt)*)?) => {
        $crate::hkx_value!(@list [$($done,)* $crate::hkx_value!({ $($inner)* }),] $($($rest)*)?)
    };
    (@list [$($done:expr,)*] $next:expr $(, $($rest:tt)*)?) => {
        $crate::hkx_value!(@list [$($done,)* $crate::Literal::from($next),] $($($rest)*)?)
    };

    (@fields [$($done:expr,)*]) => { $crate::Literal::Fields(::std::vec![$($done,)*]) };
    (@fields [$($done:expr,)*] $name:literal : [ $($inner:tt)* ] $(, $($rest:tt)*)?) => {
        $crate::hkx_value!(@fields [$($done,)* ($name, $crate::hkx_value!([ $($inner)* ])),] $($($rest)*)?)
    };
    (@fields [$($done:expr,)*] $name:literal : { $($inner:tt)* } $(, $($rest:tt)*)?) => {
        $crate::hkx_value!(@fields [$($done,)* ($name, $crate::hkx_value!({ $($inner)* })),] $($($rest)*)?)
    };
    (@fields [$($done:expr,)*] $name:literal : $value:expr $(, $($rest:tt)*)?) => {
        $crate::hkx_value!(@fields [$($done,)* ($name, $crate::Literal::from($value)),] $($($rest)*)?)
    };
}

macro_rules! from {
    ($($from:ty => $variant:ident($convert:expr);)*) => {$(
        impl<'a> From<$from> for Literal<'a> {
            #[inline]
            fn from(value: $from) -> Self {
                Self::$variant($convert(value))
            }
        }
    )*};
}
from! {
    bool => Bool(std::convert::identity);
    i32 => Integer(i64::from);
    i64 => Integer(std::convert::identity);
    u32 => Integer(i64::from);
    f32 => Real(std::convert::identity);
    &'a str => Text(Cow::Borrowed);
    String => Text(Cow::Owned);
    Cow<'a, str> => Text(std::convert::identity);
}

impl<'a, T: Into<Self>> From<Vec<T>> for Literal<'a> {
    fn from(values: Vec<T>) -> Self {
        values.into_iter().collect()
    }
}

impl<'a, T: Into<Self>> FromIterator<T> for Literal<'a> {
    fn from_iter<I: IntoIterator<Item = T>>(values: I) -> Self {
        Self::List(values.into_iter().map(Into::into).collect())
    }
}

impl<'a> Literal<'a> {
    /// The object of `class` that has these fields.
    ///
    /// # Panics
    /// The class does not have such fields. This is a mistake in the program that wrote the literal, not in
    /// its input: which fields there are and their types do not depend on that.
    #[must_use]
    #[track_caller]
    pub fn into_object(self, class: &str) -> Object<'a> {
        let object = match HK2010.find(class) {
            Some(class) => self.fields_of(class).map(|fields| Object { class, fields }),
            None => Err("unknown class".to_owned()),
        };
        match object {
            Ok(object) => object,
            Err(message) => mistake(class, &message),
        }
    }

    /// The elements of the array that `field` is.
    ///
    /// # Panics
    /// As [`Self::into_object`].
    #[must_use]
    #[track_caller]
    pub fn into_elements(self, field: &'static Field) -> Vec<Value<'a>> {
        let elements = match self {
            Self::List(elements) => elements.into_iter().map(|element| element.element_of(field)).collect(),
            other => Err(format!("expected a list, but got {other:?}")),
        };
        match elements {
            Ok(elements) => elements,
            Err(message) => mistake(field.name, &message),
        }
    }

    /// The value of `field`.
    ///
    /// # Panics
    /// As [`Self::into_object`].
    #[must_use]
    #[track_caller]
    pub fn into_value(self, field: &'static Field) -> Value<'a> {
        match self.value_of(field) {
            Ok(value) => value,
            Err(message) => mistake(field.name, &message),
        }
    }

    fn fields_of(self, class: &'static Class) -> Result<Box<[Value<'a>]>, String> {
        let Self::Fields(fields) = self else {
            return Err(format!("expected the fields of `{}`, but got {self:?}", class.name));
        };
        let mut values = Object::new(class).fields;
        for (name, literal) in fields {
            let found = class.field(name).and_then(|(index, field)| Some((field, values.get_mut(index)?)));
            let Some((field, value)) = found else {
                return Err(format!("`{}` has no field `{name}`", class.name));
            };
            *value = literal.value_of(field).map_err(|message| format!("{name}: {message}"))?;
        }
        Ok(values)
    }

    fn value_of(self, field: &'static Field) -> Result<Value<'a>, String> {
        match (field.shape, self) {
            (Shape::One, literal) => literal.element_of(field),
            (_, Self::List(elements)) => {
                let elements = elements.into_iter().map(|element| element.element_of(field));
                Ok(Value::Array(elements.collect::<Result<_, _>>()?))
            }
            (_, other) => Err(format!("expected a list, but got {other:?}")),
        }
    }

    fn element_of(self, field: &'static Field) -> Result<Value<'a>, String> {
        let value = match (field.kind, self) {
            (Kind::Struct, fields) => match field.class {
                Some(class) => Some(Value::Struct(fields.fields_of(class)?)),
                None => None,
            },
            (Kind::Bool, Self::Bool(value)) => Some(Value::Bool(value)),
            (Kind::F32, Self::Real(value)) => Some(Value::F32(value)),
            (Kind::Half, Self::Real(value)) => Some(Value::Half(f32_to_half(value))),
            (Kind::String, Self::Text(text)) => Some(Value::String(Some(text))),
            (Kind::Pointer, Self::Text(name)) => Some(match name.as_ref() {
                "#0000" => Value::Pointer(None),
                _ => Value::Named(name),
            }),
            (kind, Self::Integer(number)) => integer(kind, number.into(), Limits::Exact),
            (kind, Self::Text(text)) => match (variable(&text), field.names) {
                (Some(id), _) => Some(id),
                (None, Some(names)) => Some(parse_names(kind, names, &text)?),
                (None, None) => None,
            },
            _ => None,
        };
        value.ok_or_else(|| format!("the value does not fit in {}", field.kind))
    }
}

/// `$eventID[name]$` or `$variableID[name]$`
fn variable(text: &str) -> Option<Value<'static>> {
    let (kind, name) = text.strip_prefix('$')?.strip_suffix("]$")?.split_once('[')?;
    let name = Cow::Owned(name.to_owned());
    match kind {
        "eventID" => Some(Value::EventId(name)),
        "variableID" => Some(Value::VariableId(name)),
        _ => None,
    }
}

#[expect(clippy::panic, reason = "documented at the callers")]
#[cold]
#[track_caller]
fn mistake(what: &str, message: &str) -> ! {
    panic!("wrong literal for `{what}`: {message}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_literal_gets_the_types_of_the_fields() {
        let object = hkx_value!({
            "transitions": [{
                "eventId": "$eventID[jump]$",
                "toStateId": 7,
                "transition": "#0111",
                "condition": "#0000",
                "flags": "FLAG_DISABLE_CONDITION|1",
            }, {}],
        })
        .into_object("hkbStateMachineTransitionInfoArray");
        let class = HK2010.find("hkbStateMachineTransitionInfo").unwrap();
        let Some(Value::Array(transitions)) = object.get("transitions") else { panic!() };
        let [Value::Struct(first), Value::Struct(second)] = transitions.as_slice() else { panic!() };
        let get = |name| &first[class.field(name).unwrap().0];
        assert_eq!(get("eventId"), &Value::EventId("jump".into()));
        assert_eq!(get("toStateId"), &Value::I32(7));
        assert_eq!(get("transition"), &Value::Named("#0111".into()));
        assert_eq!(get("condition"), &Value::Pointer(None));
        assert_eq!(get("flags"), &Value::I16(0x101));
        assert_eq!(**second, *Object::new(class).fields);
    }

    #[test]
    #[should_panic(expected = "wrong literal for `hkbStateMachine`: `hkbStateMachine` has no field `nam`")]
    fn an_unknown_field_is_a_mistake() {
        let _ = hkx_value!({ "nam": "a" }).into_object("hkbStateMachine");
    }
}
