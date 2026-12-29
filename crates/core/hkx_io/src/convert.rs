//! Files -> files of another format.

use std::{
    fs,
    path::{Path, PathBuf},
};

use rayon::prelude::*;

use crate::{Content, Error, Format, Result, has_extension, to_bytes, to_xml, with_document};

/// Where [`convert_all`] writes to.
#[derive(Debug, Clone, Copy)]
pub struct OutputDir<'a, R> {
    pub dir: &'a Path,
    /// An input in one of these keeps its directories from there on. Any other input is written right into `dir`.
    ///
    /// e.g. with `C:/mod`: `C:/mod/meshes/a.hkx` -> `<dir>/meshes/a.xml`; without: `<dir>/a.xml`
    pub roots: &'a [R],
}

impl<R: AsRef<Path>> OutputDir<'_, R> {
    /// The output of an input file or directory.
    fn path_of(&self, input: &Path, is_dir: bool, format: Format) -> PathBuf {
        let inner = self.roots.iter().find_map(|root| input.strip_prefix(root).ok());
        let inner = inner.unwrap_or_else(|| input.file_name().unwrap_or_default().as_ref());

        let output = self.dir.join(inner);
        if is_dir { output } else { output.with_extension(format.as_extension()) }
    }
}

/// How far an input of [`convert_all`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Progress {
    Started,
    Done,
    Failed,
}

/// Converts several files and directories at the same time.
///
/// - `output`: `None` writes each one next to its input.
/// - `on_progress`: called from many threads, first with [`Progress::Started`], then with one of the others.
///
/// # Errors
/// The errors of the inputs that failed, in their order. The others are converted.
pub fn convert_all<P, R>(
    inputs: &[P],
    output: Option<OutputDir<'_, R>>,
    format: Format,
    on_progress: impl Fn(&P, Progress) + Sync,
) -> Result<(), Vec<Error>>
where
    P: AsRef<Path> + Sync,
    R: AsRef<Path> + Sync,
{
    let errors: Vec<Error> = inputs
        .par_iter()
        .filter_map(|input| {
            on_progress(input, Progress::Started);

            let path = input.as_ref();
            let output = output.as_ref().map(|output| output.path_of(path, path.is_dir(), format));
            let result = convert(path, output.as_deref(), format);

            on_progress(input, if result.is_ok() { Progress::Done } else { Progress::Failed });
            result.err()
        })
        .collect();
    if errors.is_empty() { Ok(()) } else { Err(errors) }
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

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::test_files::PROJECT;

    #[test]
    fn an_input_in_a_root_keeps_its_directories() {
        let output = OutputDir { dir: Path::new("out"), roots: &["mod", "other"] };
        let path_of = |input, is_dir| output.path_of(Path::new(input), is_dir, Format::Xml);

        assert_eq!(path_of("mod/meshes/a.hkx", false), Path::new("out/meshes/a.xml"));
        assert_eq!(path_of("other/a.hkx", false), Path::new("out/a.xml"));
        assert_eq!(path_of("mod/meshes", true), Path::new("out/meshes"));
        // Of no root: a directory with a similar name is another one.
        assert_eq!(path_of("mod2/meshes/a.hkx", false), Path::new("out/a.xml"));
    }

    #[test]
    fn only_the_extension_after_the_last_dot_is_replaced() {
        let output = OutputDir::<&str> { dir: Path::new("out"), roots: &[] };
        assert_eq!(output.path_of(Path::new("in/a.b.hkx"), false, Format::Xml), Path::new("out/a.b.xml"));
        assert_eq!(output.path_of(Path::new("in/mod 1.2"), true, Format::Xml), Path::new("out/mod 1.2"));
    }

    #[test]
    fn each_input_tells_its_progress_and_error() {
        let dir = std::env::temp_dir().join(format!("hkx_io_all_{}", std::process::id()));
        fs::create_dir_all(dir.join("in")).unwrap();
        let (good, broken) = (dir.join("in/good.xml"), dir.join("in/broken.xml"));
        fs::write(&good, PROJECT).unwrap();
        fs::write(&broken, "<hkpackfile>").unwrap();

        let progress = Mutex::new(Vec::new());
        let inputs = [broken.as_path(), good.as_path()];
        let output = OutputDir { dir: &dir.join("out"), roots: &[dir.as_path()] };
        let errors = convert_all(&inputs, Some(output), Format::Amd64, |input, step| {
            progress.lock().unwrap().push((*input, step));
        })
        .unwrap_err();
        let is_written = dir.join("out/in/good.hkx").is_file();
        fs::remove_dir_all(&dir).unwrap();

        assert!(is_written);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].to_string().contains("broken.xml"), "{}", errors[0]);

        let progress = progress.into_inner().unwrap();
        let of = |path: &Path| -> Vec<Progress> {
            progress.iter().filter(|(input, _)| *input == path).map(|(_, step)| *step).collect()
        };
        assert_eq!(of(&good), [Progress::Started, Progress::Done]);
        assert_eq!(of(&broken), [Progress::Started, Progress::Failed]);
    }

    #[test]
    fn a_directory_is_converted_and_its_errors_are_told() {
        let dir = std::env::temp_dir().join(format!("hkx_io_{}", std::process::id()));
        let (xml, hkx, back) = (dir.join("xml"), dir.join("hkx"), dir.join("back"));
        fs::create_dir_all(xml.join("inner")).unwrap();
        fs::write(xml.join("inner/a.xml"), PROJECT).unwrap();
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
}
