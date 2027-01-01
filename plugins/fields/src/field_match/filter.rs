//! The filter itself, and its settings.

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::Error;
use revontulet_api::FieldOrder;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameMut;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuFrame;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::Inputs;
use revontulet_api::PlaneLayout;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use super::candidates;
use super::candidates::Around;
use super::candidates::Candidate;
use super::candidates::Rows;
use super::combs;
use super::combs::CombLimits;
use super::combs::CombPlanes;
use super::combs::CombShaders;
use super::comparison;
use super::comparison::Compared;
use super::comparison::ComparisonShaders;
use super::comparison::Misfits;
use super::scene_change;
use super::scene_change::SceneShaders;
use crate::blocks;
use crate::levels;
use crate::number::Exact;
use crate::wide;

const NAME: &str = "match_fields";

/// When to look for a candidate with clearly fewer combs than the one that was chosen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum CombCheck {
    /// The choice stays as the comparison made it.
    Never,
    /// Next to a complete change of the picture, where the comparison is often wrong.
    #[default]
    SceneChanges,
    /// In every frame, which is slower.
    Always,
}

/// How [`match_fields`](crate::FieldsExt::match_fields) matches fields.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct FieldMatchSettings {
    /// Which field comes first. `Unspecified`, the default, goes by what each frame
    /// states, and leaves progressive frames as they are. `Progressive` is an error.
    pub order: FieldOrder,
    /// Which candidates to try, from 0 to 5 as in the originals. 1 by default.
    pub mode: u8,
    /// Keeps the second field and looks for the best first one. If not, which is the
    /// default, it keeps the first field.
    pub matches_first_field: bool,
    /// Whether U and V also take part in the comparison. On by default.
    pub compares_chroma: bool,
    /// Rows that are left out of the comparison, such as those with subtitles. None by
    /// default.
    pub ignored_rows: Range<usize>,
    /// When to look for a candidate with fewer combs, by default at scene changes.
    pub comb_check: CombCheck,
    /// By how many steps of 8-bit video a row has to stand out to be combed: from 0 to
    /// 255, 9 by default.
    pub comb_threshold: f32,
    /// How many combed samples in a block make a combed frame. 80 by default.
    pub comb_limit: usize,
    /// Whether combs in U and V count too. On by default.
    pub finds_chroma_combs: bool,
    /// Width of a block: a power of 2 from 4 to 512, 16 by default.
    pub block_width: usize,
    /// Its height, with the same limits and default.
    pub block_height: usize,
    /// From how much difference in percent of the possible one on a scene changes. 12 by
    /// default.
    pub scene_threshold: f64,
    /// Takes the fields of the result from this clip, not from the one that is examined.
    /// Any format and size will do, but it needs as many frames.
    pub output: Option<Clip>,
    /// A deinterlaced version of the clip that gives the result, in the same format and
    /// size and with the same colours. Its frames replace those that are still combed.
    pub fallback: Option<Clip>,
}

impl Default for FieldMatchSettings {
    fn default() -> Self {
        Self {
            order: FieldOrder::Unspecified,
            mode: 1,
            matches_first_field: false,
            compares_chroma: true,
            ignored_rows: 0..0,
            comb_check: CombCheck::SceneChanges,
            comb_threshold: 9.0,
            comb_limit: 80,
            finds_chroma_combs: true,
            block_width: 16,
            block_height: 16,
            scene_threshold: 12.0,
            output: None,
            fallback: None,
        }
    }
}

struct FieldMatch {
    output: ClipInfo,
    order: FieldOrder,
    mode: Mode,
    matches_first_field: bool,
    step: i32,
    planes: Vec<Compared>,
    comb_planes: CombPlanes,
    comb_check: CombCheck,
    comb_limits: CombLimits,
    comb_limit: usize,
    scene_limit: u64,
    /// Which input gives the result.
    output_input: usize,
    fallback_input: Option<usize>,
    shaders: Shaders,
}

struct Shaders {
    /// The same number everywhere.
    constant: GpuShader,
    comparison: ComparisonShaders,
    combs: CombShaders,
    scene: SceneShaders,
    choice: GpuShader,
    weave: GpuShader,
}

/// Which candidates a mode compares, in that order.
struct Mode {
    /// The first of them is `c`, compared with these.
    compared: Vec<Candidate>,
    /// What to try after that. The other of `p` and `c` if this is empty.
    tried: Vec<Candidate>,
}

