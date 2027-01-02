//! The networks, against a second implementation in `scripts/gen-test-networks.py`, and on the
//! GPU.

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::FrameProperties;
use revontulet_api::FrameShape;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_api::SampleFormat;
use revontulet_api::TransferFunction;
use revontulet_networks::DpirSettings;
use revontulet_networks::DpirTask;
use revontulet_networks::FfdnetSettings;
use revontulet_networks::NetworkModel;
use revontulet_networks::NetworkWeights;
use revontulet_networks::NetworksExt;
use revontulet_networks::RunNetworkSettings;

const WIDTH: usize = 35;
const HEIGHT: usize = 21;

/// Goes from -0.1 to 1.1, so some of it has to be held.
fn clip(sample: SampleFormat, layout: PlaneLayout, properties: FrameProperties) -> Clip {
    let shape = FrameShape::new(sample, layout, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, properties, |at| {
        let number = (at.x * 7 + at.y * 13 + at.x * at.y + at.plane * 29) % 64;
        number as f32 / 63.0 * 1.2 - 0.1
    })
}

fn floats(layout: PlaneLayout) -> Clip {
    clip(SampleFormat::F32, layout, FrameProperties::default())
}

fn weights(name: &str) -> NetworkWeights {
    NetworkWeights::open(format!("tests/data/{name}.pth")).expect("the file is there")
}

fn dpir(removes: DpirTask, strength: f32) -> DpirSettings {
    let mut settings = DpirSettings::default();
    settings.removes = removes;
    settings.strength = strength;
    settings
}

/// Compares with the numbers in a file, and the GPU with the CPU.
fn check(made: &Clip, name: &str) {
    let expected = std::fs::read(format!("tests/data/{name}.f32")).expect("the file is there");
    let (expected, _) = expected.as_chunks::<4>();
    let mut expected = expected.iter().map(|&bytes| f32::from_le_bytes(bytes));
    let frame = revontulet_testkit::render_frame(made, 0).expect("it renders");
    for plane in 0..made.info().plane_count() {
        let rows = frame.rows::<f32>(plane).expect("they are floats");
        for (y, row) in rows.enumerate() {
            for (x, sample) in row.iter().enumerate() {
                let expected = expected.next().expect("the file has all samples");
                assert!(
                    (sample - expected).abs() < 1e-5,
                    "{name}, plane {plane}, {x}, {y}: {sample} is not {expected}"
                );
            }
        }
    }
    assert_eq!(expected.next(), None, "{name} has more samples");
    revontulet_testkit::check_gpu(made, 2e-5);
}

fn with_strength(strength: f32) -> FfdnetSettings {
    let mut settings = FfdnetSettings::default();
    settings.strength = strength;
    settings
}

#[test]
fn ffdnet_equals_the_reference() -> Result<()> {
    let colour = floats(PlaneLayout::Rgb).ffdnet(&weights("ffdnet_color"), &with_strength(20.0))?;
    check(&colour, "ffdnet_color");
    let grey = floats(PlaneLayout::Grey).ffdnet(&weights("ffdnet_gray"), &with_strength(20.0))?;
    check(&grey, "ffdnet_gray");
    Ok(())
}

/// The strength of blocks counts from 0 to 100.
#[test]
fn dpir_equals_the_reference() -> Result<()> {
    let noise = dpir(DpirTask::Noise, 20.0);
    let colour = floats(PlaneLayout::Rgb).dpir(&weights("drunet_color"), &noise)?;
    check(&colour, "drunet_color");
    let blocks = dpir(DpirTask::Blocks, 20.0);
    let grey = floats(PlaneLayout::Grey).dpir(&weights("drunet_gray"), &blocks)?;
    check(&grey, "drunet_gray");
    Ok(())
}

fn artcnn_weights(name: &str) -> NetworkWeights {
    NetworkWeights::open(format!("tests/data/{name}.onnx")).expect("the file is there")
}

#[test]
fn artcnn_equals_the_reference() -> Result<()> {
    for name in ["artcnn_small", "artcnn_large"] {
        let made = floats(PlaneLayout::Grey).artcnn(&artcnn_weights(name))?;
        assert_eq!(made.info().width, 2 * WIDTH, "{name}");
        assert_eq!(made.info().height, 2 * HEIGHT, "{name}");
        check(&made, name);
    }
    Ok(())
}

