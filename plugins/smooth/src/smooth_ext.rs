//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::Result;

use crate::ClenseFrames;
use crate::DegrainMedianSettings;
use crate::DotCrawlSettings;
use crate::LimitChangeSettings;
use crate::TemporalRepairMode;
use crate::TemporalSmoothSettings;
use crate::average_frames;
use crate::bilateral;
use crate::clense;
use crate::degrain_median;
use crate::dot_crawl;
use crate::flux_smooth;
use crate::interquartile_mean;
use crate::limit_change;
use crate::median;
use crate::remove_grain;
use crate::repair;
use crate::sealed::Sealed;
use crate::smart_median;
use crate::temporal_median;
use crate::temporal_repair;
use crate::temporal_smooth;
use crate::vertical_cleaner;

/// Adds the smoothing filters to [`Clip`].
///
/// - `modes` are the numbers known from the filters' originals, one for each
///   plane. Planes without one take the last. 0 leaves a plane as it is.
/// - Thresholds, and `range` of `bilateral`, are in steps of 8-bit video,
///   whatever the sample format.
/// - Filters over time use the current frame in place of one that does not
///   exist or states other colours. They know nothing of scene changes.
/// - Filters that would mix the rows of a frame known to be interlaced refuse
///   it when rendering. `remove_grain` accepts it if every plane has one of the
///   modes 0 and 13 to 16, which are made for fields.
pub trait SmoothExt: Sealed + Sized {
    /// Holds each sample to what the eight around it allow. The outermost rows
    /// and columns stay as they are.
    ///
    /// | Mode | Result |
    /// |---|---|
    /// | 1 | held between the least and the greatest neighbour |
    /// | 2, 3, 4 | the same with the second, third and fourth of each |
    /// | 5 | held between two opposite neighbours, those that change it least |
    /// | 6, 7, 8 | the same, but prefers opposite neighbours that are alike, more with each mode |
    /// | 9 | held between the two opposite neighbours most alike |
    /// | 10 | the neighbour nearest in value |
    /// | 11, 12 | a blur with weights 1 2 1 |
    /// | 13, 14 | fills in even or odd rows, counted from 0, from those around, along edges |
    /// | 15, 16 | the same, smoother |
    /// | 17 | held to the range that all four pairs of opposite neighbours share, or to the gap if they share none |
    /// | 18 | held between the two opposite neighbours whose further one is nearest |
    /// | 19 | the mean of the neighbours |
    /// | 20 | the mean of all nine |
    /// | 21, 22 | held between the means of opposite neighbours, 22 rounding both up |
    /// | 23, 24 | removes small edges and halos, 24 more carefully |
    ///
    /// # Errors
    /// If a mode does not exist, or there are none or more than planes.
    fn remove_grain(self, modes: &[u8]) -> Result<Clip>;

    /// Limits how far this clip may differ from `reference`, to undo damage
    /// done by a filter: give the filtered clip here and the original as
    /// `reference`. The outermost rows and columns stay as they are.
    ///
    /// | Mode | Result |
    /// |---|---|
    /// | 1 to 4 | held like `remove_grain` does, to the nine samples of the reference |
    /// | 5 to 9 | held like `remove_grain` does, with the middle one part of each pair |
    /// | 10 | the nearest of the nine |
    /// | 11 | the same as 1 |
    /// | 12 to 18 | held to the range that modes 2, 3, 4, 5, 6, 17 and 18 of `remove_grain` find in the reference, and its middle sample |
    /// | 19, 20 | as far from the reference as its nearest or second nearest neighbour is |
    /// | 21 | the same with the pair of opposite neighbours that allows least |
    /// | 22 to 24 | like 19 to 21, with this clip and the middle of the reference exchanged |
    ///
    /// # Errors
    /// If a mode does not exist, there are none or more than planes, or the clips
    /// differ in format, size or length. Also, when rendering, if they state different
    /// colours or one is interlaced.
    fn repair(self, reference: Clip, modes: &[u8]) -> Result<Clip>;

    /// Removes thin horizontal lines and rests of combing: mode 1 is the median
    /// of each sample and the ones above and below. Mode 2 is more careful and
    /// looks at two on each side.
    ///
    /// # Errors
    /// If a mode does not exist, or there are none or more than planes.
    fn vertical_cleaner(self, modes: &[u8]) -> Result<Clip>;

