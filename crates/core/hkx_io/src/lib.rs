//! Reads and writes havok files by their format.
//!
//! | Function          | From / to                                          |
//! | ----------------- | -------------------------------------------------- |
//! | [`with_document`] | hkx or XML bytes -> [`Document`]                   |
//! | [`to_bytes`]      | [`Document`] -> bytes of a [`Format`]              |
//! | [`template_xml`]  | hkx template -> the XML that Nemesis patches use   |
//! | [`convert`]       | a file or directory -> another format              |
#![deny(clippy::arithmetic_side_effects, clippy::as_conversions, clippy::indexing_slicing)]
#![cfg_attr(test, allow(clippy::indexing_slicing))]

use std::{
    fs, io,
    path::{Path, PathBuf},
};

pub use hkx::{Document, ObjId, Object, Value, schema};
use hkx::{Header, IdMaps, read_bytes, read_xml, write_bytes, write_xml};
use rayon::prelude::*;

pub type Result<T, E = Error> = core::result::Result<T, E>;

/// Output format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// 64 bit hkx (Skyrim SE)
    Amd64,
    /// 32 bit hkx (Skyrim LE)
    Win32,
    Xml,
}

impl Format {
    /// e.g. `hkx`
    #[must_use]
    pub const fn as_extension(self) -> &'static str {
        match self {
            Self::Amd64 | Self::Win32 => "hkx",
            Self::Xml => "xml",
        }
    }
}

#[derive(Debug, snafu::Snafu)]
#[non_exhaustive]
pub enum Error {
    /// Neither its content nor its extension is of one.
    #[snafu(display("{}: neither an hkx file nor an XML file", path.display()))]
    UnknownFormat { path: PathBuf },

    #[snafu(display("{}: {source}", path.display()))]
    Io { path: PathBuf, source: io::Error },

    /// The content of the file is wrong.
    #[snafu(display("{}:\n{message}", path.display()))]
    Read { path: PathBuf, message: String },

    #[snafu(display("{}:\n{message}", path.display()))]
    Write { path: PathBuf, message: String },

    #[snafu(display(
        "{} of {total} files could not be converted:\n{}",
        errors.len(),
        errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    ))]
    Directory { total: usize, errors: Vec<Self> },
}

/// Reads hkx or XML and passes the document to `f`. `path` is shown in errors.
///
/// The content tells which one it is: XML can be named `.hkx`, and hkx can have any name.
/// The extension of `path` only counts if the content tells nothing, for an error that fits.
///
/// A callback, because XML in another encoding is decoded to a temporary string that the document borrows from.
///
/// # Errors
/// It is neither of them, or the content is wrong.
pub fn with_document<T>(bytes: &[u8], path: &Path, f: impl FnOnce(Document<'_>) -> T) -> Result<T> {
    let read_error = |message| Error::Read { path: path.to_path_buf(), message };
    let kind = Content::of(bytes).or_else(|| Content::of_extension(path));
    let kind = kind.ok_or_else(|| Error::UnknownFormat { path: path.to_path_buf() })?;
    if kind == Content::Hkx {
        let document = read_bytes(bytes).map_err(|error| read_error(error.to_string()))?;
        return Ok(f(document));
    }
    let text = auto_charset::decode_str_to_utf8(bytes).map_err(|error| read_error(error.to_string()))?;
    let document = read_xml(&text).map_err(|error| read_error(error.to_string()))?;
    Ok(f(document))
}

/// What the bytes of a file are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Content {
    Hkx,
    Xml,
}

impl Content {
    /// The first 4 bytes of an hkx, and of a tag file: the reader tells that it does not support the latter.
    const HKX_MAGICS: [[u8; 4]; 2] = [[0x57, 0xE0, 0xE0, 0x57], [0x1E, 0x0D, 0xB0, 0xCA]];
    /// UTF-8, UTF-16 LE and UTF-16 BE.
    const BYTE_ORDER_MARKS: [&[u8]; 3] = [&[0xEF, 0xBB, 0xBF], &[0xFF, 0xFE], &[0xFE, 0xFF]];

    /// `None`: it begins as neither of them.
    fn of(bytes: &[u8]) -> Option<Self> {
        if Self::HKX_MAGICS.iter().any(|magic| bytes.starts_with(magic)) {
            return Some(Self::Hkx);
        }
        let text = Self::BYTE_ORDER_MARKS.iter().find_map(|mark| bytes.strip_prefix(*mark)).unwrap_or(bytes);
        // `<` in UTF-16 BE has a zero before it.
        let first = text.iter().find(|byte| **byte != 0 && !byte.is_ascii_whitespace());
        (first == Some(&b'<')).then_some(Self::Xml)
    }

    fn of_extension(path: &Path) -> Option<Self> {
        if has_extension(path, "hkx") {
            return Some(Self::Hkx);
        }
        has_extension(path, "xml").then_some(Self::Xml)
    }
}

