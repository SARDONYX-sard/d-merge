//! The template of either file: its text, with an index of the projects.
//!
//! A merge changes a few of the projects. So the others are not even read: their text is what the game
//! gets, and is copied as it is.
//!
//! ```text
//! b"DMANIM01"
//! u32                  how many projects
//! u32, u32             of each: where its name and its text end in what follows
//! ..
//! DefaultMale.txt..    the names, one after the other
//! 93\r\n1\r\n3\r\n..   the text of the projects, without the number of them and their names
//! ```
//! All numbers are little endian. [`pack_anim_data`] and [`pack_anim_set`] make the files from those of the game.

use std::str::Utf8Error;

use snafu::Snafu;

use crate::{
    Str,
    anim_data::{AnimDataFile, WriteError},
    anim_set::AnimSetFile,
    lines::WriteLine as _,
};

/// The first bytes of the file. They tell its version too: another format has others.
pub const MAGIC: &[u8; 8] = b"DMANIM01";

/// The projects of a file in its order: the name, e.g. `DefaultMale.txt`, and the text.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Packed<'a> {
    pub projects: Vec<(&'a str, &'a str)>,
}

#[derive(Debug, Snafu)]
pub enum PackedError {
    /// This is no animation data of this version of d-merge.
    WrongMagic,

    /// The animation data is cut off.
    TooShort,

    /// The animation data has a text that is not UTF-8: {source}
    #[snafu(context(false))]
    NotUtf8 { source: Utf8Error },
}

/// A file of the game cannot be packed.
#[derive(Debug, Snafu)]
pub enum PackError {
    #[snafu(display("{source}"), context(false))]
    Read { source: crate::Error },

    #[snafu(display("{source}"), context(false))]
    Write { source: WriteError },

    /// The text would not come out as it is.
    Changed,

    /// The animation data is over 4 GiB.
    TooLong,
}

/// The packed file of the text of an `animationdatasinglefile.txt`.
///
/// # Errors
/// It is not such a text.
pub fn pack_anim_data(text: &str) -> Result<Vec<u8>, PackError> {
    pack(text, &AnimDataFile::parse(text)?.to_texts()?)
}

/// The packed file of the text of an `animationsetdatasinglefile.txt`.
///
/// # Errors
/// It is not such a text.
pub fn pack_anim_set(text: &str) -> Result<Vec<u8>, PackError> {
    pack(text, &AnimSetFile::parse(text)?.to_texts())
}

/// `projects`: the name and the text of each project of `text`.
fn pack(text: &str, projects: &[(Str<'_>, String)]) -> Result<Vec<u8>, PackError> {
    let packed = Packed { projects: projects.iter().map(|(name, text)| (&**name, &**text)).collect() };
    if !packed.to_text().lines().eq(text.lines()) {
        return Err(PackError::Changed);
    }
    packed.to_bytes().ok_or(PackError::TooLong)
}

impl<'a> Packed<'a> {
    /// Finds the projects. Nothing of their text is read.
    ///
    /// # Errors
    /// It is not such a file.
    pub fn read(bytes: &'a [u8]) -> Result<Self, PackedError> {
        let rest = bytes.strip_prefix(MAGIC).ok_or(PackedError::WrongMagic)?;
        let (count, rest) = read_u32(rest)?;
        let table_len = count.checked_mul(8).ok_or(PackedError::TooShort)?;
        let (table, text) = rest.split_at_checked(table_len).ok_or(PackedError::TooShort)?;
        let text = std::str::from_utf8(text)?;

        // The end of the names is the start of the texts.
        let names_len = match table.last_chunk::<8>() {
            Some(last) => read_u32(last)?.0,
            None => 0,
        };
        let (mut name_at, mut text_at) = (0, names_len);
        let mut projects = Vec::with_capacity(count);
        for ends in table.as_chunks::<8>().0 {
            let (name_end, ends) = read_u32(ends)?;
            let (text_end, _) = read_u32(ends)?;
            let name = text.get(name_at..name_end).ok_or(PackedError::TooShort)?;
            let body = text.get(text_at..text_end).ok_or(PackedError::TooShort)?;
            projects.push((name, body));
            (name_at, text_at) = (name_end, text_end);
        }
        Ok(Self { projects })
    }

    /// Writes the file. None if it is over 4 GiB.
    #[must_use]
    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        let mut bytes = MAGIC.to_vec();
        bytes.extend(u32::try_from(self.projects.len()).ok()?.to_le_bytes());

        let mut name_end = 0_u32;
        let mut text_end = u32::try_from(self.projects.iter().map(|(name, _)| name.len()).sum::<usize>()).ok()?;
        for (name, text) in &self.projects {
            name_end = name_end.checked_add(u32::try_from(name.len()).ok()?)?;
            text_end = text_end.checked_add(u32::try_from(text.len()).ok()?)?;
            bytes.extend(name_end.to_le_bytes());
            bytes.extend(text_end.to_le_bytes());
        }

        bytes.extend(self.projects.iter().flat_map(|(name, _)| name.as_bytes()));
        bytes.extend(self.projects.iter().flat_map(|(_, text)| text.as_bytes()));
        Some(bytes)
    }

    /// The file as the game has it.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        out.line(self.projects.len());
        for (name, _) in &self.projects {
            out.line(name);
        }
        out.extend(self.projects.iter().map(|(_, text)| *text));
        out
    }
}

