//! Y4M output: exact bytes for what the format holds, errors for the rest.

#![forbid(unsafe_code)]

use std::io;

use revontulet::Clip;
use revontulet::ClipInfo;
use revontulet::Error;
use revontulet::FiltersExt;
use revontulet::FrameShape;
use revontulet::PlaneLayout;
use revontulet::Rational;
use revontulet::Result;
use revontulet::SampleFormat;
use revontulet::WriteY4mExt;
use revontulet_testkit::generated_clip;
use revontulet_testkit::render_frame;

fn clip(sample: SampleFormat, layout: PlaneLayout, rate: Option<Rational>) -> Clip {
    let mut info = ClipInfo::try_new(FrameShape::new(sample, layout, 5, 3), 2).expect("valid");
    info.frame_rate = rate;
    generated_clip(info)
}

const NTSC: Option<Rational> = Some(Rational::new(30_000, 1001));

fn written(clip: &Clip) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    clip.clone().write_y4m(&mut bytes)?;
    Ok(bytes)
}

#[test]
fn eight_bit_video_is_written_exactly() {
    let clip = clip(SampleFormat::U8, PlaneLayout::Yuv420, NTSC);
    let mut expected =
        b"YUV4MPEG2 W5 H3 F30000:1001 Ip A0:0 C420jpeg XCOLORRANGE=LIMITED\n".to_vec();
    for n in 0..2 {
        expected.extend(b"FRAME\n");
        let frame = render_frame(&clip, n).expect("the source renders");
        for plane in 0..3 {
            for row in frame.rows::<u8>(plane).expect("8-bit samples") {
                expected.extend(row);
            }
        }
    }
    assert_eq!(written(&clip).expect("Y4M holds this"), expected);
}

#[test]
fn ten_bit_samples_are_little_endian() {
    let clip = clip(SampleFormat::U10, PlaneLayout::Grey, NTSC);
    let bytes = written(&clip).expect("Y4M holds this");
    let header = b"YUV4MPEG2 W5 H3 F30000:1001 Ip A0:0 Cmono10 XCOLORRANGE=LIMITED\nFRAME\n";
    assert!(bytes.starts_with(header), "the header is wrong");
    let frame = render_frame(&clip, 0).expect("the source renders");
    let mut rows = frame.rows::<u16>(0).expect("16-bit storage");
    let second = rows.next().expect("a row")[1].to_le_bytes();
    assert_eq!(bytes[header.len() + 2..header.len() + 4], second);
}

#[test]
fn the_shape_of_pixels_is_written() -> Result<()> {
    let clip = clip(SampleFormat::U8, PlaneLayout::Yuv444, NTSC);
    let wide = clip.clone().set_pixel_aspect(Rational::new(32, 27))?;
    let bytes = written(&wide)?;
    assert!(
        bytes.starts_with(b"YUV4MPEG2 W5 H3 F30000:1001 Ip A32:27 C444"),
        "the header lacks it"
    );
    let error = written(&wide.splice([clip.clone()])?).expect_err("it changes");
    assert!(error.to_string().contains("shape of the pixels"), "{error}");
    // Readers take an unknown one for a square.
    let square = clip.clone().set_pixel_aspect(Rational::new(1, 1))?;
    written(&clip.splice([square])?)?;
    Ok(())
}

#[test]
fn what_the_format_cannot_hold_is_an_error() {
    let float = clip(SampleFormat::F32, PlaneLayout::Yuv444, NTSC);
    assert!(
        matches!(written(&float), Err(Error::UnsupportedSample { .. })),
        "float samples"
    );
    let rgb = clip(SampleFormat::U8, PlaneLayout::Rgb, NTSC);
    assert!(
        matches!(written(&rgb), Err(Error::UnsupportedLayout { .. })),
        "RGB"
    );
    let variable = clip(SampleFormat::U8, PlaneLayout::Yuv420, None);
    assert!(
        matches!(written(&variable), Err(Error::InvalidArgument { .. })),
        "no constant frame rate"
    );
}

/// Like an encoder that quits early.
struct ClosedPipe;

impl io::Write for ClosedPipe {
    fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_closed_pipe_is_an_error() {
    let clip = clip(SampleFormat::U8, PlaneLayout::Yuv420, NTSC);
    match clip.write_y4m(ClosedPipe) {
        Err(Error::Io { source, .. }) => assert_eq!(source.kind(), io::ErrorKind::BrokenPipe),
        other => panic!("expected a write error, got {other:?}"),
    }
}
