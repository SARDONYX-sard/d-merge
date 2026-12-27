//! errors of `This crate`
pub mod writer;

use std::{io, path::PathBuf};

use winnow_ext::ReadableError;

/// `behavior_merge` Error
#[derive(Debug, snafu::Snafu)]
#[snafu(visibility(pub))]
pub enum Error {
    /// {msg}
    Custom { msg: String },

    /// Applying the FNIS mod patch requires input for config.skyrim_data_dir_glob, but it is not provided.
    MissingSkyrimDataDirGlob,

    /// FNIS patch generation (`fnis_patch_gen`) error.
    #[snafu(transparent)]
    Fnis { source: fnis_patch_gen::Error },

    /// Failed to io: path = {path}, source = {source}
    #[snafu(display("Failed to io: path = {}, source = {source}", path.display()))]
    FailedIo { path: PathBuf, source: io::Error },

    /// Reading file Error count: {errors_len}
    FailedToReadOwnedPatches { errors_len: usize },

    /// Failed to read borrowed patches.(errors count: {errors_len})
    FailedToReadBorrowedPatches { errors_len: usize },

    /// Failure to read XML templates converted from patches and hkx.(error count: {errors_len})
    FailedToReadTemplates { errors_len: usize },

    /// - Json patch error count: {patch_errors_len}
    /// - Failure to apply `patch -> XML template`.(error count: {apply_errors_len})
    /// - Failed to generate hkx of XML templates.(error count: {hkx_errors_len})
    #[snafu(display("{}", source))]
    FailedToGenerateBehaviors { source: BehaviorGenerationError },

    /// [Apply patch Error] No such template `{template_name}`, and no mod has this hkx file.
    NotFoundTemplate { template_name: String },

    /// A patch does not fit to the template.
    #[snafu(display("[Apply patch Error to template file(`{template_name}`)]\n{source}\n"))]
    PatchError { template_name: String, source: hkx_patch::PatchError },

    /// Nemesis XML parsing error
    #[snafu(display("[Nemesis XML Patch Parsing Error `{}`]:\n{source}\n", path.display()))]
    NemesisXmlErr {
        /// input path
        path: PathBuf,
        source: hkx::ReadError,
    },

    /// A patch or the template of `animationdatasinglefile.txt` or `animationsetdatasinglefile.txt` is not valid.
    #[snafu(display("[Animation data Parse Error] {}:\n{source}", path.display()))]
    AnimParse { source: ReadableError, path: PathBuf },

    /// The template of the animation data is not one of this version.
    #[snafu(display("[Animation data template Error] {}: {source}", path.display()))]
    AnimPacked { source: skyrim_anim_data::packed::PackedError, path: PathBuf },

    /// A patch changes something that the template does not have.
    #[snafu(display("[Animation data Error] {mod_id}:\nthere is no `{name}` in `{target}` to change"))]
    MissingAnim { mod_id: String, target: String, name: String },

    /// The files of a new project and its `$order$.txt` (Pandora syntax, not in Nemesis) differ.
    #[snafu(display("[Animation data Error] {mod_id}:\n`$order$.txt` (Pandora syntax) of `{target}`: {difference}"))]
    AnimOrder { mod_id: String, target: String, difference: String },

    /// A patch does not fit to the template.
    #[snafu(display("[Animation data Error] {mod_id}:\n`{name}` in `{target}`: {source}"))]
    AnimPatchOutOfRange { mod_id: String, target: String, name: String, source: array_patch::OutOfRange },

    #[snafu(transparent)]
    AnimDataWrite { source: skyrim_anim_data::anim_data::WriteError },

    #[snafu(transparent)]
    AnimSetWrite { source: skyrim_anim_data::anim_set::WriteError },

    /// Event or variable names do not fit to their infos.
    #[snafu(display("[Event / variable names Error] {}:\n{source}", path.display()))]
    NamesError { path: PathBuf, source: NamesError },

    /// A patched template cannot be written.
    #[snafu(display("[hkx Write Error] {}:\n{source}", path.display()))]
    HkxWriteError { path: PathBuf, source: hkx::WriteError },

    /// A template cannot be read.
    #[snafu(display("[hkx template Read Error] {}:\n{source}", path.display()))]
    TemplateError { path: PathBuf, source: hkx::bytes::read::ReadError },

