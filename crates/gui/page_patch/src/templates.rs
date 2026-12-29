//! Makes the templates from the user's Skyrim, once: at the first start there are none.
//!
//! In a directory that the user chooses later, they are only looked for: the user says when to make them.
//!
//! ```text
//! Unchecked ─> Working ─> Ready                 they are there, or were made from a Skyrim that was found
//!                ^ ^ └──> NeedsGame             none was found: the window asks for one
//!                | └──────────┘ picked, or typed as the data directory of the VFS mode
//!                └── Ready                      made again, from the window that the user opened
//! ```
//! A merge that is asked for before that waits: see [`Templates::is_ready_to_merge`].

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use egui_widgets::notify::Notification;
use game_templates::Game;
use gui_shared::{
    i18n::{I18nKey, I18nMap},
    job::Job,
    settings::pages::patch::PatchSettings,
};
use skyrim_data_dir::Runtime;

/// See the module docs.
#[derive(Debug, Default)]
pub(crate) struct Templates {
    /// `template_dir` of the settings that `state` is of.
    dir: String,
    /// `dir`, as the page shows it. e.g. `./.d_merge/templates` -> `D:\\d_merge\\.d_merge\\templates`
    shown_dir: String,
    state: State,
    /// They are made without asking: `dir` is that of the first start, not one that the user chose later.
    is_automatic: bool,
    /// `vfs.skyrim_data_dir` of the settings that was looked at last. See [`Self::is_given_a_game`].
    seen_data_dir: String,
    pub(crate) window: Window,
    /// The user (or `auto_run`) asked for a merge meanwhile.
    merge_wanted: bool,
}

#[derive(Debug, Default)]
enum State {
    #[default]
    Unchecked,
    Working(Job<Result<Outcome, Failure>>),
    Ready,
    NeedsGame,
}

/// The window that asks which Skyrim to make the templates from.
#[derive(Debug, Default)]
pub(crate) struct Window {
    pub(crate) is_open: bool,
    /// Being typed: it is that of the settings after [`Self::apply_template_dir`]. e.g. `./.d_merge/templates`
    pub(crate) template_dir: String,
    /// The `Data` directory to make them from. e.g. `D:\Steam\steamapps\common\Skyrim Special Edition\Data`
    pub(crate) data_dir: String,
    /// Why not from the directory that was tried last. Empty: there was none to try.
    pub(crate) error: String,
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    WereThere,
    Made {
        /// The `Data` directory.
        from: PathBuf,
        elapsed: Duration,
    },
}

/// Why there are no new templates.
#[derive(Debug)]
struct Failure {
    error: String,
    /// The ones from before are still there.
    has_templates: bool,
}

/// Which templates to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Wanted {
    Missing,
    /// Also those that are there.
    All,
}

impl Templates {
    /// As if they were there: nothing is looked for or made.
    #[cfg(test)]
    pub(crate) fn ready() -> Self {
        Self { state: State::Ready, ..Self::default() }
    }

    /// Call once per frame. Returns whether the merge that waited can start now.
    pub(crate) fn poll(
        &mut self,
        egui_ctx: &egui::Context,
        settings: &PatchSettings,
        notify: &mut Notification,
        i18n: &I18nMap,
    ) -> bool {
        let is_start = matches!(self.state, State::Unchecked);
        if is_start || self.dir != *settings.behavior.template_dir {
            self.set_dir(&settings.behavior.template_dir);
            self.window.template_dir.clone_from(&self.dir);
            self.is_automatic = is_start;
            self.seen_data_dir.clone_from(&settings.vfs.skyrim_data_dir);
            self.start(if is_start { Candidates::of(settings) } else { Candidates::None }, Wanted::Missing);
        } else if self.is_given_a_game(&settings.vfs.skyrim_data_dir) {
            self.window.is_open = false;
            self.start(Candidates::of(settings), Wanted::Missing);
        }

        let State::Working(job) = &self.state else { return false };
        if !job.is_finished() {
            show_progress(job, notify, i18n);
            egui_ctx.request_repaint_after(crate::SCAN_POLL_INTERVAL);
            return false;
        }
        self.finish(notify, i18n);
        matches!(self.state, State::Ready) && std::mem::take(&mut self.merge_wanted)
    }

