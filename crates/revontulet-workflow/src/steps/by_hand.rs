//! The steps that files say in another way than code does.

use std::path::PathBuf;

use revontulet::Borders;
use revontulet::Clip;
use revontulet::ClipInfo;
use revontulet::ColourDescription;
use revontulet::ColourRange;
use revontulet::Conversion;
use revontulet::FiltersExt;
use revontulet::FramePick;
use revontulet::PlaneLayout;
use revontulet::Rational;
use revontulet::RenderExt;
use revontulet::ResizeKernel;
use revontulet::SampleFormat;
use revontulet::TransferFunction;
use revontulet_descale::DescaleKernel;
use revontulet_scripts::GoodResizeSettings;
use revontulet_scripts::OverlaySettings;
use revontulet_scripts::ScriptsExt;

use crate::assumed_colour;
use crate::formula;
use crate::given::Description;
use crate::given::Given;
use crate::save_settings::SaveSettings;
use crate::setting::Choose;
use crate::setting::Clips;
use crate::setting::Setting;
use crate::setting_info::Choice;
use crate::setting_info::Input;
use crate::step_info::Apply;
use crate::step_info::StepInfo;
use crate::steps::frame_list;

pub(super) const STEPS: &[StepInfo] = &[
    StepInfo {
        name: "open",
        group: "files and names",
        about: "Opens a video or a picture. The steps below it change this clip.",
        describe: |list| list.needs::<PathBuf>("file", "Where it is, from the workflow file."),
        apply: Apply::Special,
    },
    StepInfo {
        name: "save",
        group: "files and names",
        about: "Encodes the clip with your FFmpeg, with the colours and the sound of the file that \
                was opened.",
        describe: |list| SaveSettings::default().describe(list),
        apply: Apply::Special,
    },
    StepInfo {
        name: "as",
        group: "files and names",
        about: "Gives the clip above a name, for settings that take a clip and for `use`.",
        describe: |list| list.needs::<String>("name", "Letters, digits and `_`."),
        apply: Apply::Special,
    },
    StepInfo {
        name: "use",
        group: "files and names",
        about: "Goes back to a clip with a name. The steps below change that, and its name stays \
                with what it was.",
        describe: |list| {
            list.needs::<String>("name", "What `as` called it. `none` starts without a clip.");
        },
        apply: Apply::Special,
    },
    StepInfo {
        name: "trim",
        group: "basics",
        about: "Keeps a part of the frames. The first frame of a clip is 0.",
        describe: |list| {
            list.has("from", "The first frame to keep.", &0_usize);
            list.has("to", "The first frame after it that goes.", &None::<usize>);
        },
        apply: Apply::Filter(trim),
    },
    StepInfo {
        name: "crop",
        group: "basics",
        about: "Cuts off the edges of the picture.",
        describe: describe_sides,
        apply: Apply::Filter(crop),
    },
    StepInfo {
        name: "add_borders",
        group: "basics",
        about: "Adds black edges around the picture.",
        describe: describe_sides,
        apply: Apply::Filter(add_borders),
    },
    StepInfo {
        name: "resize",
        group: "size",
        about: "Changes the size of the picture.",
        describe: |list| {
            list.needs::<usize>("width", "In pixels.");
            list.needs::<usize>("height", "In pixels.");
            list.has("kernel", "How to work out pixels.", &ResizeKernel::Spline36);
        },
        apply: Apply::Filter(resize),
    },
    StepInfo {
        name: "good_resize",
        group: "size",
        about: "Changes the size with more care than `resize`, and much slower: a network that \
                follows edges enlarges the brightness, and the rest happens in linear light.",
        describe: |list| {
            list.needs::<usize>("width", "In pixels.");
            list.needs::<usize>("height", "In pixels.");
            list.needs::<TransferFunction>(
                "transfer",
                "The curve of the brightness. Take that of the clip, which is `bt709` for most.",
            );
            list.needs::<ColourRange>(
                "range",
                "The range of the samples. Take that of the clip, which is `limited` for most.",
            );
        },
        apply: Apply::Filter(good_resize),
    },
    StepInfo {
        name: "convert",
        group: "basics",
        about: "Changes how samples are stored and what colours they stand for. What is left out \
                stays as it is, or becomes what is usual where the clip has none: floats have no \
                `range`, and only 4:2:0 and 4:2:2 have a `chroma_location`.",
        describe: |list| {
            list.has("bits", "How precise samples are.", &None::<SampleBits>);
            list.has("layout", "The planes.", &None::<PlaneLayout>);
            describe_colours(list);
            let usual = Conversion::default();
            list.has("dither", "How to round.", &usual.dither);
            list.has(
                "chroma_kernel",
                "How to scale U and V.",
                &usual.chroma_kernel,
            );
        },
        apply: Apply::Filter(convert),
    },
    StepInfo {
        name: "set_colour",
        group: "basics",
        about: "States what the colours are, without changing a sample. For files that do not say \
                it, or say it wrong.",
        describe: describe_colours,
        apply: Apply::Filter(set_colour),
    },
    StepInfo {
        name: "set_frame_rate",
        group: "basics",
        about: "Plays the same frames at another rate.",
        describe: |list| {
            list.needs::<Rational>("rate", "Frames a second, such as 25 or 24000/1001.")
        },
        apply: Apply::Filter(set_frame_rate),
    },
    StepInfo {
        name: "set_pixel_aspect",
        group: "basics",
        about: "States how wide a pixel is shown for its height, such as 32/27 for a wide DVD with \
                480 rows.",
        describe: |list| list.needs::<Rational>("aspect", "The width for the height."),
        apply: Apply::Filter(set_pixel_aspect),
    },
    StepInfo {
        name: "join",
        group: "basics",
        about: "Plays other clips after this one.",
        describe: |list| list.needs::<Vec<Clip>>("next", "The clips, in order."),
        apply: Apply::Filter(join),
    },
    frame_list::REPLACE,
    frame_list::REMOVE,
    frame_list::FREEZE,
    StepInfo {
        name: "overlay",
        group: "ready-made",
        about: "Lays another clip on this one, such as a logo. A picture stays for the whole clip, and \
                gets its colours and number of bits.",
        describe: |list| {
            let usual = OverlaySettings::default();
            list.needs::<Clip>("over", "The clip or picture to lay on this one.");
            list.has("column", "Where its left edge is.", &usual.column);
            list.has("row", "Where its top edge is.", &usual.row);
            list.has(
                "mask",
                "How much of it shows: all where this is white. It has the same size. By default \
                 everything shows.",
                &usual.mask,
            );
            list.has(
                "opacity",
                "Multiplies the mask, from 0 to 1.",
                &usual.opacity,
            );
        },
        apply: Apply::Filter(overlay),
    },
    formula::STEP,
];

