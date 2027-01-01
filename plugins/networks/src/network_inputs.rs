//! `NetworkInputs`: what a network gets, for those that take more than a frame.

use std::fmt;

use revontulet_api::Clip;

use crate::feed::Fed;
use crate::feed::Feed;

/// What fills the planes that a network gets, one after the other, for
/// [`NetworkModel::run`](crate::NetworkModel::run).
///
/// The closures get the number of the frame to make.
///
/// ```no_run
/// use revontulet_networks::NetworkInputs;
/// use revontulet_networks::NetworkModel;
///
/// # fn between(clip: &revontulet_api::Clip) -> revontulet_api::Result<()> {
/// // A network that takes two frames in a row and the strength of noise.
/// let model = NetworkModel::open("two_frames.onnx")?;
/// let inputs = NetworkInputs::new()
///     .frames(clip, |n| n)
///     .frames(clip, |n| n + 1)
///     .number(|_| 0.1);
/// let made = model.run(inputs, clip.info().frame_count)?;
/// # Ok(())
/// # }
/// ```
#[derive(Default)]
pub struct NetworkInputs {
    /// `None` until there is a clip.
    feed: Option<Feed>,
    /// What comes before the first clip.
    before: Vec<Fed>,
}

/// A plane that only depends on the size of the picture. The picture is that of the network, which
/// can be a little larger than the frame: what is beyond the right and lower edges repeats the
/// frame's last samples.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum NetworkPlane {
    /// How far to the right each sample is, from -1 for the first column to 1 for the last.
    Across,
    /// How far down each sample is, from -1 for the first row to 1 for the last.
    Down,
    /// By how much [`Across`](Self::Across) grows from one sample to the next.
    StepAcross,
    /// By how much [`Down`](Self::Down) grows from one sample to the next.
    StepDown,
}

impl NetworkInputs {
    /// No planes.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// All planes of a frame of `clip`: red, green and blue, or one of a grey clip. `number` says
    /// which frame. For numbers after its end that is the last one.
    #[must_use]
    pub fn frames(
        mut self,
        clip: &Clip,
        number: impl Fn(usize) -> usize + Send + Sync + 'static,
    ) -> Self {
        let last = clip.info().frame_count.saturating_sub(1);
        let feed = self.feed.get_or_insert_with(|| {
            let mut feed = Feed::new(clip.info().clone());
            feed.planes.append(&mut self.before);
            feed
        });
        feed.add_frames(clip.clone(), move |n| number(n).min(last));
        self
    }

    /// A plane that is the same number everywhere.
    #[must_use]
    pub fn number(self, number: impl Fn(usize) -> f32 + Send + Sync + 'static) -> Self {
        self.with(Fed::Number(Box::new(number)))
    }

    /// A plane that only depends on the size.
    #[must_use]
    pub fn plane(self, plane: NetworkPlane) -> Self {
        self.with(Fed::Place(plane))
    }

    fn with(mut self, fed: Fed) -> Self {
        match &mut self.feed {
            Some(feed) => feed.planes.push(fed),
            None => self.before.push(fed),
        }
        self
    }

    /// `None` if there is no clip.
    pub(crate) fn into_feed(self) -> Option<Feed> {
        self.feed
    }
}

impl NetworkPlane {
    /// The value at `x`, `y` in a picture of this size.
    pub(crate) fn at(self, [x, y]: [usize; 2], size: [usize; 2]) -> f32 {
        let [across, down] = size.map(step);
        match self {
            Self::Across => x as f32 * across - 1.0,
            Self::Down => y as f32 * down - 1.0,
            Self::StepAcross => across,
            Self::StepDown => down,
        }
    }

    /// The same in a shader, where `p` is the place.
    pub(crate) fn text(self, size: [usize; 2]) -> String {
        let [across, down] = size.map(step);
        match self {
            Self::Across => format!("f32(p.x) * {across:e} - 1.0"),
            Self::Down => format!("f32(p.y) * {down:e} - 1.0"),
            Self::StepAcross => format!("{across:e}"),
            Self::StepDown => format!("{down:e}"),
        }
    }
}

/// From -1 to 1 are `side - 1` of these.
fn step(side: usize) -> f32 {
    2.0 / side.saturating_sub(1).max(1) as f32
}

impl fmt::Debug for NetworkInputs {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let planes = match &self.feed {
            Some(feed) => feed.planes.len(),
            None => self.before.len(),
        };
        let mut shown = formatter.debug_struct("NetworkInputs");
        shown.field("planes", &planes);
        shown.finish_non_exhaustive()
    }
}
