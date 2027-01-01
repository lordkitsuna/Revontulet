//! The curves of HDR video. Light is counted in 10000 candela per square metre, the most that PQ
//! has.

use crate::hdr::filter::HdrCurve;

/// White of ordinary video (ITU-R BT.2408).
pub(crate) const WHITE: f64 = 203.0 / 10_000.0;
/// Black of ordinary video on a screen with a contrast of 1000 to 1.
pub(crate) const BLACK: f64 = WHITE / 1000.0;

/// The curve of screens for ordinary video (ITU-R BT.1886).
pub(crate) const GAMMA: f64 = 2.4;

/// How much red, green and blue of BT.2020 add to the brightness.
pub(crate) const WEIGHTS: [f32; 3] = [0.2627, 0.678, 0.0593];

// The curve of PQ (SMPTE ST 2084).
const INNER: f64 = 2610.0 / 16_384.0;
const OUTER: f64 = 2523.0 / 32.0;
const PQ_1: f64 = 3424.0 / 4096.0;
const PQ_2: f64 = 2413.0 / 128.0;
const PQ_3: f64 = 2392.0 / 128.0;

// The curve of HLG (ITU-R BT.2100).
const HLG_A: f32 = 0.178_832_77;
const HLG_B: f32 = 0.284_668_92;
const HLG_C: f32 = 0.559_910_7;
/// The peak of the screen that HLG is shown on, and the power that belongs to it less 1.
const HLG_PEAK: f32 = 0.1;
const HLG_POWER: f32 = 0.2;
/// What is added to black, and taken off everything else, so that black is as bright as [`BLACK`].
/// It is `sqrt(3 * (black / peak) ^ (1 / 1.2))`.
const HLG_LIFT: f32 = 0.050_120_72;

/// The sample of PQ for some light.
pub(crate) fn to_pq(light: f64) -> f64 {
    let power = light.max(0.0).powf(INNER);
    ((PQ_1 + PQ_2 * power) / (1.0 + PQ_3 * power)).powf(OUTER)
}

/// The light of a sample in PQ.
pub(crate) fn from_pq(sample: f64) -> f64 {
    let power = sample.clamp(0.0, 1.0).powf(1.0 / OUTER);
    ((power - PQ_1).max(0.0) / (PQ_2 - PQ_3 * power)).powf(1.0 / INNER)
}

/// The brightness of a colour.
pub(crate) fn brightness(rgb: [f32; 3]) -> f32 {
    rgb[0] * WEIGHTS[0] + rgb[1] * WEIGHTS[1] + rgb[2] * WEIGHTS[2]
}

/// The light of three samples, as the shaders' `light` does it.
pub(crate) fn of_samples(samples: [f32; 3], curve: HdrCurve) -> [f32; 3] {
    match curve {
        HdrCurve::Pq => samples.map(|sample| from_pq(f64::from(sample)) as f32),
        HdrCurve::Hlg => {
            let scene = samples.map(|sample| {
                let sample = HLG_LIFT + (1.0 - HLG_LIFT) * sample.clamp(0.0, 1.0);
                if sample <= 0.5 {
                    sample * sample / 3.0
                } else {
                    (((sample - HLG_C) / HLG_A).exp() + HLG_B) / 12.0
                }
            });
            let gain = HLG_PEAK * brightness(scene).powf(HLG_POWER);
            scene.map(|light| light * gain)
        }
    }
}

/// WGSL with `to_pq(light)`, `from_pq(sample)` and `light(samples, curve)`, where the curve is
/// [`HdrCurve::number`].
pub(crate) fn text() -> String {
    let (inner, outer) = (INNER as f32, OUTER as f32);
    let (one, two, three) = (PQ_1 as f32, PQ_2 as f32, PQ_3 as f32);
    let [red, green, blue] = WEIGHTS;
    format!(
        "
const WEIGHTS = vec3<f32>({red:?}, {green:?}, {blue:?});
fn to_pq(light: vec3<f32>) -> vec3<f32> {{
    let power = pow(max(light, vec3(0.0)), vec3({inner:?}));
    return pow(({one:?} + {two:?} * power) / (1.0 + {three:?} * power), vec3({outer:?}));
}}
fn from_pq(sample: vec3<f32>) -> vec3<f32> {{
    let power = pow(clamp(sample, vec3(0.0), vec3(1.0)), vec3({:?}));
    let base = max(power - {one:?}, vec3(0.0)) / ({two:?} - {three:?} * power);
    return pow(base, vec3({:?}));
}}
fn light(samples: vec3<f32>, curve: f32) -> vec3<f32> {{
    if curve == 0.0 {{ return from_pq(samples); }}
    let held = {HLG_LIFT:?} + {:?} * clamp(samples, vec3(0.0), vec3(1.0));
    let bright = (exp((held - {HLG_C:?}) / {HLG_A:?}) + {HLG_B:?}) / 12.0;
    let scene = select(bright, held * held / 3.0, held <= vec3(0.5));
    return scene * {HLG_PEAK:?} * pow(dot(scene, WEIGHTS), {HLG_POWER:?});
}}
",
        1.0 / outer,
        1.0 / inner,
        1.0 - HLG_LIFT,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pq_has_its_published_values() {
        for (light, sample) in [(0.01, 0.508_078), (WHITE, 0.580_689), (0.1, 0.751_827)] {
            assert!((to_pq(light) - sample).abs() < 1e-5, "{light}");
            assert!((from_pq(sample) - light).abs() < 1e-6, "{sample}");
        }
        assert!((to_pq(1.0) - 1.0).abs() < 1e-9, "the end stays");
    }

    #[test]
    fn hlg_is_as_bt_2100_says() {
        // 75 % is the white of ordinary video, or 0.0203. The lift for a black that is not dark
        // makes it 0.7625, which is 0.28247 of the scene's light, and 0.1 * 0.28247 ^ 1.2 here.
        let [red, ..] = of_samples([0.75; 3], HdrCurve::Hlg);
        assert!((red - 0.021_937).abs() < 2e-6, "{red}");
        let [red, ..] = of_samples([1.0; 3], HdrCurve::Hlg);
        assert!((red - HLG_PEAK).abs() < 1e-5, "{red}");
        let [red, ..] = of_samples([0.0; 3], HdrCurve::Hlg);
        assert!((f64::from(red) - BLACK).abs() < 1e-8, "{red}");
    }
}
