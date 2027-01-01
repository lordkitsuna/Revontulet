//! Every built-in filter with nothing but what `revontulet` exports, as a script sees them.

use revontulet::Blur;
use revontulet::Borders;
use revontulet::Clip;
use revontulet::ClipInfo;
use revontulet::ColourDescription;
use revontulet::ColourRange;
use revontulet::Condition;
use revontulet::Conversion;
use revontulet::Dither;
use revontulet::Error;
use revontulet::FieldOrder;
use revontulet::FiltersExt;
use revontulet::Formula;
use revontulet::Frame;
use revontulet::FramePick;
use revontulet::FrameShape;
use revontulet::MaskShape;
use revontulet::PlaneFormulas;
use revontulet::PlaneLayout;
use revontulet::Rational;
use revontulet::RenderContext;
use revontulet::RenderExt;
use revontulet::RenderSettings;
use revontulet::ResizeKernel;
use revontulet::Result;
use revontulet::SampleFormat;
use revontulet::SampleRead;
use revontulet::Source;
use revontulet::SourceReader;
use revontulet::StackDirection;
use revontulet::Turn;

const WIDTH: usize = 24;
const HEIGHT: usize = 16;

/// Each frame is one grey, 10 times its number.
struct Greys {
    output: ClipInfo,
}

impl Source for Greys {
    fn name(&self) -> &'static str {
        "greys"
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn open(&self) -> Result<Box<dyn SourceReader>> {
        Ok(Box::new(Reader))
    }
}

struct Reader;

impl SourceReader for Reader {
    fn read(&mut self, n: usize, context: &RenderContext<'_>) -> Result<Frame> {
        let mut frame = context.new_frame();
        for plane in 0..3 {
            for row in frame.rows_mut::<u8>(plane)? {
                row.fill(10 * n as u8);
            }
        }
        Ok(frame.finish())
    }
}

fn greys() -> Result<Clip> {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv444, WIDTH, HEIGHT);
    let mut output = ClipInfo::try_new(shape, 12)?;
    output.frame_rate = Some(Rational::new(25, 1));
    let mut colour = ColourDescription::default();
    colour.range = ColourRange::Full;
    Ok(Clip::from_source(Greys { output }).set_colour(colour))
}

/// The sample in the middle of each frame.
fn middles(clip: &Clip) -> Result<Vec<u8>> {
    let mut found = Vec::new();
    for frame in clip.frames(.., &RenderSettings::default())? {
        let frame = frame?;
        let shape = frame.shape();
        let row = frame.rows::<u8>(0)?.nth(shape.height / 2);
        found.push(row.expect("a row")[shape.width / 2]);
    }
    Ok(found)
}

#[test]
fn every_filter_can_be_called() -> Result<()> {
    let clip = greys()?;
    let same = || clip.clone();
    let count = clip.info().frame_count;
    let next = PlaneFormulas::all(SampleRead::clip(0).later(1));
    let bright: Condition = Formula::clip(0).is_above(55.0);
    let bright = PlaneFormulas::all(bright.choose(255.0, 0.0));
    let mut borders = Borders::default();
    borders.left = 2;
    let mut conversion = Conversion::default();
    conversion.sample = Some(SampleFormat::U10);
    conversion.dither = Dither::None;
    let mut back = Conversion::default();
    back.sample = Some(SampleFormat::U8);
    back.dither = Dither::None;
    let single = |plane| same().plane(plane);
    let kernel = ResizeKernel::Spline36;
    let usual: Vec<u8> = (0..12).map(|n| 10 * n).collect();
    let halves = || usual.iter().step_by(2).copied().collect::<Vec<_>>();
    let mut backwards = usual.clone();
    backwards.reverse();
    let mut later = usual.clone();
    later.rotate_left(1);
    later[11] = 110;
    let twice: Vec<u8> = usual.iter().flat_map(|&grey| [grey, grey]).collect();
    let white = |grey: &u8| if *grey > 55 { 255 } else { 0 };
    let masks: Vec<u8> = usual.iter().map(white).collect();

    let cases: [(&str, Result<Clip>, Vec<u8>); 27] = [
        ("trim", same().trim(3..5), vec![30, 40]),
        (
            "splice",
            same().trim(..1)?.splice([same().trim(4..6)?]),
            vec![0, 40, 50],
        ),
        ("crop", same().crop(2..10, 4..), usual.clone()),
        ("resize", same().resize(32, 20, kernel), usual.clone()),
        (
            "convert",
            same().convert(&conversion)?.convert(&back),
            usual.clone(),
        ),
        ("calculate", same().calculate([], &next), later),
        ("plane", single(1), usual.clone()),
        (
            "join_planes",
            single(0)?.join_planes([single(1)?, single(2)?], PlaneLayout::Yuv444),
            usual.clone(),
        ),
        (
            "merge",
            same().merge(same().reverse()?, same().calculate([], &bright)?),
            (0..12)
                .map(|n| if n > 5 { 110 - 10 * n } else { 10 * n })
                .collect(),
        ),
        ("grow", same().grow(1, MaskShape::Square), usual.clone()),
        ("shrink", same().shrink(1, MaskShape::Round), usual.clone()),
        ("plane_minimum", Ok(same().plane_minimum()), vec![]),
        ("plane_maximum", Ok(same().plane_maximum()), vec![]),
        ("plane_average", Ok(same().plane_average()), vec![]),
        (
            "blur",
            same().blur(Blur::Gaussian(1.0), Blur::Mean(1)),
            usual.clone(),
        ),
        (
            "rearrange",
            same().rearrange([], count, |n| FramePick::new(0, n / 2 * 2)),
            halves().into_iter().flat_map(|grey| [grey, grey]).collect(),
        ),
        (
            "pick_by",
            same().pick_by(
                [same().reverse()?],
                same().calculate([], &PlaneFormulas::all(1.0))?,
            ),
            backwards.clone(),
        ),
        ("reverse", same().reverse(), backwards),
        ("interleave", same().interleave([same()]), twice),
        ("select_every", same().select_every(2, &[0]), halves()),
        (
            "set_field_order",
            Ok(same().set_field_order(FieldOrder::Progressive)),
            usual.clone(),
        ),
        (
            "set_frame_rate",
            same().set_frame_rate(Rational::new(50, 1)),
            usual.clone(),
        ),
        (
            "set_pixel_aspect",
            same().set_pixel_aspect(Rational::new(32, 27)),
            usual.clone(),
        ),
        ("turn", same().turn(Turn::Transpose), usual.clone()),
        (
            "stack",
            same().stack([same()], StackDirection::Across),
            usual.clone(),
        ),
        (
            "add_borders",
            same().add_borders(borders, [0.0; 3]),
            usual.clone(),
        ),
        ("calculate, to a mask", same().calculate([], &bright), masks),
    ];
    for (name, made, expected) in cases {
        let made = made.expect(name);
        // These give floats, whose numbers the tests of the filters check.
        if expected.is_empty() {
            made.frame(3)?;
        } else {
            assert_eq!(middles(&made)?, expected, "{name}");
        }
    }
    Ok(())
}

