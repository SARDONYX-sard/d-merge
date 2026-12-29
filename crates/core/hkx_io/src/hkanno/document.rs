//! [`Hkanno`] <-> the animation of a [`Document`].

use std::{borrow::Cow, path::Path};

use hkx::{
    Document, ObjId, Object, Value,
    schema::{Class, Field},
};

use super::{Annotation, AnnotationTrack, Error, Hkanno, Result};
use crate::{Format, to_bytes, with_document};

impl Hkanno<'static> {
    /// Reads the annotations of an hkx or XML file. `path` is only shown in errors.
    ///
    /// To read more of the same file, use [`with_document`] and [`Hkanno::from_document`].
    ///
    /// # Errors
    /// The content is wrong, or it does not have exactly one animation.
    pub fn read(bytes: &[u8], path: &Path) -> Result<Self> {
        with_document(bytes, path, |document| Ok(Hkanno::from_document(&document)?.into_owned()))?
    }
}

impl<'a> Hkanno<'a> {
    /// Reads the annotations of a document. The strings are borrowed from it.
    ///
    /// # Errors
    /// It does not have exactly one animation.
    pub fn from_document(document: &'a Document<'_>) -> Result<Self> {
        let (_, animation) = find_animation(document)?;
        let fields = Fields { class: animation.class, values: &animation.fields };
        let duration = fields.number("duration").ok_or_else(|| missing(animation.class, "duration"))?;

        Ok(Self {
            num_original_frames: match fields.get("numFrames") {
                Some(Value::I32(frames)) => *frames,
                _ => frames_of(duration),
            },
            duration,
            annotation_tracks: fields.structs("annotationTracks").map(AnnotationTrack::from_fields).collect(),
        })
    }
}

impl Hkanno<'_> {
    /// Replaces the frame count, the duration and the annotations of the animation in a document. The strings are not
    /// copied: the document borrows them.
    ///
    /// # Errors
    /// The document does not have exactly one animation.
    pub fn write_to<'d>(&'d self, document: &mut Document<'d>) -> Result<()> {
        let (id, _) = find_animation(document)?;
        let animation = document.get_mut(id).ok_or(Error::NoAnimation)?;

        let tracks_class = struct_class(animation.class, "annotationTracks")?;
        let tracks: Result<_> = self.annotation_tracks.iter().map(|track| track.to_value(tracks_class)).collect();

        set(animation, "annotationTracks", Value::Array(tracks?))?;
        set(animation, "duration", Value::F32(self.duration))?;
        // Only `hkaSplineCompressedAnimation` has it.
        if let Some(frames) = animation.get_mut("numFrames") {
            *frames = Value::I32(self.num_original_frames);
        }
        Ok(())
    }

    /// Puts the annotations into the hkx or XML file they are of, and returns it in `format`. `path` is only shown in
    /// errors.
    ///
    /// # Errors
    /// The content is wrong, or it does not have exactly one animation.
    pub fn apply_to(&self, bytes: &[u8], format: Format, path: &Path) -> Result<Vec<u8>> {
        with_document(bytes, path, |document| {
            // Needed for the lifetime: this one also borrows from `self`.
            let mut document = document;
            self.write_to(&mut document)?;
            Ok(to_bytes(&mut document, format, path)?)
        })?
    }
}

impl<'a> AnnotationTrack<'a> {
    fn from_fields(track: Fields<'a, '_>) -> Self {
        let annotations = track.structs("annotations").map(|annotation| Annotation {
            time: annotation.number("time").unwrap_or_default(),
            text: annotation.text("text"),
        });
        Self { track_name: track.text("trackName"), annotations: annotations.collect() }
    }
}

impl AnnotationTrack<'_> {
    fn to_value(&self, class: &'static Class) -> Result<Value<'_>> {
        let annotation_class = struct_class(class, "annotations")?;
        let annotations: Result<_> = self
            .annotations
            .iter()
            .map(|Annotation { time, text }| {
                struct_value(annotation_class, [("time", Value::F32(*time)), ("text", string(text.as_deref()))])
            })
            .collect();

        let name = string(self.track_name.as_deref());
        struct_value(class, [("trackName", name), ("annotations", Value::Array(annotations?))])
    }
}

/// The one object that is an animation. e.g. of `hkaSplineCompressedAnimation`, which inherits from `hkaAnimation`.
fn find_animation<'d, 'a>(document: &'d Document<'a>) -> Result<(ObjId, &'d Object<'a>)> {
    let base = document.schema.find("hkaAnimation").ok_or(Error::NoAnimation)?;
    let mut animations = document.objects().filter(|(_, object)| object.class.is_a(base));

    let first = animations.next().ok_or(Error::NoAnimation)?;
    match animations.count() {
        0 => Ok(first),
        others => Err(Error::SeveralAnimations { count: others.saturating_add(1) }),
    }
}