fn describe_sides(list: &mut Description) {
    list.has("left", "Columns on the left.", &0_usize);
    list.has("right", "Columns on the right.", &0_usize);
    list.has("top", "Rows at the top.", &0_usize);
    list.has("bottom", "Rows at the bottom.", &0_usize);
}

fn describe_colours(list: &mut Description) {
    let usual = ColourDescription::default();
    list.has("matrix", "How YUV is made from RGB.", &usual.matrix);
    list.has("primaries", "Which red, green and blue.", &usual.primaries);
    list.has("transfer", "The curve of brightness.", &usual.transfer);
    list.has("range", "What is black and white.", &usual.range);
    list.has(
        "chroma_location",
        "Where U and V are.",
        &usual.chroma_location,
    );
}

fn sides(given: &mut Given<'_>) -> Result<Borders, String> {
    let mut sides = Borders::default();
    given.set("left", &mut sides.left)?;
    given.set("right", &mut sides.right)?;
    given.set("top", &mut sides.top)?;
    given.set("bottom", &mut sides.bottom)?;
    Ok(sides)
}

fn colours(given: &mut Given<'_>) -> Result<ColourDescription, String> {
    let mut colour = ColourDescription::default();
    given.set("matrix", &mut colour.matrix)?;
    given.set("primaries", &mut colour.primaries)?;
    given.set("transfer", &mut colour.transfer)?;
    given.set("range", &mut colour.range)?;
    given.set("chroma_location", &mut colour.chroma_location)?;
    Ok(colour)
}

fn worded(result: revontulet::Result<Clip>) -> Result<Clip, String> {
    result.map_err(|error| error.to_string())
}

fn trim(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut from = 0_usize;
    let mut to = None;
    given.set("from", &mut from)?;
    given.set("to", &mut to)?;
    let to = to.unwrap_or(clip.info().frame_count);
    worded(clip.trim(from..to))
}

