//! `remove_mosquito_noise` against what MosquitoNR of vszip makes.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::SampleFormat;
use revontulet_edges::EdgesExt;
use revontulet_edges::MosquitoNoiseSettings;

type Change = fn(&mut MosquitoNoiseSettings);

/// A noisy picture, and what the original makes of it in 8 bits, 16 bits and floats, with one
/// picture for each of `CASES`.
struct Picture {
    width: usize,
    height: usize,
    source: &'static [u8],
    made: [(SampleFormat, &'static [u8]); 3],
}

/// The second one has odd sizes.
const PICTURES: [Picture; 2] = [
    Picture {
        width: 48,
        height: 32,
        source: include_bytes!("data/mosquito_src_48.u8"),
        made: [
            (SampleFormat::U8, include_bytes!("data/mosquito_48.u8")),
            (SampleFormat::U16, include_bytes!("data/mosquito_48.u16")),
            (SampleFormat::F32, include_bytes!("data/mosquito_48.f32")),
        ],
    },
    Picture {
        width: 37,
        height: 29,
        source: include_bytes!("data/mosquito_src_37.u8"),
        made: [
            (SampleFormat::U8, include_bytes!("data/mosquito_37.u8")),
            (SampleFormat::U16, include_bytes!("data/mosquito_37.u16")),
            (SampleFormat::F32, include_bytes!("data/mosquito_37.f32")),
        ],
    },
];

const CASES: [Change; 5] = [
    |_| {},
    |settings| settings.radius = 1,
    |settings| (settings.strength, settings.restore) = (1.0, 0.0),
    |settings| {
        (settings.strength, settings.restore) = (0.75, 0.5);
        settings.radius = 1;
    },
    |settings| settings.strength = 1.0,
];

fn source(picture: &Picture, sample: SampleFormat, order: FieldOrder) -> Clip {
    let shape = FrameShape::new(sample, PlaneLayout::Grey, picture.width, picture.height);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let mut properties = FrameProperties::default();
    properties.field_order = order;
    let (numbers, width) = (picture.source, picture.width);
    revontulet_testkit::painted_clip(info, properties, move |at| {
        let number = f32::from(numbers[at.y * width + at.x]);
        match sample {
            SampleFormat::U8 => number,
            SampleFormat::F32 => number / 255.0,
            _ => number * 257.0,
        }
    })
}

fn made(clip: Clip, change: Change) -> Clip {
    let mut settings = MosquitoNoiseSettings::default();
    change(&mut settings);
    clip.remove_mosquito_noise(&settings)
        .expect("valid settings")
}

/// Samples as the original stored them.
fn stored(data: &[u8], sample: SampleFormat) -> Vec<f32> {
    match sample {
        SampleFormat::U8 => data.iter().map(|&number| f32::from(number)).collect(),
        SampleFormat::F32 => {
            let numbers = data.as_chunks::<4>().0.iter();
            numbers.map(|&bytes| f32::from_le_bytes(bytes)).collect()
        }
        _ => {
            let numbers = data.as_chunks::<2>().0.iter();
            numbers
                .map(|&bytes| f32::from(u16::from_le_bytes(bytes)))
                .collect()
        }
    }
}

fn samples(clip: &Clip, plane: usize) -> Vec<f32> {
    let frame = revontulet_testkit::render_frame(clip, 0).expect("it renders");
    match clip.info().sample {
        SampleFormat::U8 => {
            let rows = frame.rows::<u8>(plane).expect("8 bits").flatten();
            rows.map(|&number| f32::from(number)).collect()
        }
        SampleFormat::F32 => {
            let rows = frame.rows::<f32>(plane).expect("floats").flatten();
            rows.copied().collect()
        }
        _ => {
            let rows = frame.rows::<u16>(plane).expect("16 bits").flatten();
            rows.map(|&number| f32::from(number)).collect()
        }
    }
}

#[test]
fn it_equals_the_original() {
    for picture in &PICTURES {
        for (sample, expected) in picture.made {
            let expected = stored(expected, sample);
            let size = picture.width * picture.height;
            assert_eq!(expected.len(), CASES.len() * size, "all cases");
            // The original rounds whole numbers between its steps.
            let most = if sample == SampleFormat::F32 {
                2e-6
            } else {
                1.0
            };
            for (number, change) in CASES.into_iter().enumerate() {
                let clip = made(source(picture, sample, FieldOrder::Progressive), change);
                let expected = &expected[number * size..][..size];
                for (place, (found, expected)) in samples(&clip, 0).iter().zip(expected).enumerate()
                {
                    let mut found = *found;
                    if sample == SampleFormat::F32 {
                        // The original holds them to this.
                        found = found.clamp(0.0, 1.0);
                    }
                    let is_close = (found - expected).abs() <= most;
                    let width = picture.width;
                    assert!(
                        is_close,
                        "{sample:?}, {width} wide, case {number}: {found}, not {expected}, at {place}"
                    );
                }
                revontulet_testkit::check_gpu(&clip, most.min(1.0));
            }
        }
    }
}

#[test]
fn chroma_is_filtered_when_asked() {
    for (layout, chroma, expected) in [
        (PlaneLayout::Yuv420, false, [false, true, true]),
        (PlaneLayout::Yuv420, true, [false, false, false]),
        (PlaneLayout::Rgb, false, [false, false, false]),
    ] {
        let shape = FrameShape::new(SampleFormat::F32, layout, 24, 18);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
            ((at.x * 37 + at.y * 91 + at.plane * 29) % 101) as f32 / 101.0 - 0.3
        });
        let mut settings = MosquitoNoiseSettings::default();
        settings.filters_chroma = chroma;
        let clip = source
            .clone()
            .remove_mosquito_noise(&settings)
            .expect("valid settings");
        let is_same = [0, 1, 2].map(|plane| samples(&clip, plane) == samples(&source, plane));
        assert_eq!(is_same, expected, "{layout:?}, chroma: {chroma}");
        revontulet_testkit::check_gpu(&clip, 2e-6);
    }
}