/// The number at the start of `bytes`, and the rest.
fn read_u32(bytes: &[u8]) -> Result<(usize, &[u8]), PackedError> {
    let (number, rest) = bytes.split_first_chunk::<4>().ok_or(PackedError::TooShort)?;
    let number = usize::try_from(u32::from_le_bytes(*number)).map_err(|_| PackedError::TooShort)?;
    Ok((number, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read() {
        for projects in [vec![], vec![("A.txt", "1\r\n"), ("B.txt", ""), ("A.txt", "2\r\n")]] {
            let packed = Packed { projects };
            assert_eq!(Packed::read(&packed.to_bytes().unwrap()).unwrap(), packed);
        }
    }

    #[test]
    fn it_has_the_text_of_the_game() {
        let packed = Packed { projects: vec![("A.txt", "1\r\n"), ("B.txt", "2\r\n")] };
        assert_eq!(packed.to_text(), "2\r\nA.txt\r\nB.txt\r\n1\r\n2\r\n");
    }

    /// Users have templates that 3.0.0-beta.1 made, and they are not made again. If this fails, change
    /// [`MAGIC`] so that they are.
    #[test]
    fn a_template_of_beta_1_is_read() {
        const SETS: &str = "1\r\nA.txt\r\nV3\r\n0\r\n0\r\n1\r\nattackStart\r\n1\r\n1\r\nClip\r\n0\r\n";
        let mut bytes = b"DMANIM01\x01\0\0\0\x07\0\0\0\x3a\0\0\0P\\P.txt".to_vec();
        bytes.extend(SETS.as_bytes());

        let mut anim_set_file = AnimSetFile::from_packed(&Packed::read(&bytes).unwrap()).unwrap();
        anim_set_file.projects.open("P~P").unwrap_or_else(|e| panic!("{e}"));
        assert!(anim_set_file.projects.opened["P~P"]["A.txt"].attacks[0].uses_movement_speed);

        let written = anim_set_file.write(&anim_set_file.project_names(), |_| None).unwrap();
        assert_eq!(written, format!("1\r\nP\\P.txt\r\n{SETS}"));
    }

    #[test]
    fn a_wrong_file_is_an_error() {
        let bytes = Packed { projects: vec![("A.txt", "1\r\n")] }.to_bytes().unwrap();
        assert!(matches!(Packed::read(b"429\r\nChickenProject.txt"), Err(PackedError::WrongMagic)));
        for end in MAGIC.len()..bytes.len() {
            assert!(matches!(Packed::read(&bytes[..end]), Err(PackedError::TooShort)), "{end}");
        }
    }
}
