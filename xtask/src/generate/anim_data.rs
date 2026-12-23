//! `cargo xtask gen anim-data`: the text of the animation data in `resource/xml/templates` -> the templates of
//! d-merge in `resource/assets/templates`. To change the data, edit the text and run this.

use std::{fs, path::Path};

use skyrim_anim_data::{Str, adsf::Adsf, asdsf::Asdsf, packed::Packed};

use crate::Result;

pub(crate) fn run(ws: &Path) -> Result {
    generate(ws, "animationdatasinglefile", |text| {
        let adsf = Adsf::parse(text).map_err(|e| e.to_string())?;
        Ok(adsf.to_texts()?)
    })?;
    generate(ws, "animationsetdatasinglefile", |text| {
        let asdsf = Asdsf::parse(text).map_err(|e| e.to_string())?;
        Ok(asdsf.to_texts())
    })
}

/// `to_texts`: the name and the text of each project.
fn generate(ws: &Path, stem: &str, to_texts: impl Fn(&str) -> Result<Vec<(Str<'_>, String)>>) -> Result {
    let input = ws.join("resource/xml/templates/meshes").join(stem).with_extension("txt");
    let text = fs::read_to_string(&input).map_err(|e| format!("{}: {e}", input.display()))?;
    let texts = to_texts(&text).map_err(|e| format!("{}: {e}", input.display()))?;

    let packed = Packed { projects: texts.iter().map(|(name, text)| (&**name, &**text)).collect() };
    if !packed.to_text().lines().eq(text.lines()) {
        return Err(format!("{}: the text would not come out as it is", input.display()).into());
    }

    let output = ws.join("resource/assets/templates/meshes").join(stem).with_extension("bin");
    fs::write(&output, packed.to_bytes().ok_or("over 4 GiB")?)?;
    println!("generated: {}", output.display());
    Ok(())
}