    /// Holds each sample to a range that two other frames give, against spots
    /// that last one frame. [`ClenseFrames`] says which.
    ///
    /// # Errors
    /// None at present.
    fn clense(self, frames: ClenseFrames) -> Result<Clip>;

    /// Smooths samples that are above those of the frames before and after, or
    /// below both: it takes the mean with those of the two that differ by no
    /// more than `temporal`. With `spatial`, neighbours in the same frame that
    /// differ by no more than that are part of the mean, and the outermost rows
    /// and columns stay as they are. 7 is a good start for both.
    ///
    /// # Errors
    /// If a threshold is not from 0 to 255.
    fn flux_smooth(self, temporal: f32, spatial: Option<f32>) -> Result<Clip>;

    /// The median of each sample over up to `radius` frames before and after,
    /// from 1 to 6.
    ///
    /// # Errors
    /// If `radius` is something else.
    fn temporal_median(self, radius: usize) -> Result<Clip>;

    /// The mean over time of samples that stay alike. It stops at the first
    /// frame that differs too much.
    ///
    /// # Errors
    /// If a setting is out of its range.
    fn temporal_smooth(self, settings: &TemporalSmoothSettings) -> Result<Clip>;

    /// Like [`temporal_smooth`](Self::temporal_smooth), but `guide` tells which
    /// samples stay alike. With a clip that had its noise removed by other means,
    /// noise does not stop the mean, and things that move still do.
    ///
    /// # Errors
    /// If a setting is out of its range, or `guide` has another format, size or
    /// length. Also, when rendering, if it states other colours.
    fn temporal_smooth_guided(self, guide: Clip, settings: &TemporalSmoothSettings)
    -> Result<Clip>;

    /// The mean over several frames. `weights` go from the earliest to the
    /// latest, with the current frame in the middle, and need not add up to 1.
    ///
    /// # Errors
    /// If their number is even or above 13, or they add up to 0 or nearly.
    fn average_frames(self, weights: &[f32]) -> Result<Clip>;

    /// Removes noise by holding each sample to two opposite ones around it, in the same frame or in
    /// those before and after. Lines and edges stay, as the pair along them is the most alike. The
    /// outermost rows and columns stay as they are.
    ///
    /// # Errors
    /// If a setting is out of its range. When rendering, if a frame is interlaced and the settings
    /// do not say so.
    fn degrain_median(self, settings: &DegrainMedianSettings) -> Result<Clip>;

    /// Removes dot crawl from NTSC video: the moving pattern of dots along the edges of colours that
    /// analogue video leaves in the brightness. It mixes frames where the picture stands still, and
    /// smooths a little where it moves. In PAL video, dots move another way, and most of them stay.
    ///
    /// Use it first. Dots have to change from bright to dark from each frame to the next, which
    /// ends when frames are removed, as in undoing telecine, when fields are separated, and when
    /// the size changes. Interlaced frames are fine. The first and the last frame keep half of the
    /// dots, and the two outermost rows at the top and the bottom all.
    ///
    /// # Errors
    /// If a setting is out of its range.
    fn remove_dot_crawl(self, settings: &DotCrawlSettings) -> Result<Clip>;

    /// Brings back details of `reference` that stand still, where a filter made them move or
    /// removed them: give the filtered clip here and the original as `reference`. Each sample is held
    /// near the one of the reference, the closer the less that changes from frame to frame.
    ///
    /// The first and the last frame stay as they are, as does each whose neighbours state other
    /// colours.
    ///
    /// # Errors
    /// If the clips differ in format, size or length. When rendering, if they state different
    /// colours, or if a frame is interlaced and the mode looks at an area.
    fn temporal_repair(self, reference: Clip, mode: TemporalRepairMode) -> Result<Clip>;

    /// The median of the square that reaches `radius` samples to each side,
    /// from 1 to 7.
    ///
    /// # Errors
    /// If `radius` is something else.
    fn median(self, radius: usize) -> Result<Clip>;

    /// The mean of the middle half of the samples in the square that reaches `radius` samples to
    /// each side, from 1 to 3. The darkest and the brightest quarter do not count. Smoother than a
    /// [`median`](Self::median), and single bad samples change it less than a mean.
    ///
    /// # Errors
    /// If `radius` is something else.
    fn interquartile_mean(self, radius: usize) -> Result<Clip>;

