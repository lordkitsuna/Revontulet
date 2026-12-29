//! All built-in filters together, rendered by the engine.

use std::num::NonZeroUsize;

use revontulet::CacheMode;
use revontulet::ChromaLocation;
use revontulet::Clip;
use revontulet::ClipInfo;
use revontulet::ColourDescription;
use revontulet::Conversion;
use revontulet::FiltersExt;
use revontulet::FrameShape;
use revontulet::GpuUse;
use revontulet::MatrixCoefficients;
use revontulet::PlaneLayout;
use revontulet::Rational;
use revontulet::RenderSettings;
use revontulet::ResizeKernel;
use revontulet::Result;
use revontulet::SampleFormat;
use revontulet::WriteY4mExt;
use revontulet_engine::Output;

fn chain() -> Result<Clip> {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Yuv420, 64, 48);
    let mut info = ClipInfo::try_new(shape, 20)?;
    info.frame_rate = Some(Rational::new(24_000, 1001));
    let mut colour = ColourDescription::default();
    colour.matrix = MatrixCoefficients::Bt709;
    colour.chroma_location = ChromaLocation::Left;
    let clip = revontulet_testkit::generated_clip(info).set_colour(colour);
    let mut conversion = Conversion::default();
    conversion.sample = Some(SampleFormat::U10);
    conversion.colour.matrix = MatrixCoefficients::Smpte170M;
    clip.clone()
        .trim(10..)?
        .splice([clip.trim(..5)?])?
        .crop(8..56, 4..44)?
        .resize(80, 60, ResizeKernel::Spline36)?
        .convert(&conversion)
}

#[test]
fn threads_and_cache_do_not_change_the_output() {
    let clip = chain().expect("the chain is valid");
    let mut single = RenderSettings::default();
    single.threads = NonZeroUsize::new(1);
    let mut uncached = RenderSettings::default();
    uncached.cache = CacheMode::Off;
    let mut outputs = Vec::new();
    for settings in [RenderSettings::default(), single, uncached] {
        let mut output = Vec::new();
        clip.clone()
            .write_y4m_with(&mut output, &settings)
            .expect("the chain renders");
        outputs.push(output);
    }
    let frame = 6 + (80 * 60 * 3 / 2) * 2;
    let header =
        b"YUV4MPEG2 W80 H60 F24000:1001 Ip A0:0 C420p10 XYSCSS=420P10 XCOLORRANGE=LIMITED\n";
    assert!(outputs[0].starts_with(header), "the header is as expected");
    assert_eq!(outputs[0].len(), header.len() + 15 * frame);
    assert!(outputs[0] == outputs[1], "one thread gives another output");
    assert!(outputs[0] == outputs[2], "no cache gives another output");
}

/// Requiring the GPU would fail without one, if anything here asked for it.
#[test]
fn filters_that_pass_frames_on_need_no_gpu() {
    let shape = FrameShape::new(SampleFormat::U8, PlaneLayout::Grey, 16, 16);
    let info = ClipInfo::try_new(shape, 10).expect("a valid clip");
    let clip = revontulet_testkit::generated_clip(info);
    let clip = clip.set_colour(ColourDescription::default());
    let clip = clip.trim(2..).expect("the frames exist");
    let mut settings = RenderSettings::default();
    settings.gpu = GpuUse::Required;
    let output = Output::start(&clip, vec![0, 5], &settings).expect("the graph is valid");
    assert!(output.gpu_memory().is_none(), "it does not use the GPU");
    assert!(output.flatten().count() == 2, "both frames come out");
}
