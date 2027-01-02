//! Tries the limits that help and interfaces show with the filters themselves.

use std::path::Path;

use revontulet::ChromaLocation;
use revontulet::Clip;
use revontulet::ClipInfo;
use revontulet::ColourDescription;
use revontulet::ColourPrimaries;
use revontulet::ColourRange;
use revontulet::FieldOrder;
use revontulet::FiltersExt;
use revontulet::FrameShape;
use revontulet::MatrixCoefficients;
use revontulet::PlaneLayout;
use revontulet::Rational;
use revontulet::SampleFormat;
use revontulet::TransferFunction;

use crate::files::Files;
use crate::given::Given;
use crate::limit_table;
use crate::limits::Limits;
use crate::setting::Clips;
use crate::setting_info::Input;
use crate::setting_info::SettingInfo;
use crate::step_info::Apply;
use crate::step_info::StepInfo;
use crate::steps;
use crate::workflow::Argument;
use crate::workflow::Workflow;

/// Lines for steps that cannot do without some settings, or have limits only with others.
const LINES: &[&str] = &[
    "area_mask columns=10..100 rows=10..100 softness=1",
    "blur across=gaussian:1 down=gaussian:1",
    "bright_text_mask threshold=1",
    "contrasharpen original=other radius=1",
    "contrasharpen_dehaloed original=other sharpness=1",
    "contrast_adaptive_sharpen sharpness=1",
    "crossfade next=other frames=2",
    "dark_edge_mask blur=1",
    "degrain_from around=other",
    "descale width=1280 height=720",
    "descale_mask enlarged=other width=320 height=240 threshold=1",
    "dpir weights=drunet_color.pth",
    "eedi2 rows=deinterlace",
    "eedi3 rows=deinterlace",
    "even_out_fades colour=16,128,128 strength=average",
    "fading_subtitle_mask clean=other least=1 growth=2",
    "ffdnet weights=ffdnet_color.pth",
    "freeze_frames frames=1 show=0",
    "good_resize width=320 height=240 transfer=bt709 range=limited",
    "grain_mask luma_scaling=1",
    "grow radius=1 shape=square",
    "interquartile_mean radius=1",
    "limit_change original=other",
    "line_mask threshold=1",
    "median radius=1",
    "overlay over=other",
    "plane plane=1",
    "remove_frames frames=1",
    "remove_grain modes=1",
    "rife model=steps_between.onnx",
    "run_network model=steps_filled.onnx extra_plane=0.5",
    "repair original=other modes=1",
    "replace_frames other=other frames=1",
    "repair_deinterlaced order=top_first",
    "qtgmc order=top_first",
    "resize width=320 height=240",
    "sangnom rows=deinterlace",
    "scene_starts threshold=1",
    "set_frame_rate rate=25",
    "set_pixel_aspect aspect=1",
    "shrink radius=1 shape=square",
    "soothe original=other",
    "subtitle_mask clean=other growth=2",
    "temporal_median frames=1",
    "tone_map curve=hable:11 exposure=1",
    "undo_decimation cycle=5 offset=0",
    "vertical_cleaner modes=1",
];

/// What is tried on RGB in floats.
const IN_FLOATS: [&str; 9] = [
    "descale",
    "dpir",
    "ffdnet",
    "hdr_to_sdr",
    "retinex",
    "retinex_rgb",
    "rife",
    "run_network",
    "tone_map",
];

fn clip(step: &str) -> Clip {
    let mut colour = ColourDescription::default();
    colour.primaries = ColourPrimaries::Bt709;
    colour.transfer = TransferFunction::Bt709;
    let (sample, layout) = if IN_FLOATS.contains(&step) {
        colour.matrix = MatrixCoefficients::Identity;
        colour.range = ColourRange::Full;
        (SampleFormat::F32, PlaneLayout::Rgb)
    } else {
        colour.matrix = MatrixCoefficients::Bt709;
        colour.range = ColourRange::Limited;
        colour.chroma_location = ChromaLocation::Left;
        (SampleFormat::U8, PlaneLayout::Yuv420)
    };
    let shape = FrameShape::new(sample, layout, 1920, 1080);
    let mut info = ClipInfo::try_new(shape, 200).expect("the shape is possible");
    info.frame_rate = Some(Rational::new(25, 1));
    revontulet_testkit::generated_clip(info)
        .set_colour(colour)
        .set_field_order(FieldOrder::Progressive)
}

/// A step on a clip that it takes.
struct Tried {
    step: &'static StepInfo,
    clip: Clip,
    clips: Clips,
    arguments: Vec<Argument>,
}

impl Tried {
    fn new(step: &'static StepInfo) -> Self {
        let is_it = |line: &&&str| line.split(' ').next() == Some(step.name);
        let line = LINES.iter().find(is_it).map_or(step.name, |line| line);
        let workflow: Workflow = line.parse().expect("the line is right");
        let clip = clip(step.name);
        Self {
            step,
            clips: Clips::from([("other".to_owned(), clip.clone())]),
            clip,
            arguments: workflow.steps[0].arguments.clone(),
        }
    }

    /// Whether the filter takes this value.
    fn takes(&self, setting: &str, value: &str) -> Result<(), String> {
        let Apply::Filter(filter) = self.step.apply else {
            return Err("it is no filter".to_owned());
        };
        let mut arguments = self.arguments.clone();
        arguments.retain(|argument| argument.name.as_deref() != Some(setting));
        arguments.push(Argument {
            name: Some(setting.to_owned()),
            value: value.to_owned(),
        });
        let weights =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/networks/tests/data");
        let files = Files::all();
        let mut given = Given::new(&arguments, &self.clips, &weights, &files);
        filter(self.clip.clone(), &mut given)?;
        given.finish(self.step.name, &self.step.settings())
    }

