//! The curves to choose from. They turn the brightness in PQ into another.

use revontulet_api::Result;

use crate::hdr::filter;
use crate::hdr::light;
use crate::hdr::light::GAMMA;

/// How much the slope of the spline changes with what there is to squeeze, and its limits.
const SLOPE_TUNING: f64 = 1.5;
const SLOPE_LIMITS: [f64; 2] = [0.2, 1.2];

/// Which curve [`hdr_to_sdr`](crate::ColourExt::hdr_to_sdr) fits the brightness with.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum HdrToneCurve {
    /// Keeps the middle of each scene about as bright as it was, with its contrast, and bends
    /// towards both ends. This is the best for most videos. If the brightness is not measured, the
    /// middle is that of a usual scene.
    #[non_exhaustive]
    Spline {
        /// The contrast of the middle, from 0 to 1.5. With more, the ends are squeezed more. 0.5 is
        /// usual.
        contrast: f32,
    },
    /// Changes little up to a point, and squeezes what is brighter (ITU-R BT.2390). Black of PQ is
    /// lifted to that of the screen, which makes dark places a little brighter.
    #[non_exhaustive]
    Bt2390 {
        /// Where that point is, from 0.5 to 2. With more, it is darker. 1 is usual.
        knee_offset: f32,
    },
    /// Made for broadcasts of up to 1000 candela per square metre (method A of ITU-R BT.2446).
    /// Squeezes everything.
    Bt2446a,
    /// Keeps the middle of each scene, as `Spline` does, with a simpler curve (SMPTE ST 2094-10).
    St2094_10,
    /// A simple curve that squeezes light the more the brighter it is. Dark places get brighter, and
    /// much so with more contrast than usual.
    #[non_exhaustive]
    Reinhard {
        /// How bright the middle gets, from 0.01 to 0.99. 0.5 is usual.
        contrast: f32,
    },
    /// Changes next to nothing up to a point, and squeezes what is brighter.
    #[non_exhaustive]
    Mobius {
        /// That point, from 0.01 to 0.99, where 1 is white. 0.3 is usual.
        linear_until: f32,
    },
    /// The curve that John Hable made for a game. Looks like film, and is dark.
    Hable,
    /// Changes next to nothing up to a point, and bends what is brighter with a power.
    #[non_exhaustive]
    Gamma {
        /// That point, from 0.01 to 0.99, where 1 is white. 0.3 is usual.
        linear_until: f32,
    },
    /// Squeezes everything alike, as the eye sees it. Dark, unless there is little to squeeze.
    #[non_exhaustive]
    Linear {
        /// What to multiply by, from 0.01 to 10. 1 fits all in, and more cuts bright places off.
        exposure: f32,
    },
    /// Changes nothing, and cuts off what is brighter than white, whatever the peak is. Bright colours
    /// stay stronger than with the other curves.
    Clip,
}

impl HdrToneCurve {
    /// The curve that is made for each scene.
    #[must_use]
    pub const fn spline(contrast: f32) -> Self {
        Self::Spline { contrast }
    }

    /// The curve of ITU-R BT.2390.
    #[must_use]
    pub const fn bt2390(knee_offset: f32) -> Self {
        Self::Bt2390 { knee_offset }
    }

    /// Reinhard's curve.
    #[must_use]
    pub const fn reinhard(contrast: f32) -> Self {
        Self::Reinhard { contrast }
    }

    /// The Möbius curve that starts at `linear_until`.
    #[must_use]
    pub const fn mobius(linear_until: f32) -> Self {
        Self::Mobius { linear_until }
    }

    /// The power that starts at `linear_until`.
    #[must_use]
    pub const fn gamma(linear_until: f32) -> Self {
        Self::Gamma { linear_until }
    }

    /// The same for all, times `exposure`.
    #[must_use]
    pub const fn linear(exposure: f32) -> Self {
        Self::Linear { exposure }
    }

    pub(super) fn check(self) -> Result<()> {
        let (name, value, least, most) = match self {
            Self::Spline { contrast } => ("contrast", contrast, 0.0, 1.5),
            Self::Bt2390 { knee_offset } => ("knee_offset", knee_offset, 0.5, 2.0),
            Self::Reinhard { contrast } => ("contrast", contrast, 0.01, 0.99),
            Self::Mobius { linear_until } | Self::Gamma { linear_until } => {
                ("linear_until", linear_until, 0.01, 0.99)
            }
            Self::Linear { exposure } => ("exposure", exposure, 0.01, 10.0),
            Self::Bt2446a | Self::St2094_10 | Self::Hable | Self::Clip => return Ok(()),
        };
        if (least..=most).contains(&value) {
            return Ok(());
        }
        let reason = format!("it is {value}, but must be from {least} to {most}");
        Err(filter::invalid(name, reason))
    }
}

