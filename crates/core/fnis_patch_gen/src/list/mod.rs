//! What is made of one `FNIS_*_List.txt`: a module for each syntax of a list.
//!
//! Alternate animations (`AAprefix`, `AAset`) are in `crate::alternate`: most of that is for all mods together.
//!
//! # How to read a template of FNIS
//! The comments of the generators quote `$...$` of
//! `FNIS Behavior SE 7.6\tools\GenerateFNIS_for_Users\templates\*_TEMPLATE.txt`. What they mean was read from the code
//! of `GenerateFNISforUsers.exe` 7.6 (`MultiplyBlock`, `EvalModifier` and `EvalExpression`).
//!
//! Lines:
//!
//! | Template                          | Meaning                                                                   |
//! |-----------------------------------|---------------------------------------------------------------------------|
//! | `$fu$` ... `$$`                   | Once for each `fu` animation of all mods                                  |
//! | `$Furniture:fu/opt$` ... `$$`     | The same, with a name. `$Paired:pa/22$`: each takes 22 class indexes      |
//! | `$^ao$` ... `$^$`                 | Inside of such a block: once for each animation object of the animation   |
//! | `$-L$` ... `$-a$` ... `$-$`       | `if L { ... } else if a { ... }`. `$--$` is `else`                        |
//!
//! In a line:
//!
//! | Template                          | Meaning                                                                   |
//! |-----------------------------------|---------------------------------------------------------------------------|
//! | `$RI+3$`                          | The fourth class index of this block                                      |
//! | `$:AnimObj+&ao$`                  | A class index of the block with that name                                 |
//! | `$99/1$`, `$171/2$`               | A counter: 99, 100, 101 ... and 171, 173, 175 ...                         |
//! | `$-o\|A\|h\|B\|C$`                | `if o { A } else if h { B } else { C }`. `h,o`: both                      |
//! | `$Efu$`, `$Ffu$`, `$FXfu$`, `$M1$`| Event, `<mod>\<file>`, file without its extension, mod                    |
//! | `$T1$`, `$T2$`                    | Count of the triggers of the 1st actor, and of the 2nd (`2_...`)          |
//!
//! The conditions are the options of a list, and marks that FNIS adds itself, e.g. those in `furniture`.
mod adsf;
mod anim_var;
mod asdsf;
mod basic;
mod chair;
mod furniture;
mod offset_arm;
pub(crate) mod paired;
pub(crate) mod register;

use std::borrow::Cow;

use fast_hash::HashSet;
use fnis_list::{
    FNISList, SyntaxPattern,
    combinator::{Trigger, flags::FNISAnimFlags},
};

use crate::{
    adsf::AdsfPatch,
    asdsf::AsdsfPatch,
    collect::owned::OwnedFnisInjection,
    errors::FnisPatchGenerationError,
    havok::Patches,
    list::{anim_var::new_push_anim_vars_patch, paired::creature::NestedBehavior},
    output::AnimIoJob,
};

