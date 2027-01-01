//! Applies the curve to the brightness, and the table to the colours.

use std::f32::consts::PI;
use std::sync::OnceLock;

use revontulet_api::Clip;
use revontulet_api::ClipInfo;
use revontulet_api::ColourPrimaries;
use revontulet_api::Filter;
use revontulet_api::Frame;
use revontulet_api::FrameProperties;
use revontulet_api::GpuFilter;
use revontulet_api::GpuInputs;
use revontulet_api::GpuPass;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::HdrMetadata;
use revontulet_api::Inputs;
use revontulet_api::RenderContext;
use revontulet_api::Requests;
use revontulet_api::Result;
use revontulet_api::TransferFunction;

use crate::hdr::curve;
use crate::hdr::curve::Curve;
use crate::hdr::detail;
use crate::hdr::detail::HdrDetail;
use crate::hdr::filter::HdrCurve;
use crate::hdr::filter::NAME;
use crate::hdr::gamut;
use crate::hdr::gamut::COLOURS;
use crate::hdr::gamut::HUES;
use crate::hdr::gamut::INTENSITIES;
use crate::hdr::gamut::Matrix;
use crate::hdr::gamut::Primaries;
use crate::hdr::light;

const GAMMA: f32 = light::GAMMA as f32;

struct Mapped {
    output: ClipInfo,
    /// Whether there is a curve for each frame, or one for all.
    curves: usize,
    /// [`HdrDetail::strength`], if the surroundings are the fourth input.
    strength: Option<f32>,
    from_ipt: Matrix,
    from_cones: Matrix,
    vectors: GpuShader,
    planes: [GpuShader; 3],
}

/// What [`Mapped`] makes of `clip`, with the clips of [`curve`] and [`gamut`].
pub(crate) fn mapped(
    clip: Clip,
    curves: Clip,
    table: Clip,
    detail: Option<&HdrDetail>,
) -> Result<Clip> {
    let plane = |plane: &str| {
        let text = format!("fn pixel(at: vec2<i32>) -> f32 {{ return source(at).{plane}; }}");
        GpuShader::new(text).vector_source("source")
    };
    let filter = Mapped {
        output: clip.info().clone(),
        curves: curves.info().frame_count,
        strength: detail.map(|detail| detail.strength),
        from_ipt: gamut::from_ipt(),
        from_cones: Primaries::Bt709.cones_to_light(),
        vectors: shader(detail),
        planes: ["x", "y", "z"].map(plane),
    };
    let mut inputs = vec![clip.clone(), curves, table];
    if let Some(detail) = detail {
        inputs.push(detail::surroundings(clip, detail)?);
    }
    Ok(Clip::from_filter(inputs, filter))
}

fn stated(properties: &FrameProperties) -> FrameProperties {
    let mut properties = properties.clone();
    properties.colour.transfer = TransferFunction::Bt709;
    properties.colour.primaries = ColourPrimaries::Bt709;
    // What they say about the brightness is not true any more.
    properties.hdr = HdrMetadata::default();
    properties
}

/// `matrix * vector` in WGSL, where matrices are written column by column.
fn matrix_text(matrix: &Matrix) -> String {
    let mut numbers = Vec::with_capacity(9);
    for column in 0..3 {
        for row in matrix {
            numbers.push(format!("{:?}", row[column] as f32));
        }
    }
    format!("mat3x3<f32>({})", numbers.join(", "))
}

/// The numbers of the curve of BT.1886: light is `scale * (sample + lift) ^ 2.4`.
fn screen() -> (f32, f32) {
    let lift = ((light::BLACK / light::WHITE) as f32).powf(1.0 / GAMMA);
    ((1.0 - lift).powf(GAMMA), lift / (1.0 - lift))
}

/// The intensity of a colour and its two differences, in PQ. The shader does the same.
fn ipt(samples: [f32; 3], curve: HdrCurve) -> [f32; 3] {
    let light = light::of_samples(samples, curve).map(f64::from);
    let cones = gamut::apply(to_cones(), light);
    gamut::apply(&gamut::TO_IPT, cones.map(light::to_pq)).map(|value| value as f32)
}

/// The first of them, which the curve works on.
pub(super) fn intensity(samples: [f32; 3], curve: HdrCurve) -> f32 {
    ipt(samples, curve)[0]
}

/// Worked out once, as it is needed for every sample.
fn to_cones() -> &'static Matrix {
    static MATRIX: OnceLock<Matrix> = OnceLock::new();
    MATRIX.get_or_init(|| Primaries::Bt2020.light_to_cones())
}