/// The frames of an animation that does not store their number. Only `hkaSplineCompressedAnimation` does.
///
/// e.g. `1.25` seconds -> `38`
fn frames_of(duration: f32) -> i32 {
    /// The animations of Skyrim are sampled 30 times in a second.
    const FRAMES_PER_SECOND: f32 = 30.0;

    #[expect(
        clippy::as_conversions,
        clippy::cast_possible_truncation,
        reason = "a whole number; `as` keeps a wrong duration in range"
    )]
    let frames = (duration * FRAMES_PER_SECOND).ceil() as i32;
    frames
}

/// The fields of an object, or of a struct in it.
///
/// `'d`: the borrow of the document. `'a`: what the document borrows from.
struct Fields<'d, 'a> {
    class: &'static Class,
    /// In the order of [`Class::fields`].
    values: &'d [Value<'a>],
}

impl<'d, 'a> Fields<'d, 'a> {
    fn get(&self, field: &str) -> Option<&'d Value<'a>> {
        let (index, _) = self.class.field(field)?;
        self.values.get(index)
    }

    fn number(&self, field: &str) -> Option<f32> {
        match self.get(field)? {
            Value::F32(number) => Some(*number),
            _ => None,
        }
    }

    /// `None`: null.
    fn text(&self, field: &str) -> Option<Cow<'d, str>> {
        match self.get(field)? {
            Value::String(text) => text.as_deref().map(Cow::Borrowed),
            _ => None,
        }
    }

    /// The elements of an array of structs.
    fn structs(&self, field: &'static str) -> impl Iterator<Item = Self> + use<'d, 'a> {
        let elements = match self.get(field) {
            Some(Value::Array(elements)) => elements.as_slice(),
            _ => &[],
        };
        let class = struct_class(self.class, field).ok();
        elements.iter().filter_map(move |element| match element {
            Value::Struct(values) => Some(Self { class: class?, values }),
            _ => None,
        })
    }
}

/// The class of the structs in a field. e.g. `annotationTracks` of `hkaAnimation` -> `hkaAnnotationTrack`
fn struct_class(class: &'static Class, field: &'static str) -> Result<&'static Class> {
    match class.field(field) {
        Some((_, Field { class: Some(inner), .. })) => Ok(inner),
        _ => Err(missing(class, field)),
    }
}

fn struct_value<'a, const N: usize>(
    class: &'static Class,
    fields: [(&'static str, Value<'a>); N],
) -> Result<Value<'a>> {
    let mut object = Object::new(class);
    for (field, value) in fields {
        set(&mut object, field, value)?;
    }
    Ok(Value::Struct(object.fields))
}

fn set<'a>(object: &mut Object<'a>, field: &'static str, value: Value<'a>) -> Result<()> {
    let class = object.class;
    *object.get_mut(field).ok_or_else(|| missing(class, field))? = value;
    Ok(())
}

fn string(text: Option<&str>) -> Value<'_> {
    Value::String(text.map(Cow::Borrowed))
}

const fn missing(class: &Class, field: &'static str) -> Error {
    Error::MissingField { class: class.name, field }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_files::{ANIMATION, animations};

    const PATH: &str = "walk.hkx";

    #[test]
    fn the_annotations_of_a_file_are_read() {
        let hkanno = Hkanno::read(ANIMATION.as_bytes(), Path::new(PATH)).unwrap();
        assert_eq!((hkanno.num_original_frames, hkanno.duration), (38, 1.25));
        let text = "trackName: Root\n0.25 FootLeft\n0.5 \u{2400}\ntrackName: \u{2400}";
        assert_eq!(hkanno, hkanno.with_text(text));
    }

    #[test]
    fn strings_are_borrowed_from_the_document() {
        with_document(ANIMATION.as_bytes(), Path::new(PATH), |document| {
            let hkanno = Hkanno::from_document(&document).unwrap();
            assert!(matches!(hkanno.annotation_tracks[0].track_name, Some(Cow::Borrowed("Root"))));
        })
        .unwrap();
    }

    #[test]
    fn edited_annotations_are_in_the_file_of_each_format() {
        let path = Path::new(PATH);
        let edited = Hkanno { num_original_frames: 60, duration: 2.0, annotation_tracks: Vec::new() }
            .with_text("trackName: \u{2400}\n0.5 MCO_DodgeOpen\ntrackName: Foot\n1 \u{2400}\n1.5 A <b>");

        for format in [Format::Amd64, Format::Win32, Format::Xml] {
            let bytes = edited.apply_to(ANIMATION.as_bytes(), format, path).unwrap();
            assert_eq!(Hkanno::read(&bytes, path).unwrap(), edited, "{format:?}");
        }
    }

    #[test]
    fn a_file_must_have_one_animation() {
        let error = |count| Hkanno::read(animations(count).as_bytes(), Path::new(PATH)).unwrap_err();
        assert!(matches!(error(0), Error::NoAnimation));
        assert!(matches!(error(3), Error::SeveralAnimations { count: 3 }));
    }

    #[test]
    fn frames_are_rounded_up() {
        assert_eq!((frames_of(1.25), frames_of(1.0)), (38, 30));
    }
}
