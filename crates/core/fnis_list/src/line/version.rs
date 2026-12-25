//! Version line parsing: `Version V<n>.<m>`
use crate::reader::Words;

const WORD: &str = "Version";

/// Is this the first word of a version? Some lists have no space after it: `VersionV1.0`
pub(crate) fn is_version(first_word: &str) -> bool {
    first_word.get(..WORD.len()).is_some_and(|start| start.eq_ignore_ascii_case(WORD))
}

/// The version, as its author wrote it, but without the `V`. e.g. `Version V1.0` -> `1.0`
///
/// Any text is right, and words after it are ignored: FNIS only shows it.
pub(crate) fn read_version<'a>(line: &mut Words<'a>) -> Option<&'a str> {
    let word = line.next_word()?.get(WORD.len()..).filter(|text| !text.is_empty()).or_else(|| line.next_word())?;
    Some(word.strip_prefix(['V', 'v']).unwrap_or(word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_is_any_text() {
        for (line, version) in [
            ("Version V7.2", Some("7.2")),
            ("version 7.2", Some("7.2")),
            ("VersionV1.0", Some("1.0")),
            ("Version V1.2.3 of today", Some("1.2.3")),
            ("Version beta", Some("beta")),
            ("Version", None),
        ] {
            assert_eq!(read_version(&mut Words::new(line)), version, "{line}");
        }
        assert!(!is_version("Ver"));
    }
}
