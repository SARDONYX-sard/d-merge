//! # hkanno
//!
//! `hkanno` is a utility tool designed to extract and modify internal data from
//! `hkaSplineCompressedAnimation` fields in a custom text format.
//!
//! It provides a lightweight and human-editable representation of animation annotations,
//! allowing users to inspect and rewrite the embedded annotation data used in Havok animation assets.
//!
//! ## Output Format (hkanno v2)
//!
//! ```text
//! # hkanno v2
//! # numOriginalFrames: <usize>        <- hkaSplineCompressedAnimation.numFrames
//! # duration: <f32>                   <- hkaSplineCompressedAnimation.duration
//! # numAnnotationTracks: <usize>      <- hkaSplineCompressedAnimation.annotationTracks.len()
//!
//! trackName: <String>                 <- hkaAnnotationTrack.trackName
//! # numAnnotations: <usize>           <- hkaAnnotationTrack.annotations.len()
//! <time: f32> <text: StringPtr>       <- hkaAnnotationTrack.annotations[n].time, text
//! <time: f32> <text: StringPtr>
//! ...
//!
//! trackName: <String>
//! # numAnnotations: <usize>
//! <time: f32> <text: StringPtr>
//! ...
//! ```
//!
//! ## Sample
//!
//! ```txt
//! # hkanno v2
//! # numOriginalFrames: 38
//! # duration: 1.5
//! # numAnnotationTracks: 3
//!
//! trackName: PairedRoot
//! # numAnnotations: 3
//! 0.100000 MCO_DodgeOpen
//! 0.400000 MCO_DodgeClose
//! 0.900000 MCO_Recovery
//!
//! trackName: 2_
//! # numAnnotations: 0
//!
//! trackName: Foot_L
//! # numAnnotations: 2
//! 0.250000 MCO_Step
//! 0.900000 MCO_Land
//! ```
//!
//! ## Parsing Rules
//!
//! - Lines beginning with `#` are treated as comments or metadata.
//! - `trackName:` lines are **not comments** — they are structural delimiters that
//!   explicitly mark the start of a new annotation track.
//! - Each `trackName` section must be immediately followed by one `# numAnnotations` line
//!   and then a list of `<time> <text>` pairs.
//! - The order of tracks is significant and is preserved when writing back into HKX data.
//! - Empty lines are ignored.
//!
//! ## Design Notes
//!
//! This format is designed for both human readability and strict structure.
//! Each `trackName` block maps 1:1 with a `hkaAnnotationTrack`, making it possible
//! to freely edit annotations (add/remove/reorder) while maintaining a stable mapping
//! back to the Havok binary structure.
//!
//! The first metadata lines (`numOriginalFrames`, `duration`, `numAnnotationTracks`)
//! represent global animation properties, followed by per-track sections.
//!
//! This makes the format easy to diff, version control, or reserialize back into
//! the Havok binary format for modding, debugging, or data analysis purposes.

use std::{borrow::Cow, fmt, path::Path};

pub use hkx_io::Format;
use hkx_io::{
    Document, ObjId, Object, Value,
    schema::{Class, Field},
    to_bytes, with_document,
};

/// XML and the hkanno text have no null string, so this is used.
pub(crate) const NULL_STR: &str = "\u{2400}";

/// # hkanno module
///
/// Provides a structured representation of Havok animation annotations extracted
/// from `hkaSplineCompressedAnimation` objects inside HKX files.
///
/// The primary purpose of this module is to allow reading, editing, and re-serializing
/// the embedded annotation data in a lightweight and human-readable format.
///
/// This module supports both borrowed (`Cow::Borrowed`) and owned (`Cow::Owned`) data,
/// enabling zero-copy extraction when possible.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Hkanno<'a> {
    /// `hkaSplineCompressedAnimation` index. e.g. `#0003`
    pub ptr: Cow<'a, str>,
    /// Number of frames in the original animation.
    pub num_original_frames: i32,
    /// Total duration (in seconds) of the animation.
    pub duration: f32,
    /// A list of annotation tracks, each containing time–text pairs.
    pub annotation_tracks: Vec<AnnotationTrack<'a>>,
}

