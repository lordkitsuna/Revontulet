//! What Y4M does not hold, in FFmpeg's and the encoders' words.

use revontulet::ChromaLocation;
use revontulet::Chromaticity;
use revontulet::ColourDescription;
use revontulet::ColourPrimaries;
use revontulet::HdrMetadata;
use revontulet::MatrixCoefficients;
use revontulet::Rational;
use revontulet::TransferFunction;

/// What Y4M does not hold, as FFmpeg's `setparams` takes it.
pub(crate) fn colour_words(colour: ColourDescription) -> Vec<String> {
    let primaries = match colour.primaries {
        ColourPrimaries::Bt709 => Some("bt709"),
        ColourPrimaries::Bt470M => Some("bt470m"),
        ColourPrimaries::Bt470Bg => Some("bt470bg"),
        ColourPrimaries::Smpte170M => Some("smpte170m"),
        ColourPrimaries::Smpte240M => Some("smpte240m"),
        ColourPrimaries::Film => Some("film"),
        ColourPrimaries::Bt2020 => Some("bt2020"),
        ColourPrimaries::DciP3 => Some("smpte431"),
        ColourPrimaries::DisplayP3 => Some("smpte432"),
        ColourPrimaries::SmpteSt428 => Some("smpte428"),
        ColourPrimaries::Ebu3213 => Some("jedec-p22"),
        _ => None,
    };
    let transfer = match colour.transfer {
        TransferFunction::Bt709 => Some("bt709"),
        TransferFunction::Smpte170M => Some("smpte170m"),
        TransferFunction::Linear => Some("linear"),
        TransferFunction::Srgb => Some("iec61966-2-1"),
        TransferFunction::Bt2020TenBit => Some("bt2020-10"),
        TransferFunction::Bt2020TwelveBit => Some("bt2020-12"),
        TransferFunction::Pq => Some("smpte2084"),
        TransferFunction::Hlg => Some("arib-std-b67"),
        TransferFunction::Gamma22 => Some("bt470m"),
        TransferFunction::Gamma28 => Some("bt470bg"),
        TransferFunction::Smpte240M => Some("smpte240m"),
        TransferFunction::Log100 => Some("log100"),
        TransferFunction::Log316 => Some("log316"),
        TransferFunction::Iec61966_2_4 => Some("iec61966-2-4"),
        TransferFunction::Bt1361 => Some("bt1361e"),
        TransferFunction::SmpteSt428 => Some("smpte428"),
        _ => None,
    };
    let matrix = match colour.matrix {
        MatrixCoefficients::Bt709 => Some("bt709"),
        MatrixCoefficients::Bt470Bg => Some("bt470bg"),
        MatrixCoefficients::Smpte170M => Some("smpte170m"),
        MatrixCoefficients::Bt2020NonConstant => Some("bt2020nc"),
        MatrixCoefficients::Bt2020Constant => Some("bt2020c"),
        MatrixCoefficients::Fcc => Some("fcc"),
        MatrixCoefficients::Smpte240M => Some("smpte240m"),
        MatrixCoefficients::YCgCo => Some("ycgco"),
        MatrixCoefficients::SmpteSt2085 => Some("smpte2085"),
        MatrixCoefficients::ChromaticityNonConstant => Some("chroma-derived-nc"),
        MatrixCoefficients::ChromaticityConstant => Some("chroma-derived-c"),
        MatrixCoefficients::ICtCp => Some("ictcp"),
        _ => None,
    };
    [
        ("color_primaries", primaries),
        ("color_trc", transfer),
        ("colorspace", matrix),
    ]
    .into_iter()
    .filter_map(|(name, value)| value.map(|value| format!("{name}={value}")))
    .collect()
}

/// For `-chroma_sample_location`.
pub(crate) fn chroma_location_word(location: ChromaLocation) -> Option<&'static str> {
    match location {
        ChromaLocation::Left => Some("left"),
        ChromaLocation::Center => Some("center"),
        ChromaLocation::TopLeft => Some("topleft"),
        ChromaLocation::Top => Some("top"),
        ChromaLocation::BottomLeft => Some("bottomleft"),
        ChromaLocation::Bottom => Some("bottom"),
        _ => None,
    }
}

