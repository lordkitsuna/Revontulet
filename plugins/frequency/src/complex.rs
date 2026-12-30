//! Complex numbers, many at once.

/// How many blocks the CPU transforms at once.
pub(crate) const LANES: usize = 8;

/// A complex number for each lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Complex {
    pub real: [f32; LANES],
    pub imaginary: [f32; LANES],
}

/// One complex factor for all lanes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Factor {
    pub real: f32,
    pub imaginary: f32,
}

impl Complex {
    pub(crate) const ZERO: Self = Self {
        real: [0.0; LANES],
        imaginary: [0.0; LANES],
    };

    #[inline]
    pub(crate) fn plus(mut self, other: &Self) -> Self {
        for lane in 0..LANES {
            self.real[lane] += other.real[lane];
            self.imaginary[lane] += other.imaginary[lane];
        }
        self
    }

    #[inline]
    pub(crate) fn minus(mut self, other: &Self) -> Self {
        for lane in 0..LANES {
            self.real[lane] -= other.real[lane];
            self.imaginary[lane] -= other.imaginary[lane];
        }
        self
    }

    #[inline]
    pub(crate) fn times(&self, factor: Factor) -> Self {
        let mut product = Self::ZERO;
        for lane in 0..LANES {
            let (real, imaginary) = (self.real[lane], self.imaginary[lane]);
            product.real[lane] = real * factor.real - imaginary * factor.imaginary;
            product.imaginary[lane] = real * factor.imaginary + imaginary * factor.real;
        }
        product
    }

    /// Times i.
    #[inline]
    pub(crate) fn turned(&self) -> Self {
        Self {
            real: self.imaginary.map(|part| -part),
            imaginary: self.real,
        }
    }
}

impl Factor {
    /// The number `1` turned by this share of a circle.
    pub(crate) fn turn(share: f64) -> Self {
        let (sine, cosine) = (share * std::f64::consts::TAU).sin_cos();
        Self {
            real: cosine as f32,
            imaginary: sine as f32,
        }
    }

    pub(crate) fn times(self, other: Self) -> Self {
        Self {
            real: self.real * other.real - self.imaginary * other.imaginary,
            imaginary: self.real * other.imaginary + self.imaginary * other.real,
        }
    }

    pub(crate) fn conjugate(self) -> Self {
        Self {
            imaginary: -self.imaginary,
            ..self
        }
    }
}