impl Mode {
    /// The original names of modes: 0 `p/c`, 1 `p/c + n`, 2 `p/c + u`, 3 `p/c + n + u/b`,
    /// 4 `p/c/n`, 5 `p/c/n + u/b`.
    fn new(mode: u8, matches_first_field: bool) -> Option<Self> {
        use Candidate::B;
        use Candidate::N;
        use Candidate::P;
        use Candidate::U;

        let (compared, tried) = match mode {
            0 => (vec![P], vec![]),
            1 => (vec![P], vec![N]),
            2 => (vec![P], vec![U]),
            3 => (vec![P], vec![N, U, B]),
            4 => (vec![P, N], vec![]),
            5 => (vec![P, N], vec![U, B]),
            _ => return None,
        };
        let placed = |candidates: Vec<Candidate>| -> Vec<Candidate> {
            let candidates = candidates.into_iter();
            if matches_first_field {
                candidates.map(Candidate::mirrored).collect()
            } else {
                candidates.collect()
            }
        };
        Some(Self {
            compared: placed(compared),
            tried: placed(tried),
        })
    }

    /// What to try instead of `chosen`.
    fn tried(&self, chosen: Candidate) -> Vec<Candidate> {
        if !self.tried.is_empty() {
            return self.tried.clone();
        }
        let previous = self.compared[0];
        vec![if chosen == previous {
            Candidate::C
        } else {
            previous
        }]
    }

    /// Whether the combs of a candidate have to be counted.
    fn needs(&self, candidate: Candidate, tries: bool) -> bool {
        candidate == Candidate::C
            || self.compared.contains(&candidate)
            || (tries && self.tried.contains(&candidate))
    }
}

/// Whether a candidate with `other` combed samples is to replace one with `chosen`.
fn is_better(other: usize, chosen: usize, limit: usize) -> bool {
    (other * 3 < chosen || (other * 2 < chosen && chosen > limit))
        && chosen.abs_diff(other) >= 30
        && other < limit
}

pub(crate) fn match_fields(clip: Clip, settings: &FieldMatchSettings) -> Result<Clip> {
    let invalid = |argument, reason: String| Error::invalid_argument(NAME, argument, reason);
    let input = clip.info().clone();
    input.validate()?;
    let has_chroma = match input.layout {
        PlaneLayout::Rgb => {
            return Err(invalid(
                "clip",
                "it is RGB, but needs a luma plane".to_owned(),
            ));
        }
        layout => layout != PlaneLayout::Grey,
    };
    if settings.order == FieldOrder::Progressive {
        let reason = "progressive frames have no fields to match".to_owned();
        return Err(invalid("order", reason));
    }
    let mode = Mode::new(settings.mode, settings.matches_first_field).ok_or_else(|| {
        invalid(
            "mode",
            format!("it is {}, but must be from 0 to 5", settings.mode),
        )
    })?;
    if !(0.0..=255.0).contains(&settings.comb_threshold) {
        let reason = format!(
            "it is {}, but must be from 0 to 255",
            settings.comb_threshold
        );
        return Err(invalid("comb_threshold", reason));
    }
    if !(0.0..=100.0).contains(&settings.scene_threshold) {
        let reason = format!(
            "it is {}, but must be from 0 to 100",
            settings.scene_threshold
        );
        return Err(invalid("scene_threshold", reason));
    }
    let (block_width, block_height) = (settings.block_width, settings.block_height);
    blocks::check(NAME, block_width, block_height)?;
    if settings.comb_limit > block_width * block_height {
        let reason = format!("a block has fewer than {} samples", settings.comb_limit);
        return Err(invalid("comb_limit", reason));
    }

    let mut inputs = vec![clip];
    let mut add = |clip: &Option<Clip>| {
        clip.as_ref().map(|clip| {
            inputs.push(clip.clone());
            inputs.len() - 1
        })
    };
    let output_input = add(&settings.output).unwrap_or(0);
    let fallback_input = add(&settings.fallback);
    let output = inputs[output_input].info().clone();
    if output.frame_count != input.frame_count {
        let reason = format!(
            "it has {} frames, not {}",
            output.frame_count, input.frame_count
        );
        return Err(invalid("output", reason));
    }
    if let Some(fallback) = &settings.fallback {
        let info = fallback.info();
        if info.shape() != output.shape() || info.frame_count != output.frame_count {
            let reason = "it needs the format, size and length of the result".to_owned();
            return Err(invalid("fallback", reason));
        }
    }

    let size = |plane| input.plane_size(plane).expect("the plane exists");
    let luma = size(0);
    let ignored = &settings.ignored_rows;
    let ignored = if ignored.is_empty() {
        0..0
    } else {
        ignored.start.min(luma.height)..ignored.end.min(luma.height)
    };
    let mut planes = Vec::new();
    for plane in 0..if has_chroma && settings.compares_chroma {
        3
    } else {
        1
    } {
        let size = size(plane);
        planes.push(Compared {
            plane,
            size,
            margin: if size.width < luma.width { 4 } else { 8 },
            ignored: if size.height < luma.height {
                ignored.start / 2..ignored.end.div_ceil(2)
            } else {
                ignored.clone()
            },
        });
    }
    let comb_planes = CombPlanes {
        luma,
        chroma: (has_chroma && settings.finds_chroma_combs).then(|| size(1)),
    };
    let step = levels::step(input.sample);
    let comb_limits = CombLimits {
        threshold: (settings.comb_threshold * step as f32) as i32,
        half_width: block_width / 2,
        half_height: block_height / 2,
    };
    let filter = FieldMatch {
        shaders: Shaders {
            constant: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return value(); }")
                .number("value"),
            comparison: ComparisonShaders::new(input.sample, &planes),
            combs: CombShaders::new(input.sample, comb_limits, comb_planes),
            scene: SceneShaders::new(input.sample),
            choice: choice(&tries(&mode), settings.comb_limit),
            weave: weave(fallback_input.is_some()),
        },
        output,
        order: settings.order,
        mode,
        matches_first_field: settings.matches_first_field,
        step,
        planes,
        comb_planes,
        comb_check: settings.comb_check,
        comb_limits,
        comb_limit: settings.comb_limit,
        scene_limit: wide::share(
            settings.scene_threshold,
            levels::highest(input.sample),
            luma.width * luma.height,
        ),
        output_input,
        fallback_input,
    };
    Ok(Clip::from_filter(inputs, filter))
}

