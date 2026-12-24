//! Values as text, for a person to look at and for telling whether two mods write the same.
use hkx::{
    Value,
    schema::{Class, Field, Shape},
};

/// Writes the value of a field. e.g. `{id: 20, payload: null}`, `[#0012, #0013]`
#[must_use]
pub fn field_text(field: &'static Field, value: &Value<'_>) -> String {
    let mut out = String::new();
    write_field(&mut out, field, value);
    out
}

/// Writes one element of the array that `field` is.
#[must_use]
pub fn element_text(field: &'static Field, value: &Value<'_>) -> String {
    let mut out = String::new();
    write_element(&mut out, field, value);
    out
}

/// Writes the fields of an object. e.g. `{name: Walk, stateId: 3}`
#[must_use]
pub fn object_text(object: &hkx::Object<'_>) -> String {
    let mut out = object.class.name.to_owned();
    out.push(' ');
    write_fields(&mut out, object.class, &object.fields);
    out
}

fn write_field(out: &mut String, field: &'static Field, value: &Value<'_>) {
    if field.shape == Shape::One {
        return write_element(out, field, value);
    }
    let mut value = value.clone();
    let elements = value.elements(field.kind).map(std::mem::take).unwrap_or_default();
    out.push('[');
    let mut separator = "";
    for element in &elements {
        out.push_str(separator);
        write_element(out, field, element);
        separator = ", ";
    }
    out.push(']');
}

fn write_element(out: &mut String, field: &'static Field, value: &Value<'_>) {
    match (value, field.class) {
        (Value::Struct(values), Some(class)) => write_fields(out, class, values),
        _ => out.push_str(&hkx::xml::write::element_text(field, value).unwrap_or_default()),
    }
}

fn write_fields(out: &mut String, class: &'static Class, values: &[Value<'_>]) {
    out.push('{');
    let mut separator = "";
    for (field, value) in class.fields.iter().zip(values).filter(|(field, _)| !field.ignored) {
        out.push_str(separator);
        out.push_str(field.name);
        out.push_str(": ");
        write_field(out, field, value);
        separator = ", ";
    }
    out.push('}');
}