/// Black and the brightest of a video.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ends {
    pub(super) black: f64,
    pub(super) peak: f64,
}

impl Ends {
    fn range(self) -> f64 {
        self.peak - self.black
    }

    fn of_part(self, part: f64) -> f64 {
        self.black + self.range() * part
    }

    /// The light of a sample on a screen with these ends.
    fn shown(self, sample: f64) -> f64 {
        let [black, peak] = [self.black, self.peak].map(|light| light.powf(1.0 / GAMMA));
        ((peak - black) * sample + black).max(0.0).powf(GAMMA)
    }

    /// The sample that is shown with some light.
    fn sample(self, light: f64) -> f64 {
        let [black, peak] = [self.black, self.peak].map(|light| light.powf(1.0 / GAMMA));
        (light.max(0.0).powf(1.0 / GAMMA) - black) / (peak - black)
    }
}

/// What a curve is made for. All numbers are in PQ.
#[derive(Clone, Copy, Debug)]
pub(super) struct Task {
    pub(super) before: Ends,
    pub(super) after: Ends,
    /// The middle of the scene, and where it is to go.
    pub(super) middle: f64,
    pub(super) middle_after: f64,
}

/// Gives the brightness after a curve for one before.
type Shape = Box<dyn Fn(f64) -> f64>;

impl Task {
    /// The curve for this task, from PQ to PQ.
    pub(super) fn shape(&self, curve: HdrToneCurve) -> Shape {
        let Ends { black, peak } = self.after;
        let bent = match curve {
            HdrToneCurve::Spline { contrast } => self.spline(f64::from(contrast)),
            HdrToneCurve::Bt2390 { knee_offset } => self.bt2390(f64::from(knee_offset)),
            HdrToneCurve::Linear { exposure } => {
                let Self { before, after, .. } = *self;
                let exposure = f64::from(exposure);
                Box::new(move |x| after.of_part((x - before.black) / before.range() * exposure))
            }
            // The table of colours cuts it off.
            HdrToneCurve::Clip => return Box::new(|x| x),
            HdrToneCurve::Bt2446a => in_pq(self.in_light().bt2446a()),
            HdrToneCurve::St2094_10 => in_pq(self.in_light().st2094_10()),
            HdrToneCurve::Reinhard { contrast } => {
                in_pq(self.in_light().reinhard(f64::from(contrast)))
            }
            HdrToneCurve::Mobius { linear_until } => {
                in_pq(self.in_light().mobius(f64::from(linear_until)))
            }
            HdrToneCurve::Hable => in_pq(self.in_light().hable()),
            HdrToneCurve::Gamma { linear_until } => {
                in_pq(self.in_light().gamma(f64::from(linear_until)))
            }
        };
        Box::new(move |x| bent(x).clamp(black, peak))
    }

    /// Two curves that meet with the same slope in the middle.
    fn spline(&self, contrast: f64) -> Shape {
        let Self {
            before,
            after,
            middle,
            middle_after,
        } = *self;
        // Closer to 1 the less there is to squeeze.
        let [least, most] = SLOPE_LIMITS;
        let squeezed = (SLOPE_TUNING * (before.peak / after.peak - 1.0)).clamp(least, most);
        let slope = (middle_after - after.black) / (middle - before.black);
        let slope = slope.powf((1.0 - contrast) * squeezed);

        // Below, a parabola through black. Above, a cubic curve that is straight at the peak.
        let (from, to) = (before.black - middle, after.black - middle_after);
        let below = (to - slope * from) / (from * from);
        let (from, to) = (before.peak - middle, after.peak - middle_after);
        let over = (slope * from - to) / (2.0 * from * from);
        Box::new(move |x| {
            let x = x - middle;
            let bent = if x > 0.0 {
                (over / from * x - 3.0 * over) * x
            } else {
                below * x
            };
            (bent + slope) * x + middle_after
        })
    }

    fn bt2390(&self, knee_offset: f64) -> Shape {
        let Self { before, after, .. } = *self;
        let part = move |x: f64| (x - before.black) / before.range();
        let (black, peak) = (part(after.black), part(after.peak));
        let knee = (1.0 + knee_offset) * peak - knee_offset;
        let power = if black > 0.0 {
            (1.0 / black).min(4.0)
        } else {
            4.0
        };
        let gain = if peak < 1.0 {
            1.0 / (1.0 + black / peak * (1.0 - peak).powf(power))
        } else {
            1.0
        };
        Box::new(move |x| {
            let mut x = part(x).max(0.0);
            if x >= knee && knee < 1.0 {
                let along = (x - knee) / (1.0 - knee);
                let (square, cube) = (along * along, along * along * along);
                x = (2.0 * cube - 3.0 * square + 1.0) * knee
                    + (cube - 2.0 * square + along) * (1.0 - knee)
                    + (3.0 * square - 2.0 * cube) * peak;
            }
            if x < 1.0 {
                x += black * (1.0 - x).powf(power);
                x = gain * (x - black) + black;
            }
            before.of_part(x)
        })
    }

