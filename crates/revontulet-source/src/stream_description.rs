//! Joins what the video and its container say into the clip's properties, the
//! way FFmpeg does: the container only fills in what the video leaves out.

use revontulet_api::Chromaticity;
use revontulet_api::ColourRange;
use revontulet_api::ContentLight;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::MasteringDisplay;
use revontulet_api::Rational;
use revontulet_demux::VideoTrack;
use revontulet_vulkan::FrameRate;
use revontulet_vulkan::PictureInfo;

use crate::colour_codes;
use crate::frame_index::FrameIndex;
use crate::video_packets::VideoPackets;

/// H.273's code for "unspecified".
const UNSPECIFIED: u8 = 2;
/// Chromaticities are stored in steps of 1/50000.
const CHROMATICITY_STEPS: i64 = 50_000;
/// Luminances are stored in steps of 1/10000 cd/m2.
const LUMINANCE_STEPS: i64 = 10_000;

/// Frame rates that files mean when they round.
pub(crate) const COMMON_RATES: [Rational; 10] = [
    Rational::new(24_000, 1001),
    Rational::new(24, 1),
    Rational::new(25, 1),
    Rational::new(30_000, 1001),
    Rational::new(30, 1),
    Rational::new(48, 1),
    Rational::new(50, 1),
    Rational::new(60_000, 1001),
    Rational::new(60, 1),
    Rational::new(120, 1),
];

/// The properties all frames share.
pub(crate) fn properties(track: &VideoTrack, picture: &PictureInfo) -> FrameProperties {
    let mut properties = FrameProperties::default();
    let stream = &picture.colour;
    let container = &track.colour;
    let known =
        |stream: Option<u8>, container: Option<u8>| stream.or(container).unwrap_or(UNSPECIFIED);
    let colour = &mut properties.colour;
    colour.primaries = colour_codes::primaries(known(stream.primaries, container.primaries));
    colour.transfer = colour_codes::transfer(known(stream.transfer, container.transfer));
    colour.matrix = colour_codes::matrix(known(stream.matrix, container.matrix));
    colour.range = match stream.is_full_range.or(container.is_full_range) {
        Some(true) => ColourRange::Full,
        Some(false) => ColourRange::Limited,
        None => ColourRange::Unspecified,
    };
    let location = stream.chroma_location.or(container.chroma_location);
    if let Some(location) = location {
        colour.chroma_location = colour_codes::chroma_location(location);
    }
    // Here the container counts first, also as with FFmpeg.
    let container_aspect = track.pixel_aspect.map(|size| (size.width, size.height));
    properties.pixel_aspect = container_aspect
        .or(picture.pixel_aspect)
        .and_then(|(width, height)| Rational::new(width.into(), height.into()).reduced());
    // The files with fields go to FFmpeg.
    properties.field_order = FieldOrder::Progressive;
    properties.hdr.mastering_display = stream_display(picture).or_else(|| container_display(track));
    let stream_light = picture
        .hdr
        .content_light
        .map(|light| ContentLight::new(light.max_content.into(), light.max_frame_average.into()));
    properties.hdr.content_light = stream_light.or_else(|| {
        let light = container.content_light?;
        Some(ContentLight::new(
            light.max_content,
            light.max_frame_average,
        ))
    });
    properties
}

fn stream_display(picture: &PictureInfo) -> Option<MasteringDisplay> {
    let found = picture.hdr.mastering_display?;
    let at = |point: revontulet_vulkan::Chromaticity| {
        Some(Chromaticity::new(
            Rational::new(point.x.into(), CHROMATICITY_STEPS),
            Rational::new(point.y.into(), CHROMATICITY_STEPS),
        ))
    };
    let mut display = MasteringDisplay::default();
    display.red = at(found.red);
    display.green = at(found.green);
    display.blue = at(found.blue);
    display.white = at(found.white);
    display.min_luminance = Some(Rational::new(found.min_luminance.into(), LUMINANCE_STEPS));
    display.max_luminance = Some(Rational::new(found.max_luminance.into(), LUMINANCE_STEPS));
    Some(display)
}

fn container_display(track: &VideoTrack) -> Option<MasteringDisplay> {
    let found = track.colour.mastering_display?;
    let at = |point: revontulet_demux::Chromaticity| {
        Some(Chromaticity::new(
            in_steps(point.x, CHROMATICITY_STEPS),
            in_steps(point.y, CHROMATICITY_STEPS),
        ))
    };
    let mut display = MasteringDisplay::default();
    display.red = at(found.red);
    display.green = at(found.green);
    display.blue = at(found.blue);
    display.white = at(found.white);
    display.min_luminance = Some(in_steps(found.min_luminance, LUMINANCE_STEPS));
    display.max_luminance = Some(in_steps(found.max_luminance, LUMINANCE_STEPS));
    Some(display)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "the cast saturates, and the steps are small numbers"
)]
fn in_steps(value: f64, steps: i64) -> Rational {
    Rational::new((value * steps as f64).round() as i64, steps)
}

/// The clip's constant frame rate, if every frame's time agrees with one.
/// `stated` is what the video itself says.
pub(crate) fn frame_rate(source: &VideoPackets, stated: Option<FrameRate>) -> Option<Rational> {
    let (frames, time_base) = (&source.frames, source.time_base);
    let mut rates = Vec::new();
    if let Some(nanoseconds) = source.track.frame_nanoseconds {
        let exact = Rational::new(1_000_000_000, i64::try_from(nanoseconds).ok()?);
        rates.extend(common_rate(exact));
        rates.extend(exact.reduced());
    }
    if let Some(rate) = stated {
        let stated = Rational::new(
            i64::try_from(rate.numerator).ok()?,
            i64::try_from(rate.denominator).ok()?,
        );
        rates.extend(stated.reduced());
    }
    if let Some(average) = average_rate(frames, time_base) {
        rates.extend(common_rate(average));
        rates.extend(average.reduced());
    }
    frames.frame_rate(time_base, &rates)
}

/// Frames per second from the first frame to the last.
fn average_rate(frames: &FrameIndex, time_base: Rational) -> Option<Rational> {
    let steps = i64::try_from(frames.frame_count().checked_sub(1)?).ok()?;
    let length = frames
        .time(frames.frame_count() - 1)?
        .checked_sub(frames.time(0)?)?;
    let rate = Rational::new(
        steps.checked_mul(time_base.denominator)?,
        length.checked_mul(time_base.numerator)?,
    );
    (rate.numerator > 0 && rate.denominator > 0).then_some(rate)
}

/// The common rate that `rate` is within a two-thousandth of. The common ones
/// are at least twice as far apart.
fn common_rate(rate: Rational) -> Option<Rational> {
    COMMON_RATES.into_iter().find(|common| {
        let left = i128::from(rate.numerator) * i128::from(common.denominator);
        let right = i128::from(common.numerator) * i128::from(rate.denominator);
        (left - right).abs() * 2000 < right
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_rates_are_recognised() {
        let nanoseconds = |time| common_rate(Rational::new(1_000_000_000, time));
        assert_eq!(nanoseconds(41_708_333), Some(Rational::new(24_000, 1001)));
        assert_eq!(nanoseconds(41_666_666), Some(Rational::new(24, 1)));
        assert_eq!(nanoseconds(33_366_667), Some(Rational::new(30_000, 1001)));
        assert_eq!(nanoseconds(66_666_667), None, "15 frames a second");
    }
}