impl<'a> Hkanno<'a> {
    /// Converts a borrowed Hkanno into an owned `'static` Hkanno.
    pub fn into_static(self) -> Hkanno<'static> {
        Hkanno {
            ptr: Cow::Owned(self.ptr.into_owned()),
            num_original_frames: self.num_original_frames,
            duration: self.duration,
            annotation_tracks: self
                .annotation_tracks
                .into_iter()
                .map(|track| AnnotationTrack {
                    track_name: track.track_name.map(|t| Cow::Owned(t.into_owned())),
                    annotations: track
                        .annotations
                        .into_iter()
                        .map(|ann| Annotation { time: ann.time, text: ann.text.map(|t| Cow::Owned(t.into_owned())) })
                        .collect(),
                })
                .collect(),
        }
    }

    /// Replaces the frame count, the duration and the annotations of the animation.
    ///
    /// # Errors
    /// The document does not have exactly one animation.
    fn write_to(&self, document: &mut Document<'_>) -> Result<(), HkannoError> {
        let id = find_animation(document)?;
        let Some(animation) = document.get_mut(id) else {
            return Err(HkannoError::MissingHkaAnimationClass);
        };
        // Only `hkaSplineCompressedAnimation` has it.
        if let Some(frames) = animation.get_mut("numFrames") {
            *frames = Value::I32(self.num_original_frames);
        }
        set(animation, "duration", Value::F32(self.duration))?;

        let tracks_class = struct_of(animation.class, "annotationTracks")?;
        let annotations_class = struct_of(tracks_class, "annotations")?;
        let mut tracks = Vec::with_capacity(self.annotation_tracks.len());
        for track in &self.annotation_tracks {
            let mut annotations = Vec::with_capacity(track.annotations.len());
            for annotation in &track.annotations {
                let mut new = Object::new(annotations_class);
                set(&mut new, "time", Value::F32(annotation.time))?;
                set(&mut new, "text", string(annotation.text.as_deref()))?;
                annotations.push(Value::Struct(new.fields));
            }
            let mut new = Object::new(tracks_class);
            set(&mut new, "trackName", string(track.track_name.as_deref()))?;
            set(&mut new, "annotations", Value::Array(annotations))?;
            tracks.push(Value::Struct(new.fields));
        }
        set(animation, "annotationTracks", Value::Array(tracks))
    }

    /// Puts the annotations of `self` into an hkx or XML file, and returns the new file.
    ///
    /// * `bytes` - content of the original file
    /// * `input` - path of the original file. It is only used for its extension and in errors.
    ///
    /// # Errors
    /// The file is wrong, or it does not have exactly one animation.
    pub fn update_hkx_bytes(&self, bytes: &[u8], output_format: Format, input: &Path) -> Result<Vec<u8>, HkannoError> {
        with_document(bytes, input, |mut document| {
            self.write_to(&mut document)?;
            Ok(to_bytes(&mut document, output_format, input)?)
        })?
    }
}

fn set<'a>(object: &mut Object<'a>, field: &'static str, value: Value<'a>) -> Result<(), HkannoError> {
    let class = object.class.name;
    *object.get_mut(field).ok_or(HkannoError::MissingField { class, field })? = value;
    Ok(())
}

fn string(text: Option<&str>) -> Value<'static> {
    Value::String(text.map(|text| Cow::Owned(text.to_owned())))
}

/// The class of the structs in a field.
fn struct_of(class: &'static Class, field: &'static str) -> Result<&'static Class, HkannoError> {
    match class.field(field) {
        Some((_, Field { class: Some(inner), .. })) => Ok(inner),
        _ => Err(HkannoError::MissingField { class: class.name, field }),
    }
}

/// Represents a single annotation track extracted from a Havok animation.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AnnotationTrack<'a> {
    /// The name of this annotation track (e.g. `PairedRoot`, `2_`, etc.).
    /// Corresponds to `hkaAnnotationTrack.trackName`.
    pub track_name: Option<Cow<'a, str>>,

    /// The collection of annotation entries in this track.
    pub annotations: Vec<Annotation<'a>>,
}

