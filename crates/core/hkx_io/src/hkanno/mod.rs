//! Reads and edits the annotations of an animation as text (hkanno v2).
//!
//! An annotation is a named event at a time of an animation. e.g. at 0.25 seconds of a walk, `FootLeft` plays the
//! sound of a step. Mods add their own, such as `MCO_DodgeOpen`: from here on, the attack can be canceled by a dodge.
//! They are in tracks, one for each bone.
//!
//! ```text
//! .hkx / .xml --Hkanno::read--> Hkanno --to_string--> text
//!                                                      | the user edits it
//! .hkx / .xml <--apply_to------ Hkanno <--with_text----+
//! ```
//!
//! # The text
//! ```text
//! # hkanno v2
//! # numOriginalFrames: 38          <- hkaSplineCompressedAnimation.numFrames
//! # duration: 1.5                  <- hkaAnimation.duration, in seconds
//! # numAnnotationTracks: 2         <- hkaAnimation.annotationTracks.len()
//!
//! trackName: PairedRoot            <- hkaAnnotationTrack.trackName
//! # numAnnotations: 2              <- hkaAnnotationTrack.annotations.len()
//! 0.100000 MCO_DodgeOpen           <- hkaAnnotationTrackAnnotation.time, text
//! 0.400000 MCO_DodgeClose
//!
//! trackName: ␀                     <- null, which is not the same as an empty name
//! # numAnnotations: 0
//! ```
//! Lines with `#` are only for the reader: editing them changes nothing. See [`parse_tracks`] for how it is read.

mod document;
mod text;

use std::borrow::Cow;

pub use self::text::parse_tracks;

pub type Result<T, E = Error> = core::result::Result<T, E>;

/// The annotations of one animation.
///
/// Its strings are borrowed from the document or the text it was read from. [`Self::into_owned`] keeps it for longer.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Hkanno<'a> {
    /// e.g. `38`
    pub num_original_frames: i32,
    /// Seconds.
    pub duration: f32,
    pub annotation_tracks: Vec<AnnotationTrack<'a>>,
}

/// The annotations of one bone.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnnotationTrack<'a> {
    /// The bone. e.g. `NPC Root [Root]`. `None`: null.
    pub track_name: Option<Cow<'a, str>>,
    pub annotations: Vec<Annotation<'a>>,
}

/// An event at a time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Annotation<'a> {
    /// Seconds from the start of the animation.
    pub time: f32,
    /// e.g. `MCO_DodgeOpen`. `None`: null.
    pub text: Option<Cow<'a, str>>,
}

impl Hkanno<'_> {
    /// The same animation with the tracks of an edited text.
    #[must_use]
    pub fn with_text<'t>(&self, text: &'t str) -> Hkanno<'t> {
        Hkanno {
            num_original_frames: self.num_original_frames,
            duration: self.duration,
            annotation_tracks: parse_tracks(text),
        }
    }

    /// Copies everything borrowed.
    #[must_use]
    pub fn into_owned(self) -> Hkanno<'static> {
        Hkanno {
            num_original_frames: self.num_original_frames,
            duration: self.duration,
            annotation_tracks: self.annotation_tracks.into_iter().map(AnnotationTrack::into_owned).collect(),
        }
    }
}

impl AnnotationTrack<'_> {
    fn into_owned(self) -> AnnotationTrack<'static> {
        AnnotationTrack {
            track_name: self.track_name.map(owned),
            annotations: self.annotations.into_iter().map(Annotation::into_owned).collect(),
        }
    }
}

impl Annotation<'_> {
    fn into_owned(self) -> Annotation<'static> {
        Annotation { time: self.time, text: self.text.map(owned) }
    }
}

fn owned(text: Cow<'_, str>) -> Cow<'static, str> {
    Cow::Owned(text.into_owned())
}

#[derive(Debug, snafu::Snafu)]
#[non_exhaustive]
pub enum Error {
    /// The file could not be read or written.
    #[snafu(transparent)]
    Hkx { source: crate::Error },

    /// e.g. a behavior or a skeleton.
    #[snafu(display("it has no animation (`hkaAnimation`)"))]
    NoAnimation,

    /// It is not known which one is meant.
    #[snafu(display("it has {count} animations (`hkaAnimation`), but only one is supported"))]
    SeveralAnimations { count: usize },

    /// The class is not as known here.
    #[snafu(display("`{class}` has no `{field}`"))]
    MissingField { class: &'static str, field: &'static str },
}