#[test]
fn artcnn_takes_only_what_fits() {
    let small = artcnn_weights("artcnn_small");
    let error = message(floats(PlaneLayout::Rgb).artcnn(&small));
    assert!(error.contains("it is for a single plane"), "{error}");
    for other in [artcnn_weights("artcnn_other"), weights("ffdnet_gray")] {
        let error = message(floats(PlaneLayout::Grey).artcnn(&other));
        assert!(error.contains("not of a network of ArtCNN"), "{error}");
    }
    let error = message(floats(PlaneLayout::Grey).ffdnet(&small, &with_strength(5.0)));
    assert!(error.ends_with("it has no table model.0.weight"), "{error}");
}

fn message(made: Result<Clip>) -> String {
    match made {
        Ok(_) => panic!("it was accepted"),
        Err(error) => error.to_string(),
    }
}

fn model(name: &str) -> NetworkModel {
    NetworkModel::open(format!("tests/data/{name}.onnx")).expect("the network can be used")
}

fn filled(number: f32) -> RunNetworkSettings {
    let mut settings = RunNetworkSettings::default();
    settings.extra_plane = Some(number);
    settings
}

/// Together they have every step that can be used.
#[test]
fn networks_of_files_equal_the_reference() -> Result<()> {
    for (name, layout, enlarges) in [
        ("steps_unet", PlaneLayout::Rgb, 2),
        ("steps_compact", PlaneLayout::Grey, 2),
        ("steps_flow", PlaneLayout::Rgb, 1),
        ("steps_windows", PlaneLayout::Rgb, 2),
        ("steps_blocks", PlaneLayout::Grey, 1),
    ] {
        let model = model(name);
        assert_eq!(model.enlarges(), enlarges, "{name}");
        assert_eq!(model.planes(), layout.plane_count(), "{name}");
        assert_eq!(model.made_planes(), layout.plane_count(), "{name}");
        let made = floats(layout).run_network(&model, &RunNetworkSettings::default())?;
        assert_eq!(made.info().width, enlarges * WIDTH, "{name}");
        check(&made, name);
    }
    Ok(())
}

#[test]
fn a_number_can_fill_one_more_plane() -> Result<()> {
    let model = model("steps_filled");
    assert_eq!((model.planes(), model.made_planes()), (4, 3));
    let made = floats(PlaneLayout::Rgb).run_network(&model, &filled(0.25))?;
    check(&made, "steps_filled");
    let without = floats(PlaneLayout::Rgb).run_network(&model, &RunNetworkSettings::default());
    let error = message(without);
    assert!(error.contains("Set what fills the other one"), "{error}");
    Ok(())
}

/// U and V are around 0 in floats. Otherwise it is the picture that the other networks get.
fn yuv() -> Clip {
    let shape = FrameShape::new(SampleFormat::F32, PlaneLayout::Yuv444, WIDTH, HEIGHT);
    let info = ClipInfo::try_new(shape, 1).expect("a valid clip");
    revontulet_testkit::painted_clip(info, FrameProperties::default(), |at| {
        let number = (at.x * 7 + at.y * 13 + at.x * at.y + at.plane * 29) % 64;
        let offset = if at.plane == 0 { 0.0 } else { 0.5 };
        number as f32 / 63.0 * 1.2 - 0.1 - offset
    })
}

#[test]
fn networks_can_make_only_the_colours() -> Result<()> {
    let model = model("steps_colours");
    assert_eq!((model.planes(), model.made_planes()), (3, 2), "the planes");
    let plain = RunNetworkSettings::default();
    let made = yuv().run_network(&model, &plain)?;
    assert_eq!(made.info().layout, PlaneLayout::Yuv444, "it stays");
    check(&made, "steps_colours");
    let source = revontulet_testkit::render_frame(&yuv(), 0)?;
    let frame = revontulet_testkit::render_frame(&made, 0)?;
    let is_same = frame.rows::<f32>(0)?.eq(source.rows::<f32>(0)?);
    assert!(is_same, "Y stays, also beyond black and white");
    Ok(())
}