    /// No Skyrim was found, and now the user has entered the data directory of one for the VFS mode.
    ///
    /// Looks at the disk only if `data_dir` is another than last time.
    fn is_given_a_game(&mut self, data_dir: &str) -> bool {
        let is_waiting = self.is_automatic && matches!(self.state, State::NeedsGame);
        if !is_waiting || self.seen_data_dir == data_dir {
            return false;
        }
        data_dir.clone_into(&mut self.seen_data_dir);
        game_templates::is_data_dir(Path::new(data_dir.trim()))
    }

    /// Can a merge start? If not, it is remembered, and the window is shown if that waits for the user.
    pub(crate) const fn is_ready_to_merge(&mut self) -> bool {
        match &mut self.state {
            State::Ready => return true,
            State::NeedsGame => self.window.is_open = true,
            State::Unchecked | State::Working(_) => {}
        }
        self.merge_wanted = true;
        false
    }

    fn set_dir(&mut self, dir: &str) {
        dir.clone_into(&mut self.dir);
        self.shown_dir = std::path::absolute(dir).map_or_else(|_| dir.to_owned(), |dir| dir.display().to_string());
    }

    /// The directory of the templates, for the page to show.
    #[inline]
    pub(crate) const fn shown_dir(&self) -> &str {
        self.shown_dir.as_str()
    }

    /// Not known yet whether they are there, or being made: nothing can read them now.
    #[inline]
    pub(crate) const fn is_working(&self) -> bool {
        matches!(self.state, State::Unchecked | State::Working(_))
    }

    /// The user wants to see where they are, or to make them again, maybe from another Skyrim.
    pub(crate) fn toggle_window(&mut self, settings: &PatchSettings) {
        self.window.is_open ^= true;
        self.window.template_dir.clone_from(&self.dir);
        if self.window.is_open && self.window.data_dir.is_empty() {
            self.window.detect(settings);
        }
    }

    /// The user wants all of them again, from the directory in the window.
    pub(crate) fn remake(&mut self, settings: &mut PatchSettings) {
        self.window.is_open = false;
        self.window.error.clear();
        self.window.apply_template_dir(settings);
        self.set_dir(&settings.behavior.template_dir);
        self.start(Candidates::Picked(PathBuf::from(self.window.data_dir.trim())), Wanted::All);
    }

    fn start(&mut self, candidates: Candidates, wanted: Wanted) {
        let template_dir = PathBuf::from(&self.dir);
        let total = game_templates::COUNT;
        let job = Job::spawn(total, move |done| make(&template_dir, candidates, wanted, (done, total)));
        self.state = State::Working(job);
    }

    fn finish(&mut self, notify: &mut Notification, i18n: &I18nMap) {
        let State::Working(job) = std::mem::take(&mut self.state) else { return };
        let panicked = |_| Err(Failure { error: "panicked".to_owned(), has_templates: false });
        self.state = match job.join().unwrap_or_else(panicked) {
            Ok(Outcome::WereThere) => State::Ready,
            Ok(Outcome::Made { from, elapsed }) => {
                let (label, seconds) = (i18n.t(I18nKey::TemplatesDone), elapsed.as_secs_f32());
                notify.success(format!("{label} {} ({seconds:.2}s)", from.display()));
                State::Ready
            }
            Err(Failure { error, has_templates }) => {
                tracing::error!("No templates: {error}");
                let none_tried = error.is_empty();
                self.window.is_open = true;
                self.window.error = if none_tried { i18n.t(I18nKey::TemplatesNone).to_owned() } else { error };
                if has_templates { State::Ready } else { State::NeedsGame }
            }
        };
    }
}

impl Window {
    /// The user is done with the directory of the templates.
    pub(crate) fn apply_template_dir(&self, settings: &mut PatchSettings) {
        let dir = self.template_dir.trim();
        if !dir.is_empty() && *settings.behavior.template_dir != *dir {
            settings.behavior.template_dir = dir.to_owned().into();
        }
    }

    /// Fills in the installed Skyrim. Returns whether there is one.
    pub(crate) fn detect(&mut self, settings: &PatchSettings) -> bool {
        let found = Candidates::of(settings).dirs().into_iter().find(|dir| game_templates::is_data_dir(dir));
        let Some(dir) = found else { return false };
        self.data_dir = dir.display().to_string();
        self.error.clear();
        true
    }
}