/// WGSL that tries the candidates of a mode.
fn tries(mode: &Mode) -> String {
    use std::fmt::Write;

    let mut text = String::new();
    if mode.tried.is_empty() {
        let (previous, current) = (mode.compared[0].index(), Candidate::C.index());
        write!(
            text,
            "way = better(way, select({previous}, {current}, way == {previous}));"
        )
        .expect("a string takes all text");
    }
    for tried in &mode.tried {
        write!(text, "way = better(way, {});", tried.index()).expect("a string takes all text");
    }
    text
}

/// Tries other candidates, and takes those that have clearly fewer combs. Gives the best
/// one, and whether it is combed.
fn choice(tries: &str, limit: usize) -> GpuShader {
    let text = format!(
        "
const LIMIT = {limit}.0;
fn combs(way: i32) -> f32 {{
    switch way {{
        case 0: {{ return combs0(vec2(0, 0)); }}
        case 1: {{ return combs1(vec2(0, 0)); }}
        case 2: {{ return combs2(vec2(0, 0)); }}
        case 3: {{ return combs3(vec2(0, 0)); }}
        default: {{ return combs4(vec2(0, 0)); }}
    }}
}}
fn better(way: i32, other: i32) -> i32 {{
    let own = combs(way);
    let found = combs(other);
    let is_better = (found * 3.0 < own || (found * 2.0 < own && own > LIMIT))
        && abs(found - own) >= 30.0 && found < LIMIT;
    return select(way, other, is_better);
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var way = i32(chosen(vec2(0, 0)));
    if tries(vec2(0, 0)) > 0.0 {{ {tries} }}
    return vec4(f32(way), select(0.0, 1.0, combs(way) >= LIMIT), 0.0, 0.0);
}}
"
    );
    let mut shader = GpuShader::new(text).source("chosen").source("tries");
    for candidate in Candidate::ALL {
        shader = shader.source(&format!("combs{}", candidate.index()));
    }
    shader
}

fn weave(has_fallback: bool) -> GpuShader {
    let fallback = if has_fallback {
        "if choice(vec2(0, 0)).y > 0.0 { return fallback(at); }"
    } else {
        ""
    };
    let text = format!(
        "{}
fn pixel(at: vec2<i32>) -> f32 {{
    {fallback}
    return woven(i32(choice(vec2(0, 0)).x), i32(field()), at);
}}
",
        candidates::TEXT
    );
    let mut shader = comparison::around(GpuShader::new(text)).vector_source("choice");
    if has_fallback {
        shader = shader.source("fallback");
    }
    shader.number("field")
}

/// What was found out about a frame.
struct Choice {
    candidate: Candidate,
    /// Whether to use the frame of `fallback`.
    is_combed: bool,
}