/// With U and V as large as Y and the same samples, all three have to come out the same.
#[test]
fn all_planes_get_the_same_treatment() {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv444, 24, 18);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    let source = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        ((at.x * 37 + at.y * 91) % 101) as f32 / 101.0
    });
    let clip = made(source, |settings| settings.filters_chroma = true);
    for plane in [1, 2] {
        assert_eq!(samples(&clip, plane), samples(&clip, 0), "plane {plane}");
    }
}

/// Few levels make many lines equally good, but for how floats are rounded. The CPU and the GPU have
/// to choose the same one.
#[test]
fn ties_are_the_same_on_the_gpu() {
    for picture in 0..8 {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, 64, 48);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), move |at| {
            let mut number = (picture * 48 + at.y) * 64 + at.x + 1;
            // A few rounds of a simple generator, for noise without a pattern.
            for _ in 0..4 {
                number = (number * 1_103_515_245 + 12_345) % (1 << 31);
                number ^= number >> 15;
            }
            let edge = if (at.x + at.y / 2) % 23 < 9 { 60 } else { 170 };
            (edge + number % 61 - 30) as f32 / 255.0
        });
        let clip = made(clip, |settings| {
            (settings.strength, settings.restore) = (1.0, 0.0)
        });
        revontulet_testkit::check_gpu(&clip, 2e-6);
    }
}

#[test]
fn tiny_pictures_work() {
    for (width, height) in [(1, 1), (2, 1), (1, 3), (3, 2)] {
        let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Grey, width, height);
        let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
        let clip = revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
            ((at.x * 5 + at.y * 3) % 7) as f32 / 7.0
        });
        let clip = made(clip, |_| {});
        assert!(
            samples(&clip, 0).iter().all(|number| number.is_finite()),
            "{width}x{height}"
        );
        revontulet_testkit::check_gpu(&clip, 2e-6);
    }
}

#[test]
fn what_cannot_be_done_is_refused() {
    let changes: [(Change, &str); 4] = [
        (|settings| settings.strength = 1.1, "invalid strength"),
        (|settings| settings.restore = f32::NAN, "invalid restore"),
        (|settings| settings.radius = 0, "invalid radius"),
        (|settings| settings.radius = 3, "invalid radius"),
    ];
    for (change, part) in changes {
        let mut settings = MosquitoNoiseSettings::default();
        change(&mut settings);
        let clip = source(&PICTURES[0], SampleFormat::U8, FieldOrder::Progressive);
        let error = clip
            .remove_mosquito_noise(&settings)
            .expect_err("out of range");
        assert!(error.to_string().contains(part), "{error}");
    }
    let clip = source(&PICTURES[0], SampleFormat::U8, FieldOrder::TopFirst);
    let error = revontulet_testkit::render_frame(&made(clip, |_| {}), 0);
    let error = error.expect_err("rows would be mixed").to_string();
    assert!(error.contains("interlaced"), "{error}");
}