/// e.g. `Making the templates from Skyrim... (120/285)`. Nothing while it only looks whether they are there.
fn show_progress(job: &Job<Result<Outcome, Failure>>, notify: &mut Notification, i18n: &I18nMap) {
    let (done, total) = job.counts();
    if done > 0 {
        notify.info(format!("{} ({done}/{total})", i18n.t(I18nKey::TemplatesMaking)));
    }
}

/// Where a Skyrim may be.
#[derive(Debug)]
enum Candidates {
    /// The installed ones, and the data directory of the VFS mode (`data_dir`), if any.
    Found {
        data_dir: String,
        target: Runtime,
    },
    Picked(PathBuf),
    /// Only looks whether the templates are there.
    None,
}

impl Candidates {
    fn of(settings: &PatchSettings) -> Self {
        Self::Found { data_dir: settings.vfs.skyrim_data_dir.clone(), target: settings.behavior.target_runtime }
    }

    /// See [`search_order`]. The directory in the settings comes after the Skyrim of the target: it can be that of
    /// an Enderal.
    fn dirs(self) -> Vec<PathBuf> {
        let installed = |runtime: &Runtime| skyrim_data_dir::get_skyrim_data_dir(*runtime).ok();
        match self {
            Self::None => Vec::new(),
            Self::Picked(dir) => vec![dir],
            Self::Found { data_dir, target } => {
                let (skyrim, others) = search_order(target);
                let given = Some(data_dir.trim()).filter(|dir| !dir.is_empty()).map(PathBuf::from);
                skyrim.iter().filter_map(installed).chain(given).chain(others.iter().filter_map(installed)).collect()
            }
        }
    }
}

/// The Skyrim of the target's edition, and what else has templates, in the order to look at them.
///
/// Any edition will do for any target, so templates are kept if the target changes: the ids of the objects are the
/// same, and the format is that of the output. 17 of the 283 behaviors differ in a few values between LE and SE: they
/// look like memory that was never set (e.g. `flags` with unknown bits, a `nan`).
///
/// Skyrim comes before its Enderal, which has the same `Skyrim - Animations.bsa`, but in LE neither the DLC nor all
/// updates.
const fn search_order(target: Runtime) -> (&'static [Runtime], &'static [Runtime]) {
    match target {
        Runtime::Le | Runtime::Enderal => {
            (&[Runtime::Le], &[Runtime::Enderal, Runtime::Se, Runtime::Vr, Runtime::EnderalSe])
        }
        Runtime::Se | Runtime::Vr | Runtime::EnderalSe => {
            (&[Runtime::Se, Runtime::Vr], &[Runtime::EnderalSe, Runtime::Le, Runtime::Enderal])
        }
    }
}