impl FieldMatch {
    /// The first row of the field that is matched: 0 or 1. `None` leaves the frame as it
    /// is.
    fn field(&self, n: usize, found: &FrameProperties) -> Result<Option<usize>> {
        let order = match self.order {
            FieldOrder::Unspecified => found.field_order,
            order => order,
        };
        let second = match order {
            FieldOrder::Progressive => return Ok(None),
            FieldOrder::TopFirst => 1,
            FieldOrder::BottomFirst => 0,
            _ => {
                return Err(Error::invalid_argument(
                    NAME,
                    "order",
                    format!("frame {n} does not state its field_order, so set it"),
                ));
            }
        };
        Ok(Some(if self.matches_first_field {
            1 - second
        } else {
            second
        }))
    }

    fn choose<T: Exact>(&self, frames: &Around<&Frame>, field: usize) -> Result<Choice> {
        let mut planes = Vec::new();
        let combed_planes = if self.comb_planes.chroma.is_some() {
            3
        } else {
            1
        };
        for plane in 0..self.planes.len().max(combed_planes) {
            planes.push(frames.map(|frame| Ok(frame.rows::<T>(plane)?.collect()))?);
        }
        let planes: Vec<Rows<'_, T>> = planes;
        let mut candidate = Candidate::C;
        for &second in &self.mode.compared {
            let mut misfits = Misfits::default();
            for plane in &self.planes {
                let candidates = [candidate, second];
                plane.add(
                    &planes[plane.plane],
                    field,
                    candidates,
                    self.step,
                    &mut misfits,
                );
            }
            if misfits.prefer_second(self.step) {
                candidate = second;
            }
        }
        let mut counted = [None; Candidate::ALL.len()];
        let mut combs = |candidate: Candidate| {
            *counted[candidate.index()].get_or_insert_with(|| {
                let planes = &planes[..combed_planes];
                combs::most_combed(planes, candidate, field, self.comb_limits)
            })
        };
        let tries = match self.comb_check {
            CombCheck::Never => false,
            CombCheck::SceneChanges => scene_change::is_near(&planes[0], self.scene_limit),
            CombCheck::Always => true,
        };
        if tries {
            for other in self.mode.tried(candidate) {
                if is_better(combs(other), combs(candidate), self.comb_limit) {
                    candidate = other;
                }
            }
        }
        Ok(Choice {
            candidate,
            is_combed: self.fallback_input.is_some() && combs(candidate) >= self.comb_limit,
        })
    }

    /// Puts the fields of a candidate together.
    fn weave<T: Sample>(
        &self,
        frames: &Around<&Frame>,
        candidate: Candidate,
        field: usize,
        output: &mut FrameMut,
    ) -> Result<()> {
        for plane in 0..self.output.plane_count() {
            let mut before = frames.before.rows::<T>(plane)?;
            let mut current = frames.current.rows::<T>(plane)?;
            let mut after = frames.after.rows::<T>(plane)?;
            for (y, to) in output.rows_mut::<T>(plane)?.enumerate() {
                let rows = (before.next(), current.next(), after.next());
                let from = match (candidate, y % 2 == field) {
                    (Candidate::P, true) | (Candidate::B, false) => rows.0,
                    (Candidate::N, true) | (Candidate::U, false) => rows.2,
                    _ => rows.1,
                };
                to.copy_from_slice(from.expect("all frames have as many rows"));
            }
        }
        Ok(())
    }

    fn plan_choice(
        &self,
        work: &mut GpuWork,
        frames: &Around<GpuFrame>,
        field: usize,
    ) -> GpuPicture {
        let read = |pass: GpuPass, plane: usize| frames.read(pass, plane);
        let constant = |work: &mut GpuWork, value: f32| {
            let made = work.scratch(1, 1);
            work.run(GpuPass::new(&self.shaders.constant, &made).number(value));
            made
        };
        let mut chosen = constant(work, Candidate::C.index() as f32);
        for &second in &self.mode.compared {
            let comparison = &self.shaders.comparison;
            chosen = comparison.run(work, &self.planes, read, field, &chosen, second);
        }
        // 1 to try other candidates, and 0 not to.
        let tries = match self.comb_check {
            CombCheck::Never => constant(work, 0.0),
            CombCheck::SceneChanges => {
                let size = self.comb_planes.luma;
                self.shaders.scene.run(work, size, read, self.scene_limit)
            }
            CombCheck::Always => constant(work, 1.0),
        };
        let may_try = self.comb_check != CombCheck::Never;
        let mut combs = Vec::with_capacity(Candidate::ALL.len());
        for candidate in Candidate::ALL {
            let is_needed =
                self.mode.needs(candidate, may_try) && (may_try || self.fallback_input.is_some());
            combs.push(if is_needed {
                let shaders = &self.shaders.combs;
                shaders.run(work, read, field, candidate, &chosen, &tries)
            } else {
                constant(work, 0.0)
            });
        }
        let choice = work.vector_scratch(1, 1);
        let mut pass = GpuPass::new(&self.shaders.choice, &choice);
        pass = pass.read(&chosen).read(&tries);
        for combs in &combs {
            pass = pass.read(combs);
        }
        work.run(pass);
        choice
    }
}

