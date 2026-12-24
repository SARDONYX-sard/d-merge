//! For `character/behaviors/mt_behavior.xml` 1 file patch

use hkx_patch::hkx_value;
use rayon::prelude::*;

use crate::patch_gen::{Patches, classes::new_blend, new_class_patch};

/// FNIS XML(name="#5218") - `HeadTrackingOn`
pub(crate) const FNIS_AA_MT_AUTO_GEN_5218: &str = "#FNIS_aa_global_auto_gen5218";

/// FNIS XML(name="#5219") - `HeadTrackingOff`
pub(crate) const FNIS_AA_MT_AUTO_GEN_5219: &str = "#FNIS_aa_global_auto_gen5219";

/// FNIS XML(name="#5220") - `StartAnimatedCamera`
pub(crate) const FNIS_AA_MT_AUTO_GEN_5220: &str = "#FNIS_aa_global_auto_gen5220";

/// FNIS XML(name="#5221") - `EndAnimatedCamera`
pub(crate) const FNIS_AA_MT_AUTO_GEN_5221: &str = "#FNIS_aa_global_auto_gen5221";

/// FNIS XML(name="#5222") - `ClipTriggerArray`
pub(crate) const FNIS_AA_MT_AUTO_GEN_5222: &str = "#FNIS_aa_global_auto_gen5222";

/// FNIS XML(name="#5235") - `FNIS_BlendTransition1`(`#$:BlendTransition+&bl$`)
/// - duration: 0.6. What FNIS uses for each animation without the option `-B<seconds>`.
pub(crate) const FNIS_AA_MT_AUTO_GEN_5235: &str = "#FNIS_aa_global_auto_gen5235";

/// Generate the Havok class of `character/behaviors/mt_behavior.xml`.
///
/// These are classes that are generated only once per file.
///
/// # Note
/// Generated for alternate animations(FNIS_aa).
/// However, they are actually also reused in Offset Arm Animations, so they must be generated.
///
/// See: `FNIS Behavior SE 7.6\tools\GenerateFNIS_for_Users\templates\mt_behavior_TEMPLATE.txt`
pub(super) fn new_mt_global_patch<'a>(priority: usize) -> Patches<'a> {
    let single_events: [(&'static str, i32); 4] = [
        (FNIS_AA_MT_AUTO_GEN_5218, 18),  // HeadTrackingOn
        (FNIS_AA_MT_AUTO_GEN_5219, 20),  // HeadTrackingOff
        (FNIS_AA_MT_AUTO_GEN_5220, 461), // StartAnimatedCamera
        (FNIS_AA_MT_AUTO_GEN_5221, 462), // EndAnimatedCamera
    ];

    let mut patches: Patches<'a> = single_events
        .par_iter()
        .map(|&(class_index, id)| {
            new_class_patch(
                class_index,
                "hkbStateMachineEventPropertyArray",
                priority,
                hkx_value!({
                    "events": [
                        {
                            "id": id,
                            "payload": "#0000",
                        }
                    ]
                }),
            )
        })
        .collect();

    // ClipTriggerArray (#5222)
    patches.push(new_class_patch(
        FNIS_AA_MT_AUTO_GEN_5222,
        "hkbClipTriggerArray",
        priority,
        hkx_value!({
            "triggers": [
                {
                    "localTime": -0.2,
                    "event": { "id": 91, "payload": "#0000" }, // ChairNextClip
                    "relativeToEndOfClip": true,
                    "acyclic": false,
                    "isAnnotation": false
                },
                {
                    "localTime": 1.0,
                    "event": { "id": 20, "payload": "#0000" }, // HeadTrackingOff
                    "relativeToEndOfClip": false,
                    "acyclic": false,
                    "isAnnotation": false
                },
                {
                    "localTime": -1.0,
                    "event": { "id": 18, "payload": "#0000" }, // HeadTrackingOn
                    "relativeToEndOfClip": false,
                    "acyclic": false,
                    "isAnnotation": false
                }
            ]
        }),
    ));

    patches.push(new_blend(FNIS_AA_MT_AUTO_GEN_5235, "FNIS_BlendTransition1".into(), 0.6, priority));

    patches
}