fn crop(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let sides = sides(given)?;
    let (width, height) = (clip.info().width, clip.info().height);
    let right = width
        .checked_sub(sides.right)
        .filter(|right| *right > sides.left);
    let bottom = height
        .checked_sub(sides.bottom)
        .filter(|bottom| *bottom > sides.top);
    let (Some(right), Some(bottom)) = (right, bottom) else {
        return Err(format!(
            "nothing would be left of a picture of {width} by {height}"
        ));
    };
    worded(clip.crop(sides.left..right, sides.top..bottom))
}

fn add_borders(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let sides = sides(given)?;
    let black = black(&clip)?;
    worded(clip.add_borders(sides, black))
}

/// Black as `add_borders` takes it. Only the frames state what number it is, so this makes one.
fn black(clip: &Clip) -> Result<[f32; 3], String> {
    if clip.info().layout == PlaneLayout::Rgb {
        return Ok([0.0; 3]);
    }
    if clip.info().sample == SampleFormat::F32 {
        return Ok([0.0, 128.0, 128.0]);
    }
    let first = clip.frame(0).map_err(|error| error.to_string())?;
    let is_full = first.properties().colour.range == ColourRange::Full;
    Ok([if is_full { 0.0 } else { 16.0 }, 128.0, 128.0])
}

fn good_resize(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let (width, height) = (given.need("width")?, given.need("height")?);
    let settings = GoodResizeSettings::new(given.need("transfer")?, given.need("range")?);
    let resized = clip.good_resize(width, height, &settings);
    resized.map_err(|error| error.to_string())
}

fn resize(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut kernel = ResizeKernel::Spline36;
    given.set("kernel", &mut kernel)?;
    let width = given.need("width")?;
    let height = given.need("height")?;
    worded(clip.resize(width, height, kernel))
}

fn convert(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut conversion = Conversion::default();
    let mut bits = None::<SampleBits>;
    given.set("bits", &mut bits)?;
    conversion.sample = bits.map(|bits| bits.0);
    given.set("layout", &mut conversion.layout)?;
    conversion.colour = colours(given)?;
    given.set("dither", &mut conversion.dither)?;
    given.set("chroma_kernel", &mut conversion.chroma_kernel)?;
    fill_in(&mut conversion, clip.info());
    worded(clip.convert(&conversion))
}

/// States what the clip cannot, because its format has no such thing, as it is in most videos.
fn fill_in(conversion: &mut Conversion, clip: &ClipInfo) {
    let sample = conversion.sample.unwrap_or(clip.sample);
    let layout = conversion.layout.unwrap_or(clip.layout);
    let usual = assumed_colour::assumed(conversion.colour, layout, clip.height);
    if clip.sample == SampleFormat::F32 && sample != SampleFormat::F32 {
        conversion.colour.range = usual.range;
    }
    let has_location = |layout| matches!(layout, PlaneLayout::Yuv420 | PlaneLayout::Yuv422);
    if has_location(layout) && !has_location(clip.layout) {
        conversion.colour.chroma_location = usual.chroma_location;
    }
}

fn set_colour(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    Ok(clip.set_colour(colours(given)?))
}

fn set_frame_rate(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    worded(clip.set_frame_rate(given.need("rate")?))
}

fn set_pixel_aspect(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    worded(clip.set_pixel_aspect(given.need("aspect")?))
}

fn join(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    worded(clip.splice(given.need::<Vec<Clip>>("next")?))
}

fn overlay(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let over: Clip = given.need("over")?;
    let mut settings = OverlaySettings::default();
    given.set("column", &mut settings.column)?;
    given.set("row", &mut settings.row)?;
    given.set("mask", &mut settings.mask)?;
    given.set("opacity", &mut settings.opacity)?;
    settings.mask = match settings.mask {
        // Pictures are RGB even if they are grey, and then all planes are the same.
        Some(mask) if mask.info().layout == PlaneLayout::Rgb => Some(worded(mask.plane(0))?),
        mask => mask,
    };
    let frame_count = clip.info().frame_count;
    settings.mask = settings
        .mask
        .map(|mask| held(mask, frame_count))
        .transpose()?;
    let over = held(as_stored(over, &clip)?, frame_count)?;
    worded(clip.overlay(over, &settings))
}

/// A picture as a clip of this length. Longer clips stay as they are.
fn held(picture: Clip, frame_count: usize) -> Result<Clip, String> {
    if picture.info().frame_count != 1 || frame_count == 1 {
        return Ok(picture);
    }
    worded(picture.rearrange([], frame_count, |_| FramePick::new(0, 0)))
}

