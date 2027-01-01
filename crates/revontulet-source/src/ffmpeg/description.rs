//! What a file's video track looks like.

use std::collections::HashMap;
use std::path::Path;

use revontulet_api::ChromaLocation;
use revontulet_api::Chromaticity;
use revontulet_api::ColourPrimaries;
use revontulet_api::ColourRange;
use revontulet_api::ContentLight;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::MasteringDisplay;
use revontulet_api::MatrixCoefficients;
use revontulet_api::Rational;
use revontulet_api::TransferFunction;

use super::arguments;
use super::pixel_format::PixelFormat;
use super::process;
use super::process::ProcessError;
use crate::SourceSettings;

/// What a file's video track looks like, taken from its first decoded frame.
#[derive(Clone, Debug)]
pub(crate) struct Description {
    pub(crate) codec: String,
    /// FFmpeg would take the name for a series of pictures.
    pub(crate) may_be_series: bool,
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// FFmpeg's name for `format`.
    pub(crate) pixel_format: String,
    /// See [`PixelFormat::detour`].
    pub(crate) detour: Option<&'static str>,
    pub(crate) format: PixelFormat,
    /// Seconds per unit of time.
    pub(crate) time_base: Rational,
    /// Frame rates the file claims, best guess first.
    pub(crate) frame_rates: Vec<Rational>,
    /// The properties all frames share.
    pub(crate) properties: FrameProperties,
}

impl Description {
    pub(crate) fn read(file: &Path, settings: &SourceSettings) -> Result<Self, ProcessError> {
        let mut values = HashMap::new();
        let mut command = arguments::probe(
            file,
            settings,
            &[
                "-read_intervals",
                "%+#1",
                "-show_entries",
                "stream=codec_name,time_base,avg_frame_rate,r_frame_rate,field_order\
                 :frame=width,height,pix_fmt,sample_aspect_ratio,color_range,color_space,color_primaries,\
                 color_transfer,chroma_location,interlaced_frame,top_field_first\
                 :frame_side_data:format=format_name",
                "-of",
                "default",
            ],
        );
        process::run(&mut command, |line| {
            if let Some((key, value)) = line.split_once('=') {
                values
                    .entry(key.to_owned())
                    .or_insert_with(|| value.to_owned());
            }
            Ok(())
        })?;
        Self::from_values(&values).map_err(ProcessError::Failed)
    }

    fn from_values(values: &HashMap<String, String>) -> Result<Self, String> {
        let get = |key: &str| values.get(key).map_or("", String::as_str);
        if values.is_empty() {
            return Err("it has no video track".to_owned());
        }
        let codec = get("codec_name").to_owned();
        let (Ok(width), Ok(height)) = (get("width").parse(), get("height").parse()) else {
            return Err(format!("FFmpeg cannot decode its video ({codec})"));
        };
        let found = get("pix_fmt");
        let pixel_format = PixelFormat::with_same_numbers(found).into_owned();
        let format = PixelFormat::from_name(&pixel_format)
            .ok_or_else(|| format!("its pixel format {found} is not supported yet"))?;
        let time_base = rational(get("time_base"))
            .filter(|base| base.numerator > 0 && base.denominator > 0)
            .ok_or("it has no time base")?;
        let mut properties = FrameProperties::default();
        let colour = &mut properties.colour;
        colour.primaries = primaries(get("color_primaries"));
        colour.transfer = transfer(get("color_transfer"));
        colour.matrix = matrix(get("color_space"));
        colour.range = match get("color_range") {
            _ if format.is_full_range => ColourRange::Full,
            "tv" => ColourRange::Limited,
            "pc" => ColourRange::Full,
            _ => ColourRange::Unspecified,
        };
        colour.chroma_location = chroma_location(get("chroma_location"));
        properties.field_order = match (get("interlaced_frame"), get("top_field_first")) {
            ("1", "1") => FieldOrder::TopFirst,
            ("1", _) => FieldOrder::BottomFirst,
            // One progressive frame says little about the others.
            _ if get("field_order") == "progressive" => FieldOrder::Progressive,
            _ => FieldOrder::Unspecified,
        };
        // N/A or 0:1 if it is unknown.
        properties.pixel_aspect = rational(&get("sample_aspect_ratio").replace(':', "/"))
            .filter(|aspect| aspect.numerator > 0 && aspect.denominator > 0);
        properties.hdr.mastering_display = mastering_display(&get);
        if let (Ok(max_content), Ok(average)) =
            (get("max_content").parse(), get("max_average").parse())
        {
            properties.hdr.content_light = Some(ContentLight::new(max_content, average));
        }
        let rates = [get("avg_frame_rate"), get("r_frame_rate")];
        Ok(Self {
            codec,
            may_be_series: get("format_name") == "image2",
            width,
            height,
            detour: PixelFormat::detour(found),
            pixel_format,
            format,
            time_base,
            frame_rates: rates
                .into_iter()
                .filter_map(rational)
                .filter(|rate| rate.numerator > 0 && rate.denominator > 0)
                .collect(),
            properties,
        })
    }
}