/// The screen and the brightness of an HDR video, as settings of x265.
pub(crate) fn hdr_for_x265(hdr: &HdrMetadata) -> Vec<String> {
    // x265 counts in steps of 0.00002, and of 0.0001 candela per square metre.
    let screen = screen(
        hdr,
        |value| format!("{:.0}", value * 50_000.0),
        |value| format!("{:.0}", value * 10_000.0),
    );
    let mut words: Vec<String> = screen
        .map(|screen| format!("master-display={screen}"))
        .into_iter()
        .collect();
    if let Some(light) = hdr.content_light {
        words.push(format!(
            "max-cll={},{}",
            light.max_content, light.max_frame_average
        ));
    }
    words
}

/// The same as settings of SVT-AV1.
pub(crate) fn hdr_for_av1(hdr: &HdrMetadata) -> Vec<String> {
    let screen = screen(
        hdr,
        |value| format!("{value:.5}"),
        |value| format!("{value:.4}"),
    );
    let mut words: Vec<String> = screen
        .map(|screen| format!("mastering-display={screen}"))
        .into_iter()
        .collect();
    if let Some(light) = hdr.content_light {
        words.push(format!(
            "content-light={},{}",
            light.max_content, light.max_frame_average
        ));
    }
    words
}

/// The screen as both encoders write it. `None` if the file tells only a part of it.
fn screen(
    hdr: &HdrMetadata,
    place: impl Fn(f64) -> String,
    brightness: impl Fn(f64) -> String,
) -> Option<String> {
    let screen = hdr.mastering_display?;
    let point = |at: Chromaticity| format!("({},{})", place(number(at.x)), place(number(at.y)));
    Some(format!(
        "G{}B{}R{}WP{}L({},{})",
        point(screen.green?),
        point(screen.blue?),
        point(screen.red?),
        point(screen.white?),
        brightness(number(screen.max_luminance?)),
        brightness(number(screen.min_luminance?)),
    ))
}

#[expect(clippy::cast_precision_loss, reason = "it is rounded more later")]
pub(crate) fn number(value: Rational) -> f64 {
    value.numerator as f64 / value.denominator as f64
}

#[cfg(test)]
mod tests {
    use revontulet::ContentLight;
    use revontulet::MasteringDisplay;

    use super::*;

    #[test]
    fn encoders_are_told_about_the_screen() {
        let at = |x, y| {
            Some(Chromaticity::new(
                Rational::new(x, 1000),
                Rational::new(y, 1000),
            ))
        };
        let mut screen = MasteringDisplay::default();
        screen.red = at(680, 320);
        screen.green = at(265, 690);
        screen.blue = at(150, 60);
        screen.white = at(313, 329);
        screen.max_luminance = Some(Rational::new(1000, 1));
        let mut hdr = HdrMetadata::default();
        hdr.mastering_display = Some(screen);
        hdr.content_light = Some(ContentLight::new(900, 300));
        assert_eq!(
            hdr_for_x265(&hdr),
            ["max-cll=900,300"],
            "no half of a screen"
        );
        screen.min_luminance = Some(Rational::new(1, 200));
        hdr.mastering_display = Some(screen);
        assert_eq!(
            hdr_for_x265(&hdr),
            [
                "master-display=G(13250,34500)B(7500,3000)R(34000,16000)WP(15650,16450)\
                 L(10000000,50)",
                "max-cll=900,300"
            ],
            "x265"
        );
        assert_eq!(
            hdr_for_av1(&hdr),
            [
                "mastering-display=G(0.26500,0.69000)B(0.15000,0.06000)R(0.68000,0.32000)\
                 WP(0.31300,0.32900)L(1000.0000,0.0050)",
                "content-light=900,300"
            ],
            "SVT-AV1"
        );
    }
}