#[test]
fn single_frames_and_ranges_are_rendered() -> Result<()> {
    let clip = greys()?;
    assert_eq!(clip.frame(7)?.rows::<u8>(0)?.next(), Some(&[70; WIDTH][..]));
    let settings = RenderSettings::default();
    let greys = |frames: revontulet::Frames| -> Result<Vec<u8>> {
        frames
            .map(|frame| Ok(frame?.rows::<u8>(0)?.next().expect("a row")[0]))
            .collect()
    };
    assert_eq!(greys(clip.frames(9.., &settings)?)?, [90, 100, 110]);
    assert_eq!(greys(clip.frames(2..=4, &settings)?)?, [20, 30, 40]);
    assert_eq!(greys(clip.frames(4..4, &settings)?)?, [0_u8; 0]);
    Ok(())
}

#[test]
fn frames_that_are_not_there_are_refused() -> Result<()> {
    let clip = greys()?;
    let settings = RenderSettings::default();
    #[expect(clippy::reversed_empty_ranges, reason = "it has to be refused")]
    let backwards = clip.frames(5..3, &settings);
    for (name, error) in [
        ("n", clip.frame(12).err()),
        ("range", clip.frames(..13, &settings).err()),
        ("range", clip.frames(..=usize::MAX, &settings).err()),
        ("range", backwards.err()),
    ] {
        let is_right = matches!(
            &error,
            Some(Error::InvalidArgument { argument, .. }) if argument == name
        );
        assert!(is_right, "{name}: {error:?}");
    }
    Ok(())
}

#[test]
fn a_render_ends_with_its_first_error_or_when_dropped() -> Result<()> {
    let (good, bad) = (greys()?, greys()?.set_field_order(FieldOrder::TopFirst));
    let bad = bad.trim(..3)?;
    // A blur refuses the rows of two moments, from frame 5 on.
    let clip = good.trim(..5)?.splice([bad])?;
    let clip = clip.blur(Blur::Mean(1), Blur::Mean(1))?;
    let settings = RenderSettings::default();
    let mut frames = clip.frames(.., &settings)?;
    for n in 0..5 {
        assert!(
            frames.next().is_some_and(|frame| frame.is_ok()),
            "frame {n}"
        );
    }
    assert!(frames.next().is_some_and(|frame| frame.is_err()), "frame 5");
    assert!(frames.next().is_none(), "nothing follows an error");

    let mut frames = clip.frames(.., &settings)?;
    assert!(frames.next().is_some(), "the first frame");
    drop(frames);
    assert_eq!(
        clip.frame(4)?.shape().width,
        WIDTH,
        "it can be rendered again"
    );
    Ok(())
}

#[test]
fn filters_keep_the_proportions_of_the_picture() -> Result<()> {
    let wide = greys()?.set_pixel_aspect(Rational::new(3, 2))?;
    let half = wide.clone().resize(12, 16, ResizeKernel::Spline36)?;
    let half = half.set_pixel_aspect(Rational::new(3, 2))?;
    let narrow = wide
        .clone()
        .join_planes([half.clone(), half], PlaneLayout::Yuv422)?;
    for (name, clip, expected) in [
        (
            "wider",
            wide.clone().resize(36, 16, ResizeKernel::Spline36)?,
            [1, 1],
        ),
        (
            "lower",
            wide.clone().resize(24, 8, ResizeKernel::Spline36)?,
            [3, 4],
        ),
        (
            "both",
            wide.clone().resize(48, 32, ResizeKernel::Spline36)?,
            [3, 2],
        ),
        ("turned", wide.clone().turn(Turn::Transpose)?, [2, 3]),
        ("upside down", wide.clone().turn(Turn::FlipDown)?, [3, 2]),
        ("cut", wide.clone().crop(..12, ..)?, [3, 2]),
        ("narrow plane", narrow.plane(1)?, [3, 1]),
    ] {
        let found = clip.frame(0)?.properties().pixel_aspect;
        let [width, height] = expected;
        assert_eq!(found, Some(Rational::new(width, height)), "{name}");
    }
    for wrong in [
        Rational::new(0, 1),
        Rational::new(1, 0),
        Rational::new(-1, 1),
    ] {
        assert!(wide.clone().set_pixel_aspect(wrong).is_err(), "{wrong:?}");
    }
    Ok(())
}
