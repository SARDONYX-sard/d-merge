//! Small files for the tests.

/// A project: a root object that points to another one, which has a string.
pub(crate) const PROJECT: &str = r##"<?xml version="1.0" encoding="ascii"?>
<hkpackfile classversion="8" contentsversion="hk_2010.2.0-r1" toplevelobject="#0010">
<hksection name="__data__">
<hkobject name="#0010" class="hkRootLevelContainer" signature="0x2772c11e">
    <hkparam name="namedVariants" numelements="1">
        <hkobject>
            <hkparam name="name">strings</hkparam>
            <hkparam name="className">hkbProjectStringData</hkparam>
            <hkparam name="variant">#0011</hkparam>
        </hkobject>
    </hkparam>
</hkobject>
<hkobject name="#0011" class="hkbProjectStringData" signature="0x76ad60a">
    <hkparam name="animationPath">Animations</hkparam>
</hkobject>
</hksection>
</hkpackfile>"##;

/// An animation of 1.25 seconds that walks forward.
///
/// Its tracks: `Root` with `FootLeft` at 0.25 seconds and a null text at 0.5, and one without a name and annotations.
pub(crate) const ANIMATION: &str = r##"<?xml version="1.0" encoding="ascii"?>
<hkpackfile classversion="8" contentsversion="hk_2010.2.0-r1" toplevelobject="#0010">
<hksection name="__data__">
<hkobject name="#0010" class="hkaSplineCompressedAnimation" signature="0x792ee0bb">
    <hkparam name="type">HK_SPLINE_COMPRESSED_ANIMATION</hkparam>
    <hkparam name="duration">1.250000</hkparam>
    <hkparam name="extractedMotion">#0011</hkparam>
    <hkparam name="annotationTracks" numelements="2">
        <hkobject>
            <hkparam name="trackName">Root</hkparam>
            <hkparam name="annotations" numelements="2">
                <hkobject>
                    <hkparam name="time">0.250000</hkparam>
                    <hkparam name="text">FootLeft</hkparam>
                </hkobject>
                <hkobject>
                    <hkparam name="time">0.500000</hkparam>
                    <hkparam name="text">&#9216;</hkparam>
                </hkobject>
            </hkparam>
        </hkobject>
        <hkobject>
            <hkparam name="trackName">&#9216;</hkparam>
            <hkparam name="annotations" numelements="0"></hkparam>
        </hkobject>
    </hkparam>
    <hkparam name="numFrames">38</hkparam>
</hkobject>
<hkobject name="#0011" class="hkaDefaultAnimatedReferenceFrame" signature="0x6d85e445">
    <hkparam name="duration">1.250000</hkparam>
    <hkparam name="referenceFrameSamples" numelements="2">
        (0.000000 0.000000 0.000000 0.000000)
        (0.000000 96.500000 -1.000000 1.500000)
    </hkparam>
</hkobject>
</hksection>
</hkpackfile>"##;

/// A file of `count` animations with nothing in them.
pub(crate) fn animations(count: usize) -> String {
    let objects: String = (0..count)
        .map(|index| {
            format!("<hkobject name=\"#{index:04}\" class=\"hkaInterleavedUncompressedAnimation\"></hkobject>")
        })
        .collect();
    format!(
        "<hkpackfile classversion=\"8\" contentsversion=\"hk_2010.2.0-r1\"><hksection name=\"__data__\">\
         <hkobject name=\"#9999\" class=\"hkRootLevelContainer\"></hkobject>{objects}</hksection></hkpackfile>"
    )
}