/// Makes the `wanted` templates, from the first of `candidates` that has them.
///
/// Those of the DLC may be in none of them (e.g. the only one is an Enderal). That is no error, but the next start
/// looks again: the user may have installed a Skyrim that has them.
///
/// `(done, total)`: counts those that are there.
fn make(
    template_dir: &Path,
    candidates: Candidates,
    wanted: Wanted,
    (done, total): (&AtomicUsize, usize),
) -> Result<Outcome, Failure> {
    let start = Instant::now();
    let mut to_make = match wanted {
        Wanted::Missing => game_templates::missing(template_dir),
        Wanted::All => game_templates::remakable(template_dir),
    };
    let mut made_from = None;
    let mut error = String::new();

    // Nothing is missing after the first start, so no Skyrim is looked for.
    let dirs = if to_make.is_empty() { Vec::new() } else { candidates.dirs() };
    for dir in dirs {
        let there = total.saturating_sub(to_make.len());
        done.store(there, Ordering::Relaxed);

        let made = Game::open(&dir).and_then(|game| game_templates::make(&game, &to_make, template_dir, done));
        match made {
            Ok(()) => {
                if done.load(Ordering::Relaxed) > there {
                    made_from = Some(dir);
                }
                to_make = game_templates::missing(template_dir);
            }
            Err(e) => {
                tracing::warn!("No templates from {}: {e}", dir.display());
                error = e.to_string();
            }
        }

        if to_make.is_empty() {
            break;
        }
    }

    let is_enough = |missing: &[&str]| missing.iter().all(|name| game_templates::needs_dlc(name));
    if !is_enough(&to_make) {
        return Err(Failure { error, has_templates: is_enough(&game_templates::missing(template_dir)) });
    }
    if !to_make.is_empty() {
        tracing::warn!("No Skyrim with the DLC was found, so there are no templates for: {}", to_make.join(", "));
    }
    Ok(made_from.map_or(Outcome::WereThere, |from| Outcome::Made { from, elapsed: start.elapsed() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_without_skyrim_is_told() {
        let dir = std::env::temp_dir().join(format!("d_merge_no_skyrim_{}", std::process::id()));
        let picked = Candidates::Picked(dir.clone());
        let counts = (&AtomicUsize::new(0), 1);
        let failure = make(&dir.join("templates"), picked, Wanted::Missing, counts).unwrap_err();
        assert!(failure.error.contains("Skyrim - Animations.bsa"), "{failure:?}");
        assert!(!failure.has_templates);
        assert!(!dir.exists(), "nothing is written");
    }

    #[test]
    fn a_directory_of_the_user_is_only_looked_at() {
        let dir = std::env::temp_dir().join(format!("d_merge_chosen_{}", std::process::id()));
        let failure = make(&dir, Candidates::None, Wanted::Missing, (&AtomicUsize::new(0), 1)).unwrap_err();
        assert!(failure.error.is_empty() && !failure.has_templates);
        assert!(!dir.exists(), "nothing is written");
    }

    /// The templates are there, and the user picked a wrong directory to make them again from.
    #[test]
    fn a_failed_remake_keeps_the_templates() {
        let dir = std::env::temp_dir().join(format!("d_merge_remake_{}", std::process::id()));
        let count = game_templates::COUNT;
        for name in game_templates::missing(&dir) {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            // Animation data must be readable: this one has no projects.
            let content = if name.ends_with(".bin") { "DMANIM01\0\0\0\0" } else { "old" };
            std::fs::write(path, content).unwrap();
        }

        let counts = (&AtomicUsize::new(0), count);
        let failure = make(&dir, Candidates::Picked(dir.join("none")), Wanted::All, counts).unwrap_err();
        let kept = std::fs::read(dir.join(game_templates::NAMES[0])).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();

        assert!(failure.error.contains("Skyrim - Animations.bsa"), "{failure:?}");
        assert!(failure.has_templates, "a merge still works");
        assert_eq!(kept, b"old");
    }

    /// The registry can know no Skyrim: the directory of the VFS mode is then the last hope.
    #[test]
    fn the_data_directory_of_the_vfs_mode_is_looked_at() {
        let dirs = |data_dir: &str| Candidates::Found { data_dir: data_dir.to_owned(), target: Runtime::Se }.dirs();
        assert!(dirs(" D:/no_such_skyrim/Data ").contains(&PathBuf::from("D:/no_such_skyrim/Data")));
        assert!(!dirs(" ").iter().any(|dir| dir.as_os_str().is_empty()));
    }

    #[test]
    fn a_data_directory_entered_later_is_enough() {
        let dir = std::env::temp_dir().join(format!("d_merge_entered_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Skyrim - Animations.bsa"), "").unwrap();
        let entered = dir.display().to_string();
        let waiting = || Templates { state: State::NeedsGame, is_automatic: true, ..Templates::default() };

        let mut templates = waiting();
        assert!(!templates.is_given_a_game(&entered[..entered.len() - 1]), "still being typed");
        assert!(templates.is_given_a_game(&entered));
        assert!(!templates.is_given_a_game(&entered), "once");

        let mut chosen = Templates { is_automatic: false, ..waiting() };
        assert!(!chosen.is_given_a_game(&entered), "the user says when to make them there");
        let mut ready = Templates { state: State::Ready, ..waiting() };
        assert!(!ready.is_given_a_game(&entered));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_edition_is_looked_at_once() {
        for target in Runtime::ALL {
            let (skyrim, others) = search_order(target);
            let all: Vec<_> = skyrim.iter().chain(others).collect();
            assert_eq!(all.len(), Runtime::ALL.len());
            assert!(Runtime::ALL.iter().all(|runtime| all.contains(&runtime)), "{target}");
        }
    }

    #[test]
    fn a_merge_waits_for_the_user() {
        let mut templates = Templates { state: State::NeedsGame, ..Templates::default() };
        assert!(!templates.is_ready_to_merge());
        assert!(templates.merge_wanted);
        assert!(templates.window.is_open);

        templates.state = State::Ready;
        assert!(templates.is_ready_to_merge());
    }
}