/// Represents a single annotation event, consisting of a timestamp and a text string.
///
/// The `text` field uses `Cow<'a, str>` so that data may be borrowed
/// directly from the parsed HKX data or owned after conversion.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Annotation<'a> {
    /// The time (in seconds) at which this annotation occurs.
    pub time: f32,
    /// The annotation text, typically referencing an event or signal name.
    pub text: Option<Cow<'a, str>>,
}

impl<'a> fmt::Display for Hkanno<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Header (global animation properties)
        writeln!(f, "# hkanno v2")?;
        writeln!(f, "# numOriginalFrames: {}", self.num_original_frames)?;
        writeln!(f, "# duration: {}", self.duration)?;
        writeln!(f, "# numAnnotationTracks: {}", self.annotation_tracks.len())?;
        writeln!(f)?;

        // Each track block
        for track in &self.annotation_tracks {
            writeln!(f, "trackName: {}", track.track_name.as_deref().unwrap_or(NULL_STR))?;
            writeln!(f, "# numAnnotations: {}", track.annotations.len())?;

            for ann in &track.annotations {
                let text = ann.text.as_deref().unwrap_or(NULL_STR);
                writeln!(f, "{:.6} {}", ann.time, text)?;
            }

            // Separate tracks by one blank line
            writeln!(f)?;
        }

        Ok(())
    }
}

/// Parses the annotation part of the hkanno text (the inverse of [`Hkanno`]'s `Display`).
///
/// Only `annotation_tracks` can be edited as text; `ptr`, `numOriginalFrames` and
/// `duration` come from the original file, so the caller keeps them.
///
/// Strings are borrowed from `text`.
///
/// # Rules
/// - blank lines and `#` lines are ignored
/// - `trackName: <name>` (case-insensitive) starts a new track; `␀` means "no name"
/// - `<time> <text>` adds an annotation to the current track
///   (a dummy unnamed track is created when no `trackName:` came before)
/// - an unparsable time becomes `NaN` (the editor's diagnostics report it before saving)
///
/// # Example
/// ```
/// use serde_hkx_for_gui::hkanno::annotation_tracks_from_text;
///
/// let tracks = annotation_tracks_from_text("trackName: Root\n0.100000 MCO_DodgeOpen");
/// assert_eq!(tracks[0].track_name.as_deref(), Some("Root"));
/// assert_eq!(tracks[0].annotations[0].text.as_deref(), Some("MCO_DodgeOpen"));
/// ```
pub fn annotation_tracks_from_text(text: &str) -> Vec<AnnotationTrack<'_>> {
    /// `␀` is how `Display` writes a null string.
    fn non_null(s: &str) -> Option<Cow<'_, str>> {
        (s != NULL_STR).then_some(Cow::Borrowed(s))
    }

    let mut tracks = Vec::new();
    let mut current: Option<AnnotationTrack<'_>> = None;

    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        // e.g., `trackName: Root`
        if let Some((head, name)) = line.split_once(':')
            && head.trim_end().eq_ignore_ascii_case("trackName")
        {
            tracks.extend(current.take());
            current = Some(AnnotationTrack { track_name: non_null(name.trim()), annotations: Vec::new() });
            continue;
        }

        if line.starts_with('#') {
            continue;
        }

        // e.g., `0.100000 MCO_DodgeOpen`
        let (time, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        current
            .get_or_insert_with(|| AnnotationTrack { track_name: None, annotations: Vec::new() })
            .annotations
            .push(Annotation { time: parse_float_prefix(time), text: non_null(rest.trim()) });
    }

    tracks.extend(current);
    tracks
}