/// The frames around one. That one takes the place of any with other colours, which would
/// not fit.
fn around<F: Clone>(
    get: impl Fn(isize) -> Result<F>,
    properties: impl Fn(&F) -> &FrameProperties,
) -> Result<Around<F>> {
    let current = get(0)?;
    let near = |offset| -> Result<F> {
        let found = get(offset)?;
        let is_usable = properties(&found).colour == properties(&current).colour;
        Ok(if is_usable { found } else { current.clone() })
    };
    Ok(Around {
        before: near(-1)?,
        after: near(1)?,
        current,
    })
}

/// Fails if the frame of `fallback` has other colours than the result.
fn check_fallback(fallback: Option<&FrameProperties>, result: &FrameProperties) -> Result<()> {
    if fallback.is_some_and(|fallback| fallback.colour != result.colour) {
        return Err(Error::invalid_argument(
            NAME,
            "fallback",
            "it states different colours than the result",
        ));
    }
    Ok(())
}

fn progressive(properties: &FrameProperties) -> FrameProperties {
    let mut properties = properties.clone();
    properties.field_order = FieldOrder::Progressive;
    properties
}

impl Filter for FieldMatch {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        for input in 0..=self.output_input {
            for offset in -1..=1 {
                requests.frame_clamped(input, n, offset);
            }
        }
        if let Some(fallback) = self.fallback_input {
            requests.frame(fallback, n);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let near = |input| {
            let get = |offset| inputs.get_clamped(input, n, offset);
            around(get, |frame: &&Frame| frame.properties())
        };
        let examined = near(0)?;
        let from = near(self.output_input)?;
        let properties = progressive(from.current.properties());
        let Some(field) = self.field(n, examined.current.properties())? else {
            return Ok(from.current.with_properties(properties));
        };
        let fallback = match self.fallback_input {
            Some(input) => Some(inputs.get(input, n)?),
            None => None,
        };
        check_fallback(fallback.map(Frame::properties), &properties)?;
        let choice = match examined.current.shape().sample {
            SampleFormat::U8 => self.choose::<u8>(&examined, field)?,
            SampleFormat::F32 => self.choose::<f32>(&examined, field)?,
            _ => self.choose::<u16>(&examined, field)?,
        };
        if let Some(fallback) = fallback.filter(|_| choice.is_combed) {
            return Ok(fallback.with_properties(properties));
        }
        if choice.candidate == Candidate::C {
            return Ok(from.current.with_properties(properties));
        }
        let mut output = context.new_frame_like(from.current);
        *output.properties_mut() = properties;
        let candidate = choice.candidate;
        match self.output.sample {
            SampleFormat::U8 => self.weave::<u8>(&from, candidate, field, &mut output)?,
            SampleFormat::F32 => self.weave::<f32>(&from, candidate, field, &mut output)?,
            _ => self.weave::<u16>(&from, candidate, field, &mut output)?,
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for FieldMatch {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let near = |input| {
            let get = |offset| inputs.get_clamped(input, n, offset);
            around(get, |frame: &GpuFrame| frame.properties())
        };
        let examined = near(0)?;
        let from = near(self.output_input)?;
        let properties = progressive(from.current.properties());
        let Some(field) = self.field(n, examined.current.properties())? else {
            return Ok(GpuWork::same(&from.current, properties));
        };
        let fallback = match self.fallback_input {
            Some(input) => Some(inputs.get(input, n)?),
            None => None,
        };
        check_fallback(fallback.as_ref().map(GpuFrame::properties), &properties)?;
        let mut work = GpuWork::new(properties);
        let choice = self.plan_choice(&mut work, &examined, field);
        for plane in 0..self.output.plane_count() {
            let pass = GpuPass::new(&self.shaders.weave, &GpuWork::output(plane));
            let mut pass = from.read(pass, plane).read(&choice);
            if let Some(fallback) = &fallback {
                pass = pass.read(&fallback.plane(plane));
            }
            work.run(pass.number(field as f32));
        }
        Ok(work)
    }
}
