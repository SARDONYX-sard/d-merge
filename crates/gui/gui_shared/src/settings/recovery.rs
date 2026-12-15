//! Best-effort recovery for syntactically valid settings JSON.

use serde::de::DeserializeOwned;
use sonic_rs::{JsonContainerTrait as _, Value};

/// Try the original document first. On a schema error, rebuild only rejected
/// branches, letting Serde supply the existing defaults for omitted fields.
/// Required fields are never fabricated: an unrecoverable array entry is skipped.
/// Invalid JSON remains an error.
pub(super) fn from_str<T: DeserializeOwned>(text: &str) -> Result<T, sonic_rs::Error> {
    let original = match sonic_rs::from_str(text) {
        Ok(value) => return Ok(value),
        Err(error) => error,
    };
    let value: Value = sonic_rs::from_str(text)?;
    let mut accepts = |candidate: &str| sonic_rs::from_str::<T>(candidate).is_ok();
    let Some(repaired) = recover(&value, &mut accepts) else {
        return Err(original);
    };
    let result = sonic_rs::from_str(&repaired)?;
    #[cfg(feature = "tracing")]
    tracing::warn!(%original, "Recovered settings by omitting incompatible values");
    Ok(result)
}

/// Validate candidates against the actual enclosing schema, not against the
/// JSON type of a serialized default (which would mishandle Option and enums).
fn recover(value: &Value, accepts: &mut dyn FnMut(&str) -> bool) -> Option<String> {
    let raw = sonic_rs::to_string(value).ok()?;
    if accepts(&raw) {
        return Some(raw);
    }
    if let Some(object) = value.as_object() {
        rebuild(
            '{',
            '}',
            object.iter().filter_map(|(key, value)| Some((format!("{}:", sonic_rs::to_string(key).ok()?), value))),
            accepts,
        )
    } else if let Some(array) = value.as_array() {
        rebuild('[', ']', array.iter().map(|value| (String::new(), value)), accepts)
    } else {
        None
    }
}

fn rebuild<'a>(
    open: char,
    close: char,
    entries: impl Iterator<Item = (String, &'a Value)>,
    accepts: &mut dyn FnMut(&str) -> bool,
) -> Option<String> {
    let mut prefix = open.to_string();
    if !accepts(&format!("{prefix}{close}")) {
        return None;
    }
    for (key, value) in entries {
        let separator = if prefix.len() == 1 { "" } else { "," };
        let mut test = |candidate: &str| accepts(&format!("{prefix}{separator}{key}{candidate}{close}"));
        if let Some(repaired) = recover(value, &mut test) {
            prefix.push_str(separator);
            prefix.push_str(&key);
            prefix.push_str(&repaired);
        } else {
            #[cfg(feature = "tracing")]
            tracing::warn!(
                key = %key,
                value = %value,
                "Ignored incompatible settings value"
            );
        }
    }
    prefix.push(close);
    Some(prefix)
}
