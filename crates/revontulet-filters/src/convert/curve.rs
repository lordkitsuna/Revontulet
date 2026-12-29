//! The curves between stored values and light.

use revontulet_api::TransferFunction;

/// A transfer function that can be computed (ITU-T H.273, table 3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Curve {
    Linear,
    Power(f32),
    /// A power with a straight line near black.
    Sloped {
        exponent: f32,
        /// Added to the power's result, and taken off again.
        offset: f32,
        /// Where the line ends, as light.
        end: f32,
        slope: f32,
    },
    Pq,
    Hlg,
}

pub(crate) const PQ_M1: f32 = 2610.0 / 16_384.0;
pub(crate) const PQ_M2: f32 = 2523.0 / 32.0;
pub(crate) const PQ_C1: f32 = 3424.0 / 4096.0;
pub(crate) const PQ_C2: f32 = 2413.0 / 128.0;
pub(crate) const PQ_C3: f32 = 2392.0 / 128.0;

pub(crate) const HLG_A: f32 = 0.178_832_77;
pub(crate) const HLG_B: f32 = 0.284_668_92;
pub(crate) const HLG_C: f32 = 0.559_910_7;

impl Curve {
    /// `None` if the function is not supported.
    pub(crate) fn new(transfer: TransferFunction) -> Option<Self> {
        Some(match transfer {
            TransferFunction::Bt709
            | TransferFunction::Smpte170M
            | TransferFunction::Bt2020TenBit
            | TransferFunction::Bt2020TwelveBit
            | TransferFunction::Iec61966_2_4 => Self::Sloped {
                exponent: 0.45,
                offset: 0.099_296_83,
                end: 0.018_053_97,
                slope: 4.5,
            },
            TransferFunction::Srgb => Self::Sloped {
                exponent: 1.0 / 2.4,
                offset: 0.055,
                end: 0.003_130_8,
                slope: 12.92,
            },
            TransferFunction::Smpte240M => Self::Sloped {
                exponent: 0.45,
                offset: 0.1115,
                end: 0.0228,
                slope: 4.0,
            },
            TransferFunction::Gamma22 => Self::Power(2.2),
            TransferFunction::Gamma28 => Self::Power(2.8),
            TransferFunction::Linear => Self::Linear,
            TransferFunction::Pq => Self::Pq,
            TransferFunction::Hlg => Self::Hlg,
            _ => return None,
        })
    }

    /// Whether 1 means a brightness that other curves cannot reach.
    pub(crate) fn is_hdr(self) -> bool {
        matches!(self, Self::Pq | Self::Hlg)
    }

    /// Light from a stored value. Below 0, the curve is mirrored.
    pub(crate) fn to_light(self, value: f32) -> f32 {
        let x = value.abs();
        let light = match self {
            Self::Linear => x,
            Self::Power(exponent) => x.powf(exponent),
            Self::Sloped {
                exponent,
                offset,
                end,
                slope,
            } => {
                if x < end * slope {
                    x / slope
                } else {
                    ((x + offset) / (1.0 + offset)).powf(1.0 / exponent)
                }
            }
            Self::Pq => {
                // The formula has no result for values well above 1.
                // What is not a number becomes 0 in the next step.
                let x = if x > 1.0 { 1.0 } else { x };
                let power = x.powf(1.0 / PQ_M2);
                let above = (power - PQ_C1).max(0.0);
                (above / (PQ_C2 - PQ_C3 * power)).powf(1.0 / PQ_M1)
            }
            Self::Hlg if x <= 0.5 => x * x / 3.0,
            Self::Hlg => (((x - HLG_C) / HLG_A).exp() + HLG_B) / 12.0,
        };
        light.copysign(value)
    }

    /// The stored value for an amount of light. Undoes `to_light`.
    pub(crate) fn to_value(self, light: f32) -> f32 {
        let x = light.abs();
        let value = match self {
            Self::Linear => x,
            Self::Power(exponent) => x.powf(1.0 / exponent),
            Self::Sloped {
                exponent,
                offset,
                end,
                slope,
            } => {
                if x < end {
                    x * slope
                } else {
                    (1.0 + offset) * x.powf(exponent) - offset
                }
            }
            Self::Pq => {
                let power = x.powf(PQ_M1);
                ((PQ_C1 + PQ_C2 * power) / (1.0 + PQ_C3 * power)).powf(PQ_M2)
            }
            Self::Hlg if x <= 1.0 / 12.0 => (3.0 * x).sqrt(),
            Self::Hlg => HLG_A * (12.0 * x - HLG_B).ln() + HLG_C,
        };
        value.copysign(light)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_and_their_inverses_agree() {
        for transfer in [
            TransferFunction::Bt709,
            TransferFunction::Srgb,
            TransferFunction::Smpte240M,
            TransferFunction::Gamma22,
            TransferFunction::Gamma28,
            TransferFunction::Linear,
            TransferFunction::Pq,
            TransferFunction::Hlg,
        ] {
            let curve = Curve::new(transfer).expect("the curve is supported");
            for step in -20_i8..=20 {
                let value = f32::from(step) / 20.0;
                let back = curve.to_value(curve.to_light(value));
                assert!(
                    (back - value).abs() < 1e-3,
                    "{transfer:?}: {value} becomes {back}"
                );
            }
        }
    }

    #[test]
    fn published_values() {
        for (transfer, value, light) in [
            // BT.2408: PQ 0.58 is 203 of 10,000 candela per square metre.
            (TransferFunction::Pq, 0.5807, 0.0203),
            // BT.2100: HLG 0.5 is a twelfth.
            (TransferFunction::Hlg, 0.5, 1.0 / 12.0),
            (TransferFunction::Hlg, 1.0, 1.0),
            // The sRGB value of 18% grey.
            (TransferFunction::Srgb, 0.4614, 0.18),
            (TransferFunction::Bt709, 0.4090, 0.18),
        ] {
            let curve = Curve::new(transfer).expect("the curve is supported");
            let found = curve.to_light(value);
            assert!(
                (found - light).abs() < light * 0.005,
                "{transfer:?} {value}: {found} is not {light}"
            );
        }
    }
}
