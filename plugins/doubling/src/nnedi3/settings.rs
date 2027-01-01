//! The settings of nnedi3.

/// How [`nnedi3`](crate::DoublingExt::nnedi3) fills in rows.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct Nnedi3Settings {
    /// How much of the picture around a sample the network looks at. 32 by 4 by default.
    pub window: Nnedi3Window,
    /// How many neurons the network has. More are slower and a little better. 32 by default.
    pub neurons: Nnedi3Neurons,
    /// Takes the mean of two networks that learned from different pictures. It costs twice
    /// the time, and is advised to double the height. Off by default.
    pub both_networks: bool,
    /// What the network was trained for. [`Nnedi3TrainedFor::AbsoluteError`] by default.
    pub trained_for: Nnedi3TrainedFor,
    /// Where to use the network at all. [`Nnedi3Prescreen::Level0`] by default.
    pub prescreen: Nnedi3Prescreen,
}

/// The samples around a missing one that a network looks at, in columns by rows. Every
/// second row is missing, so these reach twice as far up and down as it seems.
///
/// Small ones, `W8H6` or `W8H4`, are advised to double the height. More rows give sharper
/// results.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Nnedi3Window {
    /// 8 by 6 samples.
    W8H6,
    /// 16 by 6 samples.
    W16H6,
    /// 32 by 6 samples.
    W32H6,
    /// 48 by 6 samples.
    W48H6,
    /// 8 by 4 samples.
    W8H4,
    /// 16 by 4 samples.
    W16H4,
    /// 32 by 4 samples.
    #[default]
    W32H4,
}

/// How many neurons a network has, for the guesses and for their weights each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Nnedi3Neurons {
    /// 16 of each kind.
    N16,
    /// 32 of each kind.
    #[default]
    N32,
    /// 64 of each kind.
    N64,
    /// 128 of each kind.
    N128,
    /// 256 of each kind.
    N256,
}

/// What a network's training made as small as it could.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Nnedi3TrainedFor {
    /// The mean difference to the true picture.
    #[default]
    AbsoluteError,
    /// The mean of its square, which avoids large mistakes more than small ones.
    SquaredError,
}

/// Which samples the network makes. The others are a cubic guess from two rows above and two
/// below. That is fast, and good enough away from edges.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum Nnedi3Prescreen {
    /// All of them. Slow.
    Off,
    /// The older prescreener. It uses the network more often than the newer ones.
    Older,
    /// The newer prescreener where it uses the network least often. The fastest.
    #[default]
    Level0,
    /// It uses the network more often.
    Level1,
    /// It uses the network most often of these three.
    Level2,
}