    /// The same task in light, where 1 is 10000 candela per square metre.
    fn in_light(&self) -> Self {
        let ends = |ends: Ends| Ends {
            black: light::from_pq(ends.black),
            peak: light::from_pq(ends.peak),
        };
        Self {
            before: ends(self.before),
            after: ends(self.after),
            middle: light::from_pq(self.middle),
            middle_after: light::from_pq(self.middle_after),
        }
    }

    /// Light from black on, where 1 is the white of the screen.
    fn part(&self) -> impl Fn(f64) -> f64 + use<> {
        let (black, range) = (self.before.black, self.after.range());
        move |light| ((light - black) / range).max(0.0)
    }

    // From here on, the curves go from light to light.

    fn reinhard(&self, contrast: f64) -> Shape {
        let (after, part) = (self.after, self.part());
        let peak = part(self.before.peak);
        let offset = (1.0 - contrast) / contrast;
        let scale = (peak + offset) / peak;
        Box::new(move |light| {
            let x = part(light);
            after.of_part(scale * x / (x + offset))
        })
    }

    fn mobius(&self, knee: f64) -> Shape {
        let (after, part) = (self.after, self.part());
        let peak = part(self.before.peak);
        // `scale * (x + a) / (x + b)`, which meets the line with its slope.
        let a = -knee * knee * (peak - 1.0) / (knee * knee - 2.0 * knee + peak);
        let b = (knee * knee - 2.0 * knee * peak + peak) / (peak - 1.0).max(1e-6);
        let scale = (b + knee).powi(2) / (b - a);
        Box::new(move |light| {
            let x = part(light);
            let bent = if x <= knee {
                x
            } else {
                scale * (x + a) / (x + b)
            };
            after.of_part(bent)
        })
    }

    fn hable(&self) -> Shape {
        let Self { before, after, .. } = *self;
        let bright = Ends {
            black: 0.0,
            peak: before.peak / after.peak,
        };
        let white = Ends {
            black: 0.0,
            peak: 1.0,
        };
        let scale = 1.0 / hable(bright.peak);
        Box::new(move |light| {
            let light = bright.shown(before.sample(light));
            after.shown(white.sample(scale * hable(light)))
        })
    }

    fn gamma(&self, knee: f64) -> Shape {
        let (after, part) = (self.after, self.part());
        let peak = part(self.before.peak);
        let power = knee.ln() / (knee / peak).ln();
        Box::new(move |light| {
            let x = part(light);
            after.of_part(if x > knee { (x / peak).powf(power) } else { x })
        })
    }

    /// The numbers are those of the report.
    fn bt2446a(&self) -> Shape {
        let Self { before, after, .. } = *self;
        let [bright, white] = [before, after].map(|ends| 1.0 + 32.0 * ends.peak.powf(1.0 / GAMMA));
        Box::new(move |light| {
            let part = ((light - before.black) / before.range()).max(0.0);
            let x = (1.0 + (bright - 1.0) * part.powf(1.0 / GAMMA)).ln() / bright.ln();
            let x = if x <= 0.7399 {
                1.077 * x
            } else if x < 0.9909 {
                (-1.151 * x + 2.7811) * x - 0.6302
            } else {
                0.5 * x + 0.5
            };
            after.shown((white.powf(x) - 1.0) / (white - 1.0))
        })
    }

    /// `(a + b x) / (1 + c x)` through black, the middle and the peak.
    fn st2094_10(&self) -> Shape {
        let (x1, x2, x3) = (self.before.black, self.middle, self.before.peak);
        let (y1, y2, y3) = (self.after.black, self.middle_after, self.after.peak);
        let all = x3 * y3 * (x1 - x2) + x2 * y2 * (x3 - x1) + x1 * y1 * (x2 - x3);
        let a = x2 * x3 * (y2 - y3) * y1 + x1 * x3 * (y3 - y1) * y2 + x1 * x2 * (y1 - y2) * y3;
        let b = (x3 * y3 - x2 * y2) * y1 + (x1 * y1 - x3 * y3) * y2 + (x2 * y2 - x1 * y1) * y3;
        let c = (x3 - x2) * y1 + (x1 - x3) * y2 + (x2 - x1) * y3;
        Box::new(move |x| (a + b * x) / (all + c * x))
    }
}

/// Lets a curve from light to light work in PQ.
fn in_pq(bent: Shape) -> Shape {
    Box::new(move |x| light::to_pq(bent(light::from_pq(x))))
}

/// Hable's curve with the numbers that he published.
fn hable(x: f64) -> f64 {
    (x * (0.15 * x + 0.05) + 0.004) / (x * (0.15 * x + 0.5) + 0.06) - 0.02 / 0.3
}