/// The clip with the bits and the planes of the other one.
fn as_stored(clip: Clip, other: &Clip) -> Result<Clip, String> {
    let (own, wanted) = (clip.info(), other.info());
    if (own.sample, own.layout) == (wanted.sample, wanted.layout) {
        return Ok(clip);
    }
    let first = other.frame(0).map_err(|error| error.to_string())?;
    let colour = first.properties().colour;
    if matches!(
        colour.transfer,
        TransferFunction::Pq | TransferFunction::Hlg
    ) {
        let reason = "the clip is HDR, and `over` has another format. Use `convert` on `over` first, \
                      with the colours of the clip";
        return Err(reason.to_owned());
    }
    let colour = assumed_colour::assumed(colour, wanted.layout, wanted.height);
    let mut conversion = Conversion::default();
    conversion.sample = Some(wanted.sample);
    conversion.layout = Some(wanted.layout);
    conversion.colour.matrix = colour.matrix;
    conversion.colour.range = colour.range;
    conversion.colour.chroma_location = colour.chroma_location;
    worded(clip.convert(&conversion))
}

/// The formats by their number of bits.
#[derive(Clone)]
struct SampleBits(SampleFormat);

impl Choose for SampleBits {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "8",
            about: "Most videos.",
        },
        Choice {
            name: "10",
            about: "HDR, and smoother gradients.",
        },
        Choice {
            name: "12",
            about: "",
        },
        Choice {
            name: "16",
            about: "For further steps.",
        },
        Choice {
            name: "float",
            about: "For further steps, without rounding.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self(SampleFormat::U8),
        Self(SampleFormat::U10),
        Self(SampleFormat::U12),
        Self(SampleFormat::U16),
        Self(SampleFormat::F32),
    ];

    fn place(&self) -> Option<usize> {
        Self::VALUES.iter().position(|value| value.0 == self.0)
    }
}

impl Choose for ResizeKernel {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "spline36",
            about: "Sharp, for most videos.",
        },
        Choice {
            name: "lanczos",
            about: "As sharp, with a little more ringing at edges.",
        },
        Choice {
            name: "catmull_rom",
            about: "Less sharp, and hardly any ringing.",
        },
        Choice {
            name: "bicubic",
            about: "Soft: Mitchell and Netravali's.",
        },
        Choice {
            name: "bilinear",
            about: "Softer.",
        },
        Choice {
            name: "mean",
            about: "The average of what a pixel covers.",
        },
        Choice {
            name: "point",
            about: "The nearest pixel, for pixel art.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Spline36,
        Self::lanczos(3),
        Self::bicubic(0.0, 0.5),
        Self::bicubic(1.0 / 3.0, 1.0 / 3.0),
        Self::Bilinear,
        Self::Mean,
        Self::Point,
    ];

    fn place(&self) -> Option<usize> {
        Self::VALUES.iter().position(|value| value == self)
    }
}

impl Choose for DescaleKernel {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "bilinear",
            about: "The soft one of many anime.",
        },
        Choice {
            name: "bicubic",
            about: "Mitchell and Netravali's.",
        },
        Choice {
            name: "catmull_rom",
            about: "The sharper bicubic.",
        },
        Choice {
            name: "lanczos",
            about: "With 3 taps.",
        },
        Choice {
            name: "spline16",
            about: "The one with 4 samples.",
        },
        Choice {
            name: "spline36",
            about: "The one with 6 samples.",
        },
        Choice {
            name: "spline64",
            about: "The one with 8 samples.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Bilinear,
        Self::bicubic(1.0 / 3.0, 1.0 / 3.0),
        Self::bicubic(0.0, 0.5),
        Self::lanczos(3),
        Self::Spline16,
        Self::Spline36,
        Self::Spline64,
    ];

    fn place(&self) -> Option<usize> {
        Self::VALUES.iter().position(|value| value == self)
    }
}

impl Setting for Rational {
    fn input() -> Input {
        Input::Phrase("a number or a fraction, such as 25 or 24000/1001")
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let (above, below) = text.split_once('/').unwrap_or((text, "1"));
        match (above.parse(), below.parse()) {
            (Ok(above), Ok(below)) if below != 0 => Ok(Self::new(above, below)),
            _ => Err(format!(
                "it is `{text}`, but takes a number such as 25 or 24000/1001"
            )),
        }
    }

    fn show(&self) -> String {
        match self.denominator {
            1 => self.numerator.to_string(),
            below => format!("{}/{below}", self.numerator),
        }
    }
}
