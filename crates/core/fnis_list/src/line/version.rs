//! Version line parsing: `Version V<n>.<m>`
use crate::{
    error::{Problem, Wrong},
    reader::Words,
};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
}

const WORD: &str = "Version";

/// Is this the first word of a version? Some lists have no space after it: `VersionV1.0`
pub(crate) fn is_version(first_word: &str) -> bool {
    first_word.get(..WORD.len()).is_some_and(|start| start.eq_ignore_ascii_case(WORD))
}

/// `Version V<n>.<m>`. Also without the `V` or the minor number, and with a third number, which is left out.
pub(crate) fn read_version<'a>(line: &Words<'a>) -> Result<Version, Wrong<'a>> {
    let line = line.rest();
    let text = line.get(WORD.len()..).unwrap_or_default().trim_start();
    let mut numbers = text.strip_prefix(['V', 'v']).unwrap_or(text).split('.').map(|number| number.trim().parse().ok());

    let major = numbers.next().flatten();
    let minor = numbers.next().unwrap_or(Some(0));
    let patch = numbers.next().unwrap_or(Some(0));

    match (major, minor, patch, numbers.next()) {
        (Some(major), Some(minor), Some(_), None) => Ok(Version { major, minor }),
        _ => Err(Problem::Version.at(line)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_read_as_mods_write_them() {
        for (line, major, minor) in [
            ("Version V7.2", 7, 2),
            ("version 7.2", 7, 2),
            ("VersionV1.0", 1, 0),
            ("Version V 1", 1, 0),
            ("Version V1.2.3", 1, 2),
        ] {
            assert_eq!(read_version(&Words::new(line)), Ok(Version { major, minor }), "{line}");
        }
    }

    #[test]
    fn a_version_has_numbers() {
        for line in ["Version", "Version x", "Version V1.x", "Version V1.0 b", "Version V1.2.3.4"] {
            assert_eq!(read_version(&Words::new(line)), Err(Problem::Version.at(line)));
        }
        assert!(!is_version("Ver"));
    }
}