    /// An XML template cannot be read.
    #[snafu(display("[hkx template Read Error(XML)] {}:\n{source}", path.display()))]
    TemplateXmlError { path: PathBuf, source: hkx::xml::read::ReadError },

    /// The objects of a template cannot be numbered.
    #[snafu(display("[hkx template Id Error] {}:\n{source}", path.display()))]
    TemplateIdError { path: PathBuf, source: hkxcmd_ids::IdError },

    /// (De)Serialize json error
    #[snafu(display("[Json serde error] {}:\n {source}", path.display()))]
    JsonError {
        /// input path
        path: PathBuf,
        source: sonic_rs::Error,
    },

    /// Path must be utf-8.
    #[snafu(display("Expected utf-8 path. but got {}", path.display()))]
    NonUtf8Path { path: PathBuf },

    /// Failed to parse path as nemesis path
    #[snafu(display("Failed to parse path as nemesis path:\n{source}"))]
    FailedParseNemesisPatchPath { source: ReadableError },

    /// Failed to parse path as nemesis path
    #[snafu(display("No template matching this path was found.: {}", path.display()))]
    FailedToCastNemesisPathToTemplateKey { path: PathBuf },

    #[snafu(transparent)]
    ParsedAnimDataPathError { source: crate::behaviors::AnimDataPathParseError },

    #[snafu(transparent)]
    ParsedAnimSetPathError { source: crate::behaviors::AnimSetPathParseError },

    /// dir strip error
    #[snafu(transparent)]
    StripPrefixError { source: std::path::StripPrefixError },

    /// jwalk error
    #[snafu(transparent)]
    JwalkErr { source: jwalk::Error },

    #[snafu(transparent)]
    JoinError { source: tokio::task::JoinError },
}

/// Why the event or variable names of a behavior are wrong.
#[derive(Debug, Clone, PartialEq, Eq, snafu::Snafu)]
pub enum NamesError {
    #[snafu(display("there is no `{class}` with the id `{id}`"))]
    Missing { id: String, class: &'static str },

    #[snafu(display("the lengths of these arrays must be the same: {differences}\n  in {id} hkbBehaviorGraphData"))]
    Lengths { id: String, differences: String },
}

#[derive(Debug, Clone)]
pub struct BehaviorGenerationError {
    pub fnis_errors_errors_len: usize,
    pub owned_file_errors_len: usize,
    pub anim_data_errors_len: usize,
    pub anim_set_errors_len: usize,
    pub patch_errors_len: usize,
    pub apply_errors_len: usize,
    pub hkx_errors_len: usize,
}

impl core::fmt::Display for BehaviorGenerationError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        let Self {
            fnis_errors_errors_len: fnis_errors_len,
            owned_file_errors_len,
            anim_data_errors_len,
            anim_set_errors_len,
            patch_errors_len,
            apply_errors_len,
            hkx_errors_len,
        } = *self;

        if anim_data_errors_len == 0
            && fnis_errors_len == 0
            && anim_set_errors_len == 0
            && owned_file_errors_len == 0
            && patch_errors_len == 0
            && apply_errors_len == 0
            && hkx_errors_len == 0
        {
            return write!(f, "No errors.");
        }

        writeln!(f, "Behavior generation failed with the following errors:")?;
        if fnis_errors_len > 0 {
            writeln!(f, "-    Generating FNIS patch Error count: {fnis_errors_len}",)?;
        }
        if owned_file_errors_len > 0 {
            writeln!(f, "-    Reading file Error count: {owned_file_errors_len}",)?;
        }
        if anim_data_errors_len > 0 {
            writeln!(f, "- `animationdatasinglefile.txt` Error Count: {anim_data_errors_len}",)?;
        }
        if anim_set_errors_len > 0 {
            writeln!(f, "- `animationsetdatasinglefile.txt` Error Count: {anim_set_errors_len}",)?;
        }
        if patch_errors_len > 0 {
            writeln!(f, "-       Json Patch Error Count: {patch_errors_len}")?;
        }
        if apply_errors_len > 0 {
            writeln!(f, "- Apply Json Patch Error Count: {apply_errors_len}")?;
        }
        if hkx_errors_len > 0 {
            writeln!(f, "-     Generate hkx Error Count: {hkx_errors_len}")?;
        }
        Ok(())
    }
}

impl std::error::Error for BehaviorGenerationError {}

/// `Result` for this crate.
pub type Result<T, E = Error> = core::result::Result<T, E>;