/// WGSL with `ipt(samples, curve)`, and with what [`light::text`] has.
pub(super) fn ipt_text() -> String {
    format!(
        "
{}
fn ipt(samples: vec3<f32>, curve: f32) -> vec3<f32> {{
    return {} * to_pq({} * light(samples, curve));
}}
",
        light::text(),
        matrix_text(&gamut::TO_IPT),
        matrix_text(to_cones()),
    )
}

fn shader(detail: Option<&HdrDetail>) -> GpuShader {
    let (darkest, brightest) = ends();
    let (scale, lift) = screen();
    let after = detail.map_or("curved(before)".to_owned(), |detail| {
        format!(
            "with_detail(before, surroundings(at), {:?})",
            detail.strength
        )
    });
    let text = format!(
        "
{}
{}
const FROM_IPT = {};
fn entry(at: vec3<i32>) -> vec3<f32> {{
    let place = vec2(at.y * {INTENSITIES} + at.x, at.z);
    return vec3(table_i(place), table_p(place), table_t(place));
}}
fn moved(ipt: vec3<f32>) -> vec3<f32> {{
    let hue = atan2(ipt.z, ipt.y) * {:?} + 0.5;
    let part = vec3((ipt.x - {darkest:?}) * {:?}, length(ipt.yz) * {:?}, hue);
    let steps = vec3<i32>({INTENSITIES} - 1, {COLOURS} - 1, {HUES} - 1);
    let place = clamp(part, vec3(0.0), vec3(1.0)) * vec3<f32>(steps);
    let low = min(vec3<i32>(place), steps - 1);
    let near = place - vec3<f32>(low);
    var rows: array<vec3<f32>, 4>;
    for (var n = 0; n < 4; n++) {{
        let first = low + vec3(0, n & 1, n >> 1);
        rows[n] = mix(entry(first), entry(first + vec3(1, 0, 0)), near.x);
    }}
    return mix(mix(rows[0], rows[1], near.y), mix(rows[2], rows[3], near.y), near.z);
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    var ipt = ipt(vec3(red(at), green(at), blue(at)), hdr_curve());
    let before = ipt.x;
    ipt.x = {after};
    let hull = ((vec2(before, ipt.x) - 6.0) * vec2(before, ipt.x) + 9.0) * vec2(before, ipt.x);
    ipt = vec3(ipt.x, ipt.yz * min(before / ipt.x, hull.y / hull.x));
    let shown = {} * from_pq(FROM_IPT * moved(ipt)) * {:?};
    let sample = pow(max(shown, vec3(0.0)) * {:?}, vec3({:?})) - {lift:?};
    return vec4(clamp(sample, vec3(0.0), vec3(1.0)), 0.0);
}}
",
        ipt_text(),
        curve::text(),
        matrix_text(&gamut::from_ipt()),
        0.5 / PI,
        1.0 / (brightest - darkest),
        1.0 / gamut::MOST_COLOUR as f32,
        matrix_text(&Primaries::Bt709.cones_to_light()),
        1.0 / light::WHITE as f32,
        1.0 / scale,
        1.0 / GAMMA,
    );
    let mut shader = GpuShader::new(text);
    for name in [
        "red", "green", "blue", "curve", "table_i", "table_p", "table_t",
    ] {
        shader = shader.source(name);
    }
    if detail.is_some() {
        shader = shader.source("surroundings");
    }
    shader.number("hdr_curve")
}

/// Black and white of ordinary video in PQ.
fn ends() -> (f32, f32) {
    let ends = [light::BLACK, light::WHITE].map(light::to_pq);
    (ends[0] as f32, ends[1] as f32)
}

/// The three planes of the table.
struct Table<'frame> {
    planes: [Vec<&'frame [f32]>; 3],
}

impl Table<'_> {
    /// Where a colour goes, with straight lines between the entries.
    fn moved(&self, [intensity, p, t]: [f32; 3]) -> [f32; 3] {
        let (darkest, brightest) = ends();
        let parts = [
            (intensity - darkest) / (brightest - darkest),
            p.hypot(t) / gamut::MOST_COLOUR as f32,
            t.atan2(p) * (0.5 / PI) + 0.5,
        ];
        let mut low = [0; 3];
        let mut near = [0.0; 3];
        for (n, steps) in [INTENSITIES, COLOURS, HUES].into_iter().enumerate() {
            let place = parts[n].clamp(0.0, 1.0) * (steps - 1) as f32;
            low[n] = (place as usize).min(steps - 2);
            near[n] = place - low[n] as f32;
        }
        let mut sums = [0.0; 3];
        for corner in 0..8 {
            let mut weight = 1.0;
            let mut at = low;
            for (n, at) in at.iter_mut().enumerate() {
                let is_further = (corner >> n) & 1 == 1;
                weight *= if is_further { near[n] } else { 1.0 - near[n] };
                *at += usize::from(is_further);
            }
            for (sum, rows) in sums.iter_mut().zip(&self.planes) {
                *sum += weight * rows[at[2]][at[1] * INTENSITIES + at[0]];
            }
        }
        sums
    }
}

