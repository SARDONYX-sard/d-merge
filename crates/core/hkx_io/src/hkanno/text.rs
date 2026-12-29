//! [`Hkanno`] <-> text. The format is in the docs of [`super`].

use std::{borrow::Cow, fmt};

use super::{Annotation, AnnotationTrack, Hkanno};

/// `␀`, how a null string is written: text can only tell an empty one.
const NULL: &str = "\u{2400}";

impl fmt::Display for Hkanno<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "# hkanno v2")?;
        writeln!(f, "# numOriginalFrames: {}", self.num_original_frames)?;
        writeln!(f, "# duration: {}", self.duration)?;
        writeln!(f, "# numAnnotationTracks: {}", self.annotation_tracks.len())?;
        writeln!(f)?;

        for track in &self.annotation_tracks {
            writeln!(f, "{track}")?;
        }
        Ok(())
    }
}

impl fmt::Display for AnnotationTrack<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "trackName: {}", self.track_name.as_deref().unwrap_or(NULL))?;
        writeln!(f, "# numAnnotations: {}", self.annotations.len())?;

        for Annotation { time, text } in &self.annotations {
            writeln!(f, "{time:.6} {}", text.as_deref().unwrap_or(NULL))?;
        }
        Ok(())
    }
}

/// Reads the tracks of a text. The strings are borrowed from it.
///
/// | Line               | Meaning                                                              |
/// | ------------------ | -------------------------------------------------------------------- |
/// | `trackName: Root`  | A new track. The case of `trackName` does not matter.                |
/// | `0.1 MCO_Recovery` | An annotation of the track. Before any track: of one without a name. |
/// | `# ...`, blank     | Nothing                                                              |
///
/// It never fails, because the text is read while the user is typing: a time that is not a number is `NaN`.
/// `hkanno_lsp` shows these as errors in the editor.
///
/// # Example
/// ```
/// let tracks = hkx_io::hkanno::parse_tracks("trackName: Root\n0.100000 MCO_DodgeOpen\n0.2 \u{2400}");
/// assert_eq!(tracks[0].track_name.as_deref(), Some("Root"));
/// assert_eq!(tracks[0].annotations[0].text.as_deref(), Some("MCO_DodgeOpen"));
/// assert_eq!(tracks[0].annotations[1].text, None);
/// ```
#[must_use]
pub fn parse_tracks(text: &str) -> Vec<AnnotationTrack<'_>> {
    let mut tracks: Vec<AnnotationTrack<'_>> = Vec::new();

    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        if let Some(name) = track_name(line) {
            tracks.push(AnnotationTrack { track_name: non_null(name), annotations: Vec::new() });
            continue;
        }
        if line.starts_with('#') {
            continue;
        }

        let annotation = parse_annotation(line);
        match tracks.last_mut() {
            Some(track) => track.annotations.push(annotation),
            None => tracks.push(AnnotationTrack { track_name: None, annotations: vec![annotation] }),
        }
    }
    tracks
}

/// `trackName: Root` -> `Root`
fn track_name(line: &str) -> Option<&str> {
    let (key, name) = line.split_once(':')?;
    key.trim_end().eq_ignore_ascii_case("trackName").then(|| name.trim())
}

/// `0.100000 MCO_DodgeOpen` -> `0.1`, `MCO_DodgeOpen`
fn parse_annotation(line: &str) -> Annotation<'_> {
    let (time, text) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    Annotation { time: parse_time(time), text: non_null(text.trim()) }
}

fn non_null(text: &str) -> Option<Cow<'_, str>> {
    (text != NULL).then_some(Cow::Borrowed(text))
}

/// The number at the start, as `parseFloat` of JavaScript does. e.g. `0.5s` -> `0.5`, `1e` -> `1`, `abc` -> `NaN`
fn parse_time(text: &str) -> f32 {
    let is_of_number = |c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.' | 'e' | 'E');
    let end = text.find(|c| !is_of_number(c)).unwrap_or(text.len());

    (1..=end).rev().find_map(|end| text.get(..end)?.parse().ok()).unwrap_or(f32::NAN)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "\
# hkanno v2
# numOriginalFrames: 10
# duration: 0.8
# numAnnotationTracks: 3

trackName: Root
# numAnnotations: 2
0.100000 Start
0.500000 \u{2400}

trackName: \u{2400}
# numAnnotations: 0

trackName: 
# numAnnotations: 1
0.300000 with a: colon

";

    fn sample() -> Hkanno<'static> {
        let annotation = |time, text: Option<&'static str>| Annotation { time, text: text.map(Cow::Borrowed) };
        let track = |name: Option<&'static str>, annotations| AnnotationTrack {
            track_name: name.map(Cow::Borrowed),
            annotations,
        };
        Hkanno {
            num_original_frames: 10,
            duration: 0.8,
            annotation_tracks: vec![
                track(Some("Root"), vec![annotation(0.1, Some("Start")), annotation(0.5, None)]),
                track(None, Vec::new()),
                track(Some(""), vec![annotation(0.3, Some("with a: colon"))]),
            ],
        }
    }

    #[test]
    fn the_text_is_read_as_it_was_written() {
        assert_eq!(sample().to_string(), TEXT);
        assert_eq!(sample().with_text(TEXT), sample());
        assert_eq!(sample().with_text(&TEXT.replace('\n', "\r\n")), sample());
    }

    #[test]
    fn strings_are_borrowed_from_the_text() {
        let tracks = parse_tracks("trackName: Root\n0.1 Start");
        assert!(matches!(tracks[0].track_name, Some(Cow::Borrowed("Root"))));
        assert!(matches!(tracks[0].annotations[0].text, Some(Cow::Borrowed("Start"))));
    }

    #[test]
    fn what_the_user_types_is_read_leniently() {
        let tracks = parse_tracks("  0.1   Early  \nTRACKNAME : Root\n# trackName: Comment\n0.2");
        let names: Vec<_> = tracks.iter().map(|track| track.track_name.as_deref()).collect();
        assert_eq!(names, [None, Some("Root")]);
        assert_eq!(tracks[0].annotations, [Annotation { time: 0.1, text: Some("Early".into()) }]);
        assert_eq!(tracks[1].annotations, [Annotation { time: 0.2, text: Some("".into()) }]);
    }

    #[test]
    fn a_time_is_the_number_at_the_start() {
        for (text, time) in [("0.5", 0.5), ("0.5s", 0.5), ("1e", 1.0), ("1.2.3", 1.2), ("-1", -1.0), ("2\u{e9}", 2.0)] {
            assert!((parse_time(text) - time).abs() < f32::EPSILON, "{text}");
        }
        for text in ["", "abc", "e5", "inf"] {
            assert!(parse_time(text).is_nan(), "{text}");
        }
    }
}