/// JS `parseFloat`: the longest leading number, or `NaN`.
///
/// e.g., `"0.5s"` -> `0.5`, `"abc"` -> `NaN`
fn parse_float_prefix(s: &str) -> f32 {
    let end = s.find(|c: char| !(c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E'))).unwrap_or(s.len());
    // Shrink until it parses, e.g., `1e` -> `1`.
    (1..=end).rev().find_map(|len| s[..len].parse::<f32>().ok()).unwrap_or(f32::NAN)
}

/// The one object whose class inherits from `hkaAnimation`. e.g. `hkaSplineCompressedAnimation`
fn find_animation(document: &Document<'_>) -> Result<ObjId, HkannoError> {
    let base = document.schema.find("hkaAnimation").ok_or(HkannoError::MissingHkaAnimationClass)?;
    let mut animations = document.objects().filter(|(_, object)| object.class.is_a(base)).map(|(id, _)| id);
    match (animations.next(), animations.count()) {
        (None, _) => Err(HkannoError::MissingHkaAnimationClass),
        (Some(id), 0) => Ok(id),
        (Some(_), others) => Err(HkannoError::MultipleHkaAnimationFound { count: others.saturating_add(1) }),
    }
}

/// Reads the annotations of an hkx or XML file.
///
/// `input`: path of the file. It is only used for its extension and in errors.
///
/// # Errors
/// The file is wrong, or it does not have exactly one animation.
///
/// # Example
/// ```no_run
/// use std::path::Path;
///
/// use serde_hkx_for_gui::hkanno::parse_as_hkanno;
///
/// # fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let path = Path::new("example.hkx"); // or xml
/// let hkanno = parse_as_hkanno(&std::fs::read(path)?, path)?;
/// println!("Number of frames: {}", hkanno.num_original_frames);
/// # Ok(())
/// # }
/// ```
pub fn parse_as_hkanno(bytes: &[u8], input: &Path) -> Result<Hkanno<'static>, HkannoError> {
    with_document(bytes, input, |document| read_hkanno(&document))?
}

fn read_hkanno(document: &Document<'_>) -> Result<Hkanno<'static>, HkannoError> {
    const FPS: f32 = 30.0;

    let id = find_animation(document)?;
    let animation = document.get(id).ok_or(HkannoError::MissingHkaAnimationClass)?;
    let duration = match animation.get("duration") {
        Some(Value::F32(duration)) => *duration,
        _ => return Err(HkannoError::MissingField { class: animation.class.name, field: "duration" }),
    };
    let num_original_frames = match animation.get("numFrames") {
        Some(Value::I32(frames)) => *frames,
        // Rather than adding 1, it's likely rounding up.
        _ => (duration * FPS).ceil() as i32,
    };

    let tracks_class = struct_of(animation.class, "annotationTracks")?;
    let annotations_class = struct_of(tracks_class, "annotations")?;
    let annotation_tracks = structs(animation.get("annotationTracks"))
        .map(|track| AnnotationTrack {
            track_name: text_of(tracks_class, track, "trackName"),
            annotations: structs(field_of(tracks_class, track, "annotations"))
                .map(|annotation| Annotation {
                    time: match field_of(annotations_class, annotation, "time") {
                        Some(Value::F32(time)) => *time,
                        _ => 0.0,
                    },
                    text: text_of(annotations_class, annotation, "text"),
                })
                .collect(),
        })
        .collect();
    Ok(Hkanno { ptr: Cow::Owned(document.name(id).to_string()), num_original_frames, duration, annotation_tracks })
}

/// The fields of each struct in an array.
fn structs<'d, 'a>(array: Option<&'d Value<'a>>) -> impl Iterator<Item = &'d [Value<'a>]> {
    let elements = match array {
        Some(Value::Array(elements)) => elements.as_slice(),
        _ => &[],
    };
    elements.iter().filter_map(|element| match element {
        Value::Struct(fields) => Some(&**fields),
        _ => None,
    })
}

fn field_of<'d, 'a>(class: &Class, fields: &'d [Value<'a>], name: &str) -> Option<&'d Value<'a>> {
    let (index, _) = class.field(name)?;
    fields.get(index)
}