#[test]
fn only_networks_for_colours_take_yuv() {
    let plain = RunNetworkSettings::default();
    let error = message(floats(PlaneLayout::Rgb).run_network(&model("steps_colours"), &plain));
    assert!(error.contains("U and V of clips in YUV 4:4:4"), "{error}");
    for (clip, name) in [
        (yuv(), "steps_unet"),
        (floats(PlaneLayout::Yuv420), "steps_colours"),
    ] {
        let made = clip.run_network(&model(name), &plain);
        let error = made.expect_err("it has the wrong layout");
        let is_named = matches!(error, Error::UnsupportedLayout { .. });
        assert!(is_named, "{name}: {error}");
    }
    let made = yuv().run_network(&model("steps_colours"), &filled(0.5));
    assert!(made.is_err(), "nothing can fill a plane there");
}

#[test]
fn networks_of_files_must_fit_the_clip() {
    let plain = RunNetworkSettings::default();
    for (name, layout, settings, part) in [
        (
            "steps_unet",
            PlaneLayout::Grey,
            &plain,
            "its result has 3 planes",
        ),
        (
            "steps_compact",
            PlaneLayout::Rgb,
            &plain,
            "its result has 1 planes",
        ),
        (
            "steps_unet",
            PlaneLayout::Rgb,
            &filled(0.5),
            "it takes 3 planes, and not the 3 of the clip and a filled one",
        ),
        (
            "steps_unet",
            PlaneLayout::Rgb,
            &filled(f32::NAN),
            "invalid extra_plane",
        ),
        (
            "steps_filled",
            PlaneLayout::Rgb,
            &filled(1.5),
            "it is 1.5, but must be from 0 to 1",
        ),
    ] {
        let error = message(floats(layout).run_network(&model(name), settings));
        assert!(error.contains(part), "{error}");
    }
}

#[test]
fn weights_must_fit() {
    let error =
        message(floats(PlaneLayout::Rgb).ffdnet(&weights("ffdnet_gray"), &with_strength(5.0)));
    assert!(
        error.ends_with("model.0.weight makes 7 planes of 5, but there are 13"),
        "{error}"
    );
    let settings = DpirSettings::default();
    let error = message(floats(PlaneLayout::Rgb).dpir(&weights("ffdnet_color"), &settings));
    assert!(error.ends_with("it has no table m_head.weight"), "{error}");
    let error =
        message(floats(PlaneLayout::Grey).ffdnet(&weights("drunet_gray"), &with_strength(5.0)));
    assert!(error.ends_with("it has no table model.0.weight"), "{error}");
    let missing = NetworkWeights::open("tests/data/missing.pth");
    assert!(matches!(missing, Err(Error::Io { .. })), "{missing:?}");
    let other = NetworkWeights::open("tests/data/ffdnet_gray.f32");
    assert!(matches!(other, Err(Error::Open { .. })), "{other:?}");
}

#[test]
fn wrong_clips_and_strengths_are_refused() {
    let weights = weights("ffdnet_color");
    for strength in [-1.0, 101.0, f32::NAN] {
        let error = message(floats(PlaneLayout::Rgb).ffdnet(&weights, &with_strength(strength)));
        assert!(error.contains("invalid strength"), "{error}");
    }
    let plain = FrameProperties::default();
    let made = clip(SampleFormat::U8, PlaneLayout::Rgb, plain.clone())
        .ffdnet(&weights, &with_strength(5.0));
    assert!(matches!(made, Err(Error::UnsupportedSample { .. })));
    let made =
        clip(SampleFormat::F32, PlaneLayout::Yuv444, plain).ffdnet(&weights, &with_strength(5.0));
    assert!(matches!(made, Err(Error::UnsupportedLayout { .. })));
}

#[test]
fn wrong_frames_are_refused() -> Result<()> {
    let weights = weights("ffdnet_color");
    let mut linear = FrameProperties::default();
    linear.colour.transfer = TransferFunction::Linear;
    let mut interlaced = FrameProperties::default();
    interlaced.field_order = FieldOrder::TopFirst;
    for (properties, part) in [(linear, "linear light"), (interlaced, "interlaced")] {
        let made = clip(SampleFormat::F32, PlaneLayout::Rgb, properties)
            .ffdnet(&weights, &with_strength(5.0))?;
        let error = revontulet_testkit::render_frame(&made, 0).expect_err("it is refused");
        assert!(error.to_string().contains(part), "{error}");
        revontulet_testkit::check_gpu_refuses(&made, 0, part);
    }
    Ok(())
}