impl Mapped {
    /// Makes a colour of an intensity with two differences, and the intensity afterwards.
    fn colour(&self, [before, p, t]: [f32; 3], after: f32, table: &Table<'_>) -> [f32; 3] {
        let hull = |x: f32| ((x - 6.0) * x + 9.0) * x;
        // Colours do not grow with the brightness, and fade where there is less room for them.
        let gain = (before / after).min(hull(after) / hull(before));
        let moved = table.moved([after, p * gain, t * gain]);
        let cones = gamut::apply(&self.from_ipt, moved.map(f64::from));
        let shown = gamut::apply(&self.from_cones, cones.map(light::from_pq));
        let (scale, lift) = screen();
        shown.map(|light| {
            let light = (light / light::WHITE).max(0.0) as f32;
            ((light / scale).powf(1.0 / GAMMA) - lift).clamp(0.0, 1.0)
        })
    }
}

impl Filter for Mapped {
    fn name(&self) -> &'static str {
        NAME
    }

    fn output(&self) -> &ClipInfo {
        &self.output
    }

    fn request(&self, n: usize, requests: &mut Requests) {
        requests.frame(0, n);
        requests.frame(1, n.min(self.curves - 1));
        requests.frame(2, 0);
        if self.strength.is_some() {
            requests.frame(3, n);
        }
    }

    fn render(&self, n: usize, inputs: &Inputs, context: &RenderContext<'_>) -> Result<Frame> {
        let input = inputs.get(0, n)?;
        let hdr_curve = HdrCurve::of(input.properties())?;
        let mut rows = inputs.get(1, n.min(self.curves - 1))?.rows::<f32>(0)?;
        let curve = Curve(rows.nth(hdr_curve.row()).expect("there are two rows"));
        let entries = inputs.get(2, 0)?;
        let plane = |plane| Ok(entries.rows::<f32>(plane)?.collect());
        let table = Table {
            planes: [plane(0)?, plane(1)?, plane(2)?],
        };
        let mut surroundings = match self.strength {
            Some(_) => Some(inputs.get(3, n)?.rows::<f32>(0)?),
            None => None,
        };
        let mut output = context.new_frame_like(input);
        *output.properties_mut() = stated(input.properties());
        let (red, green, blue) = (input.rows::<f32>(0)?, input.rows(1)?, input.rows(2)?);
        let mut made = vec![[0.0; 3]; self.output.width];
        for (y, (red, (green, blue))) in red.zip(green.zip(blue)).enumerate() {
            let around = surroundings.as_mut().and_then(Iterator::next);
            let samples = red.iter().zip(green.iter().zip(blue));
            for (x, (made, (red, (green, blue)))) in made.iter_mut().zip(samples).enumerate() {
                let ipt = ipt([*red, *green, *blue], hdr_curve);
                let after = match (around, self.strength) {
                    (Some(around), Some(strength)) => {
                        curve.with_detail(ipt[0], around[x], strength)
                    }
                    _ => curve.at(ipt[0]),
                };
                *made = self.colour(ipt, after, &table);
            }
            for plane in 0..3 {
                let mut rows = output.rows_mut::<f32>(plane)?;
                let row = rows.nth(y).expect("both frames have the same size");
                for (to, made) in row.iter_mut().zip(&made) {
                    *to = made[plane];
                }
            }
        }
        Ok(output.finish())
    }

    fn gpu(&self) -> Option<&dyn GpuFilter> {
        Some(self)
    }
}

impl GpuFilter for Mapped {
    fn plan(&self, n: usize, inputs: &GpuInputs<'_>) -> Result<GpuWork> {
        let input = inputs.get(0, n)?;
        let curve = HdrCurve::of(input.properties())?;
        let curves = inputs.get(1, n.min(self.curves - 1))?;
        let table = inputs.get(2, 0)?;
        let mut work = GpuWork::new(stated(input.properties()));
        let all = work.vector_scratch(self.output.width, self.output.height);
        let mut pass = GpuPass::new(&self.vectors, &all);
        for plane in 0..3 {
            pass = pass.read(&input.plane(plane));
        }
        pass = pass.read(&curves.plane(0));
        for plane in 0..3 {
            pass = pass.read(&table.plane(plane));
        }
        if self.strength.is_some() {
            pass = pass.read(&inputs.get(3, n)?.plane(0));
        }
        work.run(pass.number(curve.number()));
        for (plane, shader) in self.planes.iter().enumerate() {
            work.run(GpuPass::new(shader, &GpuWork::output(plane)).read(&all));
        }
        Ok(work)
    }
}