fn text_of(class: &Class, fields: &[Value<'_>], name: &str) -> Option<Cow<'static, str>> {
    match field_of(class, fields, name) {
        Some(Value::String(Some(text))) => Some(Cow::Owned(text.to_string())),
        _ => None,
    }
}

/// The root motion of an animation: how the whole character moves over time.
///
/// One `[x, y, z, w]` per sample of `hkaDefaultAnimatedReferenceFrame`, evenly spaced over the
/// animation: `x y z` is the position, `w` the turn around the up axis in radians.
/// Empty: the file has none, so the character stays in place.
///
/// # Errors
/// If the file cannot be parsed.
pub fn parse_root_motion(bytes: &[u8], input: &Path) -> Result<Vec<[f32; 4]>, HkannoError> {
    let samples = with_document(bytes, input, |document| {
        let mut samples = Vec::new();
        for (_, object) in document.objects().filter(|(_, o)| o.class.name == "hkaDefaultAnimatedReferenceFrame") {
            samples = match object.get("referenceFrameSamples") {
                Some(Value::Pod(bytes)) => vectors(bytes).collect(),
                Some(Value::Array(elements)) => elements
                    .iter()
                    .flat_map(|element| match element {
                        Value::Pod(bytes) => vectors(bytes),
                        _ => vectors(&[]),
                    })
                    .collect(),
                _ => Vec::new(),
            };
        }
        samples
    })?;
    Ok(samples)
}

/// Little endian bytes -> vectors
fn vectors(bytes: &[u8]) -> impl Iterator<Item = [f32; 4]> {
    let (numbers, _) = bytes.as_chunks::<4>();
    let (vectors, _) = numbers.as_chunks::<4>();
    vectors.iter().map(|vector| vector.map(f32::from_le_bytes))
}

/// Custom error type for hkanno parsing operations.
#[derive(Debug, snafu::Snafu)]
pub enum HkannoError {
    /// The file could not be read or written.
    #[snafu(transparent)]
    Hkx { source: hkx_io::Error },

    /// No `hkaAnimation`-derived class found
    MissingHkaAnimationClass,

    /// expected one `hkaAnimation` per `hkx`, but multiple were obtained. Got count: {count}
    MultipleHkaAnimationFound { count: usize },

    /// `{class}` has no `{field}`
    MissingField { class: &'static str, field: &'static str },
}

#[cfg(test)]
mod tests {
    use std::{borrow::Cow, path::Path};

    use super::*;

    #[test]
    fn test_hkanno_to_string_format() {
        // Dummy Hkanno with 2 tracks and optional text
        let hkanno = Hkanno {
            ptr: Cow::Borrowed("#0003"),
            num_original_frames: 10,
            duration: 0.8,
            annotation_tracks: vec![
                AnnotationTrack {
                    track_name: Some(Cow::Borrowed("Track1")),
                    annotations: vec![
                        Annotation { time: 0.1, text: Some(Cow::Borrowed("Start")) },
                        Annotation { time: 0.5, text: Some(Cow::Borrowed("Mid")) },
                    ],
                },
                AnnotationTrack {
                    track_name: Some(Cow::Borrowed("Track2")),
                    annotations: vec![
                        Annotation { time: 0.3, text: Some(Cow::Borrowed("Alt1")) },
                        Annotation {
                            time: 0.7,
                            text: None, // missing text
                        },
                    ],
                },
            ],
        };

        assert_eq!(&hkanno.ptr, "#0003");

        let output = hkanno.to_string();

        // Header checks
        assert!(output.contains("# numOriginalFrames: 10"));
        assert!(output.contains("# duration: 0.8"));
        assert!(output.contains("# numAnnotationTracks: 2"));

        // Track1 checks
        assert!(output.contains("trackName: Track1"));
        assert!(output.contains("# numAnnotations: 2"));
        assert!(output.contains("0.100000 Start"));
        assert!(output.contains("0.500000 Mid"));

        // Track2 checks
        assert!(output.contains("trackName: Track2"));
        assert!(output.contains("0.300000 Alt1"));
        // None text replaced by NULL_STR
        assert!(output.contains("0.700000 \u{2400}"));
    }

    #[test]
    #[ignore = "Requires local file"]
    fn test_parse_as_hkanno_from_file_path() {
        let path = "../../../dummy/convert/input/MCO_Dodge-B-1.xml";
        let bytes = std::fs::read(path).expect("Failed to read test HKX file");

        let hkanno = parse_as_hkanno(&bytes, Path::new(path)).expect("Failed to parse HKX file as Hkanno");

        dbg!(&hkanno);

        println!("Parsed Hkanno:\n{}", hkanno);
    }
}
