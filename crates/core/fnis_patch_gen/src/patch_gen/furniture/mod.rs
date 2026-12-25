//! Furniture: `fu` and `fuo` of a list, into `mt_behavior.xml`.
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
//! Conditions are the options of a list, and these that FNIS adds (see `options`):
//! - `F`, `L`: the first and the last animation of a group
//! - `h-`, `h+`: head tracking stops at the start, and is back at the end
//! - `o+`, `o-`: animation objects appear at the start, and disappear at the end
pub(super) mod one_anim;
pub(super) mod one_group;
mod options;