    /// A number as this setting takes it: twice for a range, and as often as needed for a list.
    fn written(&self, setting: &SettingInfo, number: f64) -> String {
        let is_it = |argument: &&Argument| argument.name.as_deref() == Some(setting.name);
        let given = self.arguments.iter().find(is_it);
        let usual = given.map(|argument| &argument.value);
        let usual = usual.or(setting.default.as_ref());
        let count = usual.map_or(1, |usual| usual.split(',').count());
        vec![number.to_string(); count].join(",")
    }

    /// What is wrong with the limits that are stated for a setting.
    fn faults(&self, setting: &SettingInfo) -> Vec<String> {
        let (good, bad): (Vec<f64>, Vec<f64>) = match setting.limits {
            // It takes one of three words.
            None if setting.name == "doubler" => return Vec::new(),
            None => return vec!["it has no limits in `limit_table.rs`".to_owned()],
            Some(Limits::Words(words)) => return self.faults_of_words(setting, words),
            Some(Limits::Between(least, most)) => (
                vec![least, most],
                vec![below(setting, least), above(setting, most)],
            ),
            Some(Limits::Above(least, most)) => {
                (vec![least + 0.001, most], vec![least, above(setting, most)])
            }
            Some(Limits::AtLeast(least)) => (vec![least, 1e9], vec![below(setting, least)]),
            Some(Limits::AtMost(most)) => (vec![most, -1e9], vec![above(setting, most)]),
            Some(Limits::MoreThan(least)) => (vec![least + 0.001, 1e9], vec![least]),
            Some(Limits::OneOf(numbers)) => {
                let between = numbers.windows(2).map(|pair| (pair[0] + pair[1]) / 2.0);
                let ends = [numbers[0] / 2.0, numbers[numbers.len() - 1] * 2.0];
                (numbers.to_vec(), between.chain(ends).collect())
            }
        };
        let mut faults = Vec::new();
        if innermost(&setting.input) == &Input::Range {
            let (&[least, most], &[under, over]) = (&good[..], &bad[..]) else {
                return vec!["two numbers need two ends".to_owned()];
            };
            let pairs = [
                (least, most, true),
                (under, most, false),
                (least, over, false),
            ];
            for (start, end, is_good) in pairs {
                let value = format!("{start}..{end}");
                faults.extend(self.fault(setting, &value, is_good));
            }
            return faults;
        }
        for (numbers, is_good) in [(good, true), (bad, false)] {
            for number in numbers {
                let value = self.written(setting, number);
                faults.extend(self.fault(setting, &value, is_good));
            }
        }
        faults
    }

    /// Words with numbers inside have examples, such as `gaussian:64`.
    fn faults_of_words(&self, setting: &SettingInfo, words: &str) -> Vec<String> {
        if !matches!(innermost(&setting.input), Input::Phrase(_)) {
            return Vec::new();
        }
        let examples = words.split('`').skip(1).step_by(2);
        // `left:top:width:height` names the parts.
        examples
            .filter(|example| !example.starts_with("left:"))
            .filter_map(|example| self.fault(setting, example, true))
            .collect()
    }

    fn fault(&self, setting: &SettingInfo, value: &str, is_good: bool) -> Option<String> {
        match (self.takes(setting.name, value), is_good) {
            (Err(reason), true) => Some(format!("{value} is refused: {reason}")),
            (Ok(()), false) => Some(format!("{value} is taken, but is outside of the limits")),
            _ => None,
        }
    }
}

fn innermost(input: &Input) -> &Input {
    match input {
        Input::List(input) | Input::OrNone(input) => innermost(input),
        input => input,
    }
}

/// By how little a number is outside. Large floats cannot tell smaller steps.
fn a_little(setting: &SettingInfo, limit: f64) -> f64 {
    match innermost(&setting.input) {
        Input::WholeNumber => 1.0,
        _ => (limit.abs() * 1e-5).max(0.001),
    }
}

fn below(setting: &SettingInfo, limit: f64) -> f64 {
    limit - a_little(setting, limit)
}

fn above(setting: &SettingInfo, limit: f64) -> f64 {
    limit + a_little(setting, limit)
}

fn has_numbers(setting: &SettingInfo) -> bool {
    matches!(
        innermost(&setting.input),
        Input::Number | Input::WholeNumber | Input::Range | Input::Phrase(_)
    )
}

#[test]
fn filters_take_what_the_limits_say() {
    let mut wrong = Vec::new();
    for step in steps::steps() {
        if !matches!(step.apply, Apply::Filter(_)) {
            continue;
        }
        let tried = Tried::new(step);
        for setting in step
            .settings()
            .iter()
            .filter(|setting| has_numbers(setting))
        {
            let name = format!("{} {}", step.name, setting.name);
            let faults = tried.faults(setting);
            wrong.extend(faults.into_iter().map(|fault| format!("{name}: {fault}")));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn limits_are_for_settings_that_are_there() {
    for (name, limits) in limit_table::LIMITS {
        let step = steps::steps().find(|step| step.name == *name);
        let settings = step.expect("the step is there").settings();
        for (setting, _) in *limits {
            let found = settings.iter().find(|found| found.name == *setting);
            assert!(
                found.is_some_and(has_numbers),
                "{name} has no numbers in {setting}"
            );
        }
    }
}
