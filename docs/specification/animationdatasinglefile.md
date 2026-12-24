# `animationdatasinglefile.txt`(adsf) Format Specification

## Project structure

```txt
  project_names len: usize
  project_names: Vec<String>(.txt extension)
  Animation Data
  Motion Data
```

## Display format

Very important line number in `animationdatasinglefile.txt`

```txt
// comment
... skip line display

line number: content
```

## Hands on

```c
  1: 429                                  // <-- project_names line len == project_names_len
  2: ChickenProject.txt                   // <-- project_name start
  3: HareProject.txt
  4: AtronachFlame.txt
  5: AtronachFrostProject.txt
  6: AtronachStormProject.txt
   :...
430: WoodenBow.txt                        // <-- project_name end

// ChickenProject.txt
431: 328                                  // <-- line range (header + anim data block + motion block + empty line 1, hard coding with mod)

// header
432: 1                                    // <-- lead_int (maybe only 1)
433: 3                                    // <-- project_assets_len: usize
435: Behaviors\ChickenBehavior.hkx        // <-- project_asset[0]
436: Characters\ChickenCharacter.hkx      // <-- project_asset[1]
437: Character Assets\skeleton.HKX        // <-- project_asset[2]
439: 1                                    // <-- has motion data (1/0): bool

// clip_anim_blocks

// clip_anim_blocks[0]
440: TurnRight[mirrored]                  // <-- name: &str
441: 18                                   // <-- clip_id: &str
442: 1                                    // <-- play_back_speed: f32
443: 0                                    // <-- crop_start_local_time: f32
444: 0                                    // <-- crop_end_local_time: f32
445: 0                                    // <--  trigger_names_len: usize
// clip_anim_blocks[1]
446: MainIdle                             // <-- name: &str
447: 12                                   // <-- clip_id: &str
448: 1                                    // <-- play_back_speed: f32
449: 0                                    // <-- crop_start_local_time: f32
450: 0                                    // <-- crop_end_local_time: f32
451: 1                                    // <--  trigger_names_len: usize
452: clipEnd:6.65767                      // <--  trigger_name[0]: &str
   :...

// clip_motion_blocks 431 + 328 = 759 line th
760: 219                                  // <--- line range(This means, 219 line is `clip_anim_blocks`)

// clip_anim_blocks[0]
761: 0                                    // <--- clip_id: &str
762: 1.33333                              // <--- duration: f32
763: 1                                    // <--- translation_len: usize
764: 1.33333 0 0 0                        // <--- translations { time: 1.3333, x: 0, y: 0, z: 0 } (no transition)
765: 1                                    // <--- rotation_len: usize
766: 1.33333 0 0 0 1                      // <--- rotations { time: 1.33333, x: 0, y: 0, z: 0, w: 1 } (no rotation)
   :...
```

## Patch files

A patch is a folder for each project and a file for each block. Most of it is Nemesis' syntax, but newer mods
(e.g. Bskyr) also use **Pandora syntax**, which Nemesis does not know: it stops at such files (its error 2004). d-merge reads both.

| File                                 | Syntax of   | Meaning                                                      |
| ------------------------------------ | ----------- | ------------------------------------------------------------ |
| `$header$/$header$.txt`              | Nemesis     | the list of the projects                                     |
| `DefaultMale~1/$header$.txt`         | Nemesis     | the header of a project: from `lead_int` to `has motion data`|
| `DefaultMale~1/Jump~42.txt`          | Nemesis     | the clip `Jump` with the id 42                               |
| `DefaultMale~1/42.txt`               | Nemesis     | its motion                                                   |
| `DefaultMale~1/Slide~slide$0.txt`    | Nemesis     | a new clip of the mod `slide`                                |
| `DefaultMale~1/slide$0.txt`          | Nemesis     | its motion                                                   |
| `pigproject/`                        | **Pandora** | the same as `pigproject~1/`                                  |
| `pigproject/TurnRight.txt`           | **Pandora** | a clip without its id in the name: it is line 2 of the file  |
| `pigproject/$header$.txt` with `6` first | **Pandora** | the number of lines that follow, before `lead_int`       |
| `pigproject/$order$.txt`             | **Pandora** | the file names of a new project, in the order to write them  |

If `$order$.txt` and the files of its folder differ, d-merge shows an error in `Strict` and only logs it in `Lenient`.

The patch editor writes Pandora syntax as Nemesis' when a work is exported as `Nemesis`: the ids are added, and
`$order$.txt` and the number of lines are left out. As `Nemesis Ext`, which only d-merge reads, the files stay as they are.