    /// A median that leaves edges and details alone. Each sample is limited to the two in the middle
    /// of those around it, in the square that reaches `radius` samples to each side, from 1 to 3.
    /// That is only done where the two are close to the mean, as in even surfaces.
    ///
    /// `threshold` goes from 0 to 255. It is 13 times how far the two may be from the mean together, in
    /// steps of 8-bit video: 50 allows about 4 steps and 255 about 20. 50 suits a radius of 1, and
    /// 128 larger ones. Where the picture is not even, samples stay as they are at 255 too.
    ///
    /// # Errors
    /// If a number is out of its range.
    fn smart_median(self, radius: usize, threshold: f32) -> Result<Clip>;

    /// Blurs while keeping edges. `spatial` is the strength of the blur in
    /// samples, up to 6: the standard deviation of a bell curve. `range` is the
    /// same for the differences that still count as alike.
    ///
    /// # Errors
    /// If `spatial` is not from 0.1 to 6, or `range` not from 0.1 to 255.
    fn bilateral(self, spatial: f32, range: f32) -> Result<Clip>;

    /// The same, but samples count as alike where they are in `reference`. So edges stay that are
    /// clear there.
    ///
    /// # Errors
    /// As for [`bilateral`](Self::bilateral), and if the clips differ in format, size or length.
    /// Also, when rendering, if they state different colours or one is interlaced.
    fn joint_bilateral(self, reference: Clip, spatial: f32, range: f32) -> Result<Clip>;

    /// Takes back what a filter changed too much: give the filtered clip here and the one before
    /// it as `original`. Small changes stay, large ones go, and between both the clips are mixed.
    /// So a strong filter against banding or noise leaves lines and detail alone.
    ///
    /// # Errors
    /// If a setting is out of range, or the clips differ in format, size or length. Also, when
    /// rendering, if they state different colours.
    fn limit_change(self, original: Clip, settings: &LimitChangeSettings) -> Result<Clip>;
}

impl SmoothExt for Clip {
    fn remove_grain(self, modes: &[u8]) -> Result<Clip> {
        remove_grain::remove_grain(self, modes)
    }

    fn repair(self, reference: Clip, modes: &[u8]) -> Result<Clip> {
        repair::repair(self, reference, modes)
    }

    fn vertical_cleaner(self, modes: &[u8]) -> Result<Clip> {
        vertical_cleaner::vertical_cleaner(self, modes)
    }

    fn clense(self, frames: ClenseFrames) -> Result<Clip> {
        clense::clense(self, frames)
    }

    fn flux_smooth(self, temporal: f32, spatial: Option<f32>) -> Result<Clip> {
        flux_smooth::flux_smooth(self, temporal, spatial)
    }

    fn temporal_median(self, radius: usize) -> Result<Clip> {
        temporal_median::temporal_median(self, radius)
    }

    fn temporal_smooth(self, settings: &TemporalSmoothSettings) -> Result<Clip> {
        temporal_smooth::temporal_smooth(self, settings)
    }

    fn temporal_smooth_guided(
        self,
        guide: Clip,
        settings: &TemporalSmoothSettings,
    ) -> Result<Clip> {
        temporal_smooth::temporal_smooth_guided(self, guide, settings)
    }

    fn average_frames(self, weights: &[f32]) -> Result<Clip> {
        average_frames::average_frames(self, weights)
    }

    fn degrain_median(self, settings: &DegrainMedianSettings) -> Result<Clip> {
        degrain_median::degrain_median(self, settings)
    }

    fn remove_dot_crawl(self, settings: &DotCrawlSettings) -> Result<Clip> {
        dot_crawl::remove_dot_crawl(self, settings)
    }

    fn temporal_repair(self, reference: Clip, mode: TemporalRepairMode) -> Result<Clip> {
        temporal_repair::temporal_repair(self, reference, mode)
    }

    fn median(self, radius: usize) -> Result<Clip> {
        median::median(self, radius)
    }

    fn interquartile_mean(self, radius: usize) -> Result<Clip> {
        interquartile_mean::interquartile_mean(self, radius)
    }

    fn smart_median(self, radius: usize, threshold: f32) -> Result<Clip> {
        smart_median::smart_median(self, radius, threshold)
    }

    fn bilateral(self, spatial: f32, range: f32) -> Result<Clip> {
        bilateral::bilateral(self, spatial, range)
    }

    fn joint_bilateral(self, reference: Clip, spatial: f32, range: f32) -> Result<Clip> {
        bilateral::joint_bilateral(self, reference, spatial, range)
    }

    fn limit_change(self, original: Clip, settings: &LimitChangeSettings) -> Result<Clip> {
        limit_change::limit_change(self, original, settings)
    }
}