/// Reads `1/1000`.
pub(crate) fn rational(text: &str) -> Option<Rational> {
    let (numerator, denominator) = text.split_once('/')?;
    Some(Rational::new(
        numerator.parse().ok()?,
        denominator.parse().ok()?,
    ))
}

fn mastering_display<'text>(get: &impl Fn(&str) -> &'text str) -> Option<MasteringDisplay> {
    let colour = |x: &str, y: &str| Some(Chromaticity::new(rational(get(x))?, rational(get(y))?));
    let mut display = MasteringDisplay::default();
    display.red = colour("red_x", "red_y");
    display.green = colour("green_x", "green_y");
    display.blue = colour("blue_x", "blue_y");
    display.white = colour("white_point_x", "white_point_y");
    display.min_luminance = rational(get("min_luminance"));
    display.max_luminance = rational(get("max_luminance"));
    (display != MasteringDisplay::default()).then_some(display)
}

// Names that are not listed are newer than this code or mean "unknown".
// Either way nothing is known, and guessing is worse.

fn primaries(name: &str) -> ColourPrimaries {
    match name {
        "bt709" => ColourPrimaries::Bt709,
        "bt470m" => ColourPrimaries::Bt470M,
        "bt470bg" => ColourPrimaries::Bt470Bg,
        "smpte170m" => ColourPrimaries::Smpte170M,
        "smpte240m" => ColourPrimaries::Smpte240M,
        "film" => ColourPrimaries::Film,
        "bt2020" => ColourPrimaries::Bt2020,
        "smpte428" => ColourPrimaries::SmpteSt428,
        "smpte431" => ColourPrimaries::DciP3,
        "smpte432" => ColourPrimaries::DisplayP3,
        "ebu3213" => ColourPrimaries::Ebu3213,
        _ => ColourPrimaries::Unspecified,
    }
}

fn transfer(name: &str) -> TransferFunction {
    match name {
        "bt709" => TransferFunction::Bt709,
        "bt470m" | "gamma22" => TransferFunction::Gamma22,
        "bt470bg" | "gamma28" => TransferFunction::Gamma28,
        "smpte170m" => TransferFunction::Smpte170M,
        "smpte240m" => TransferFunction::Smpte240M,
        "linear" => TransferFunction::Linear,
        "log100" => TransferFunction::Log100,
        "log316" => TransferFunction::Log316,
        "iec61966-2-4" => TransferFunction::Iec61966_2_4,
        "bt1361e" => TransferFunction::Bt1361,
        "iec61966-2-1" => TransferFunction::Srgb,
        "bt2020-10" => TransferFunction::Bt2020TenBit,
        "bt2020-12" => TransferFunction::Bt2020TwelveBit,
        "smpte2084" => TransferFunction::Pq,
        "smpte428" => TransferFunction::SmpteSt428,
        "arib-std-b67" => TransferFunction::Hlg,
        _ => TransferFunction::Unspecified,
    }
}

fn matrix(name: &str) -> MatrixCoefficients {
    match name {
        "gbr" => MatrixCoefficients::Identity,
        "bt709" => MatrixCoefficients::Bt709,
        "fcc" => MatrixCoefficients::Fcc,
        "bt470bg" => MatrixCoefficients::Bt470Bg,
        "smpte170m" => MatrixCoefficients::Smpte170M,
        "smpte240m" => MatrixCoefficients::Smpte240M,
        "ycgco" => MatrixCoefficients::YCgCo,
        "bt2020nc" => MatrixCoefficients::Bt2020NonConstant,
        "bt2020c" => MatrixCoefficients::Bt2020Constant,
        "smpte2085" => MatrixCoefficients::SmpteSt2085,
        "chroma-derived-nc" => MatrixCoefficients::ChromaticityNonConstant,
        "chroma-derived-c" => MatrixCoefficients::ChromaticityConstant,
        "ictcp" => MatrixCoefficients::ICtCp,
        _ => MatrixCoefficients::Unspecified,
    }
}

fn chroma_location(name: &str) -> ChromaLocation {
    match name {
        "left" => ChromaLocation::Left,
        "center" => ChromaLocation::Center,
        "topleft" => ChromaLocation::TopLeft,
        "top" => ChromaLocation::Top,
        "bottomleft" => ChromaLocation::BottomLeft,
        "bottom" => ChromaLocation::Bottom,
        _ => ChromaLocation::Unspecified,
    }
}