/// A patch with borrowed references to a single FNIS_*_List.txt file.
#[derive(Debug, Default)]
pub(super) struct OneListPatch<'a> {
    /// A set of raw animation path entries extracted from FNIS list files.
    ///
    /// Each element represents a relative path (e.g. `"..\\sample.hkx"`)
    ///
    /// # How should this information be used?
    /// referenced by a line such as:
    ///
    /// ```text
    /// b ..\sample.hkx
    /// ```
    ///
    /// in files like `character/FNISSample/animations/FNIS_FNISSample_List.txt`.
    ///
    /// These paths correspond to entries that will later be patched into
    /// `hkbCharacterStringData.animationNames` of each default behavior file
    /// (e.g. `defaultmale.xml`) as fully qualified paths such as
    /// `Animations\FNISSample\..\sample.hkx`.
    ///
    /// TODO: Names that differ only in case are the same file.
    pub animation_paths: HashSet<&'a str>,
    /// `hkbBehaviorGraphStringData.eventNames` of each master file(e.g. `0_master.xml`).
    ///
    /// Names that are there already can come again: `behavior_merge` leaves them out, also if only the case differs.
    pub events: HashSet<Cow<'a, str>>,

    /// `animationdatasinglefile.txt` patch
    pub adsf_patches: Vec<AdsfPatch<'a>>,
    /// `animationsetdatasinglefile.txt` patch
    pub asdsf_patches: Vec<AsdsfPatch<'a>>,

    /// Add/Replace one field/class patches to master file(e.g. `0_master.xml`).
    pub one_master_patches: Patches<'a>,
    /// Add/Replace/Remove array field patches to master file(e.g. `0_master.xml`).
    pub seq_master_patches: Patches<'a>,

    /// Add/Replace one field/class patches to master file(e.g. `mt_behavior.xml`).
    pub one_mt_behavior_patches: Patches<'a>,
    /// Add/Replace/Remove array field patches to master file(e.g. `mt_behavior.xml`).
    pub seq_mt_behavior_patches: Patches<'a>,

    /// Add/Replace one field/class, then array field patches to a behavior that the master refers to
    /// (e.g. `quadrupedbehavior.xml` of the bear).
    pub nested_behavior_patches: Vec<(&'static NestedBehavior, Patches<'a>, Patches<'a>)>,

    /// One group of furniture syntax must be pushed to the states of the Furniture root.
    /// Therefore, it is placed here to be pushed when the furniture root is generated.
    pub furniture_group_root_indexes: Vec<&'a str>,

    pub conversion_jobs: Vec<AnimIoJob>,
}

impl<'a> OneListPatch<'a> {
    /// Makes the character know the file, unless it does already (`-k`).
    fn register_file(&mut self, flags: FNISAnimFlags, anim_file: &'a str) {
        if flags.should_register_anim_file() {
            self.animation_paths.insert(anim_file);
        }
    }

    /// The events of `-T`: a script can only wait for an event that the master has.
    fn add_trigger_events<'t>(&mut self, triggers: impl IntoIterator<Item = &'t Trigger<'a>>)
    where
        'a: 't,
    {
        self.events.extend(triggers.into_iter().map(|trigger| Cow::Borrowed(trigger.event)));
    }

    /// Into the master behavior, e.g. `0_master.xml`.
    fn add_to_master(&mut self, (one, seq): (Patches<'a>, Patches<'a>)) {
        self.one_master_patches.extend(one);
        self.seq_master_patches.extend(seq);
    }

    /// Into `mt_behavior.xml`.
    fn add_to_mt_behavior(&mut self, (one, seq): (Patches<'a>, Patches<'a>)) {
        self.one_mt_behavior_patches.extend(one);
        self.seq_mt_behavior_patches.extend(seq);
    }
}

/// Generate from one list file.
pub(super) fn generate_patch<'a>(
    owned_data: &'a OwnedFnisInjection,
    list: FNISList<'a>,
    config: &crate::Config,
) -> Result<OneListPatch<'a>, FnisPatchGenerationError> {
    let mut out = OneListPatch::default();

    for pattern in list.patterns {
        match pattern {
            SyntaxPattern::Basic(animation) | SyntaxPattern::AnimObject(animation) => {
                basic::add(&mut out, owned_data, animation);
            }
            SyntaxPattern::Sequenced(sequence) => {
                for animation in sequence.animations {
                    basic::add(&mut out, owned_data, animation);
                }
            }
            SyntaxPattern::AnimVar(anim_var) => {
                out.seq_master_patches.extend(new_push_anim_vars_patch(&[anim_var], owned_data));
            }
            SyntaxPattern::OffsetArm(animation) => offset_arm::add(&mut out, owned_data, animation)?,
            SyntaxPattern::Chair(chair) => chair::add(&mut out, owned_data, &chair)?,
            SyntaxPattern::Furniture(furniture) => furniture::add(&mut out, owned_data, &furniture)?,
            SyntaxPattern::PairAndKillMove(animation) => paired::add(&mut out, owned_data, animation)?,
            SyntaxPattern::AltAnim(alt_anim) => {
                let (jobs, errors) = crate::alternate::alt_anim_to_oar(owned_data, alt_anim, config);
                if !errors.is_empty() {
                    return Err(FnisPatchGenerationError::FailedToConvertAltAnimToOAR { errors });
                }
                out.conversion_jobs.extend(jobs);
            }
        }
    }

    Ok(out)
}