/// Writes a document. `path` is only shown in errors.
///
/// # Errors
/// A value does not fit in the format.
pub fn to_bytes(document: &mut Document<'_>, format: Format, path: &Path) -> Result<Vec<u8>> {
    let header = match format {
        Format::Amd64 => Header::skyrim_se(),
        Format::Win32 => Header::skyrim_le(),
        Format::Xml => {
            document.sort_for_xml();
            return Ok(to_xml(document, path)?.into_bytes());
        }
    };
    document.sort_for_bytes();
    write_bytes(document, &header, &IdMaps::default())
        .map_err(|error| Error::Write { path: path.to_path_buf(), message: error.to_string() })
}

fn to_xml(document: &Document<'_>, path: &Path) -> Result<String> {
    write_xml(document).map_err(|error| Error::Write { path: path.to_path_buf(), message: error.to_string() })
}

/// hkx template -> XML with the object ids of hkxcmd (`#0106`), which the patches of Nemesis use.
///
/// There are no comments, because the patches of Nemesis are made and applied by matching lines.
///
/// # Errors
/// Not an hkx, or it has no root object.
pub fn template_xml(bytes: &[u8], path: &Path) -> Result<String> {
    let read_error = |message| Error::Read { path: path.to_path_buf(), message };
    let mut document = read_bytes(bytes).map_err(|error| read_error(error.to_string()))?;
    hkxcmd_ids::assign_ids(&mut document).map_err(|error| read_error(error.to_string()))?;
    to_xml(&document, path).map(without_comments)
}

/// Takes out the lines that are a comment, in place: the text is large, and has such a line in each object.
///
/// `<a>\n  <!-- x SERIALIZE_IGNORED -->\n</a>\n` -> `<a>\n</a>\n`
fn without_comments(xml: String) -> String {
    let mut bytes = xml.into_bytes();
    let (mut read, mut written) = (0_usize, 0_usize);
    while let Some(line) = bytes.get(read..).and_then(|rest| rest.split_inclusive(|&byte| byte == b'\n').next()) {
        let is_comment = line.trim_ascii_start().starts_with(b"<!--");
        let end = read.saturating_add(line.len());
        if !is_comment {
            let kept_end = written.saturating_add(line.len());
            bytes.copy_within(read..end, written);
            written = kept_end;
        }
        read = end;
    }
    bytes.truncate(written);
    // Whole lines were taken out, so it is UTF-8 as before.
    String::from_utf8(bytes).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

/// Converts a file, or all `.hkx` and `.xml` files of a directory.
///
/// `output`: a file or a directory, as `input` is. `None`: next to the input.
///
/// # Errors
/// The first error of a file, or all errors of a directory. The other files of the directory are converted.
pub fn convert(input: &Path, output: Option<&Path>, format: Format) -> Result<()> {
    if !input.is_dir() {
        return convert_file(input, output, format);
    }
    let files: Vec<PathBuf> = jwalk::WalkDir::new(input)
        .into_iter()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| (has_extension(path, "hkx") || has_extension(path, "xml")) && path.is_file())
        .collect();
    let errors: Vec<Error> = files
        .par_iter()
        .filter_map(|file| {
            let output = match (output, file.strip_prefix(input)) {
                (Some(output), Ok(inner)) => Some(output.join(inner).with_extension(format.as_extension())),
                _ => None,
            };
            convert_file(file, output.as_deref(), format).err()
        })
        .collect();
    if errors.is_empty() { Ok(()) } else { Err(Error::Directory { total: files.len(), errors }) }
}

fn convert_file(input: &Path, output: Option<&Path>, format: Format) -> Result<()> {
    let bytes = fs::read(input).map_err(|source| Error::Io { path: input.to_path_buf(), source })?;
    let converted = with_document(&bytes, input, |mut document| {
        // Objects of hkx have no names. The ones of hkxcmd are those that the patches of mods use.
        // A file that hkxcmd cannot number keeps the numbers of the file order.
        let is_hkx = Content::of(&bytes) == Some(Content::Hkx);
        if format == Format::Xml && is_hkx && hkxcmd_ids::assign_ids(&mut document).is_ok() {
            return Ok(to_xml(&document, input)?.into_bytes());
        }
        to_bytes(&mut document, format, input)
    })??;

    let output = match output {
        Some(output) => output.to_path_buf(),
        None => input.with_extension(format.as_extension()),
    };
    if let Some(parent) = output.parent() {
        fs::create_dir_all(parent).map_err(|source| Error::Io { path: parent.to_path_buf(), source })?;
    }
    fs::write(&output, converted).map_err(|source| Error::Io { path: output, source })
}

fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension().is_some_and(|actual| actual.eq_ignore_ascii_case(extension))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn comment_lines_are_taken_out() {
        let without = |xml: &str| without_comments(xml.to_owned());
        assert_eq!(without("<a>\n\n\t<!-- x -->\n\t\u{e9}\n<!-- y -->\n<!-- z -->"), "<a>\n\n\t\u{e9}\n");
        assert_eq!(without("<a>0|<!-- UNKNOWN BITS -->0x1</a>"), "<a>0|<!-- UNKNOWN BITS -->0x1</a>");
        assert_eq!(without(""), "");
    }

    const XML: &str = r##"<?xml version="1.0" encoding="ascii"?>
<hkpackfile classversion="8" contentsversion="hk_2010.2.0-r1" toplevelobject="#0010">
<hksection name="__data__">
<hkobject name="#0010" class="hkRootLevelContainer" signature="0x2772c11e">
    <hkparam name="namedVariants" numelements="1">
        <hkobject>
            <hkparam name="name">strings</hkparam>
            <hkparam name="className">hkbProjectStringData</hkparam>
            <hkparam name="variant">#0011</hkparam>
        </hkobject>
    </hkparam>
</hkobject>
<hkobject name="#0011" class="hkbProjectStringData" signature="0x76ad60a">
    <hkparam name="animationPath">Animations</hkparam>
</hkobject>
</hksection>
</hkpackfile>"##;

    #[test]
    fn a_directory_is_converted_and_its_errors_are_told() {
        let dir = std::env::temp_dir().join(format!("hkx_io_{}", std::process::id()));
        let (xml, hkx, back) = (dir.join("xml"), dir.join("hkx"), dir.join("back"));
        fs::create_dir_all(xml.join("inner")).unwrap();
        fs::write(xml.join("inner/a.xml"), XML).unwrap();
        fs::write(xml.join("notes.txt"), "not converted").unwrap();

        convert(&xml, Some(&hkx), Format::Win32).unwrap();
        assert_eq!(fs::read(hkx.join("inner/a.hkx")).unwrap()[16], 4, "pointer size");
        convert(&hkx, Some(&back), Format::Xml).unwrap();
        let text = fs::read_to_string(back.join("inner/a.xml")).unwrap();
        assert!(text.contains("<hkparam name=\"animationPath\">Animations</hkparam>"), "{text}");

        fs::write(xml.join("broken.xml"), "<hkpackfile>").unwrap();
        let error = convert(&xml, Some(&hkx), Format::Amd64).unwrap_err();
        assert!(matches!(&error, Error::Directory { total: 2, errors } if errors.len() == 1), "{error}");
        assert!(error.to_string().contains("broken.xml"), "{error}");
        assert_eq!(fs::read(hkx.join("inner/a.hkx")).unwrap()[16], 8, "the other file is converted");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_content_tells_the_format_before_the_extension() {
        let read =
            |bytes: &[u8], path: &str| with_document(bytes, Path::new(path), |document| document.objects().count());
        let hkx = with_document(XML.as_bytes(), Path::new("a.hkx"), |mut document| {
            to_bytes(&mut document, Format::Amd64, Path::new("a.hkx")).unwrap()
        });
        let hkx = hkx.unwrap();
        for path in ["a.hkx", "a.xml", "a.bin", "a"] {
            assert_eq!(read(&hkx, path).unwrap(), 2, "hkx named {path}");
            assert_eq!(read(XML.as_bytes(), path).unwrap(), 2, "XML named {path}");
        }

        let utf16 = [0xFE, 0xFF, 0, b'\n', 0, b'<'];
        assert_eq!(Content::of(&utf16), Some(Content::Xml));
        assert_eq!(Content::of(b"\xEF\xBB\xBF <"), Some(Content::Xml));
    }

    #[test]
    fn what_begins_as_neither_is_an_error() {
        let error = |path: &str| with_document(b"DMANIM01", Path::new(path), |_| ()).unwrap_err();
        assert!(matches!(error("a.bin"), Error::UnknownFormat { .. }));
        assert!(error("a.hkx").to_string().contains("not an hkx file"), "{}", error("a.hkx"));
        assert!(matches!(error("a.xml"), Error::Read { .. }));
    }

    /// Patches of Nemesis are made by comparing lines with its templates. So the same objects have the same text.
    #[test]
    #[ignore = "needs the template files of the repository"]
    fn a_template_has_the_text_of_nemesis() {
        /// Objects by id.
        fn objects(xml: &str) -> BTreeMap<&str, Vec<&str>> {
            let mut objects = BTreeMap::new();
            let mut current = None;
            for line in xml.lines() {
                if let Some(name) = line.strip_prefix("\t\t<hkobject name=\"") {
                    current = name.split('"').next();
                }
                if let Some(id) = current {
                    objects.entry(id).or_insert_with(Vec::new).push(line);
                }
                if line == "\t\t</hkobject>" {
                    current = None;
                }
            }
            objects
        }

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../resource");
        // Not each template: the XML are of LE, and some values of SE are others (e.g. of the draugr).
        let file = "meshes/actors/character/behaviors/idlebehavior";
        let path = root.join("assets/templates").join(file).with_extension("hkx");
        let from_hkx = template_xml(&fs::read(&path).unwrap(), &path).unwrap();
        let xml = fs::read_to_string(root.join("xml/templates").join(file).with_extension("xml")).unwrap();
        let (actual, expected) = (objects(&from_hkx), objects(&xml));
        assert!(actual.keys().eq(expected.keys()));
        for (id, lines) in expected {
            for (actual, expected) in actual[id].iter().zip(&lines) {
                assert_eq!(actual, expected, "{id}");
            }
            assert_eq!(actual[id].len(), lines.len(), "{id}");
        }
    }
}
