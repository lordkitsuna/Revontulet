//! The trait that adds the built-in filters to clips.

use std::ops::RangeBounds;

use revontulet_api::Clip;
use revontulet_api::ColourDescription;
use revontulet_api::FieldOrder;
use revontulet_api::PlaneLayout;
use revontulet_api::Rational;
use revontulet_api::Result;

use crate::Blur;
use crate::Borders;
use crate::Conversion;
use crate::FramePick;
use crate::MaskShape;
use crate::PlaneFormulas;
use crate::ResizeKernel;
use crate::StackDirection;
use crate::Turn;
use crate::blur;
use crate::calculate;
use crate::compose;
use crate::convert;
use crate::crop;
use crate::masks;
use crate::masks::Extreme;
use crate::pick_by;
use crate::plane_number;
use crate::plane_number::PlaneNumber;
use crate::planes;
use crate::rearrange;
use crate::resize;
use crate::sealed::Sealed;
use crate::set_colour;
use crate::set_field_order;
use crate::set_pixel_aspect;
use crate::splice;
use crate::trim;
use crate::turn;

/// Adds the built-in filters to [`Clip`].
///
/// None of them guesses a colour property that a frame does not state. If one
/// is needed, the frame is an error that names it. State it with
/// [`set_colour`](Self::set_colour) then. The one exception is 4:2:2 without a
/// chroma location: it counts as left, the only place the standards give it.
pub trait FiltersExt: Sealed + Sized {
    /// Keeps only the frames in `frames`, counted from 0: `trim(100..200)`
    /// keeps a hundred. The frames keep their timestamps.
    ///
    /// # Errors
    /// If the range is empty or goes past the end.
    fn trim(self, frames: impl RangeBounds<usize>) -> Result<Clip>;

    /// Plays `others` after this clip, in order. All need the same format and
    /// size.
    ///
    /// If all have the same frame rate, the timestamps count from 0 at that
    /// rate. Otherwise the result has no frame rate and no timestamps.
    ///
    /// # Errors
    /// If a clip has another format or size than this one.
    fn splice(self, others: impl IntoIterator<Item = Clip>) -> Result<Clip>;

    /// Keeps only the given columns and rows, counted from 0 at the top left:
    /// `crop(.., 140..940)` keeps the full width and 800 rows.
    ///
    /// # Errors
    /// If a range is empty, goes past the edge, or cuts through a chroma
    /// sample. Also, when rendering, if it would mix up the fields of an
    /// interlaced frame.
    fn crop(self, columns: impl RangeBounds<usize>, rows: impl RangeBounds<usize>) -> Result<Clip>;

    /// States how the sample values map to colours, without changing a sample.
    /// What is unspecified in `colour` stays as each frame has it.
    #[must_use]
    fn set_colour(self, colour: ColourDescription) -> Clip;

    /// Scales the picture. Works on the values as they are stored, not on
    /// linear light, and does not dither: for the highest quality, convert to
    /// floats before and back afterwards.
    ///
    /// # Errors
    /// If the size or the kernel is impossible. Also, when rendering, if a
    /// 4:2:0 frame does not state its chroma location, or if the height of an
    /// interlaced frame would change.
    fn resize(self, width: usize, height: usize, kernel: ResizeKernel) -> Result<Clip>;

    /// Changes the sample format, plane layout or colours, and the colour
    /// properties with them.
    ///
    /// # Errors
    /// If the conversion is not supported or leaves something open that the
    /// input cannot tell. Also, when rendering, if a frame does not state a
    /// colour property that is needed, or if chroma rows of an interlaced frame
    /// would have to be mixed.
    fn convert(self, conversion: &Conversion) -> Result<Clip>;

    /// Makes every sample by a formula, from this clip and `others`. [`Formula`](crate::Formula)
    /// shows how to write one. The result has the format of this clip and what its frames
    /// state. The others need its length, but can have other formats: an 8-bit grey mask goes
    /// with any clip. Every plane that is read needs the size of the one that is made.
    ///
    /// Samples are taken as they are, even if the clips state different colours. Black and white
    /// are other numbers in floats than in most other clips: see [`Formula`](crate::Formula).
    ///
    /// With thousands of operations, the first frame takes some seconds longer on the GPU.
    ///
    /// # Errors
    /// If a clip has another length, or if a formula reads what is not there, is too
    /// long, or has a number that is infinite. Also, when rendering, if a formula reads other
    /// rows of an interlaced frame than the one it makes.
    fn calculate(
        self,
        others: impl IntoIterator<Item = Clip>,
        formulas: &PlaneFormulas,
    ) -> Result<Clip>;

    /// Shows one plane, counted from 0, as a grey picture. That without colour in U and V
    /// becomes 128 of 255, also in floats.
    ///
    /// # Errors
    /// If there is no such plane.
    fn plane(self, plane: usize) -> Result<Clip>;

    /// Makes a clip of the first planes of three: this one, and then `others`. That undoes
    /// [`plane`](Self::plane), but floats can change in their last digits. The frames state what
    /// those of this clip do, and its sample format is that of the result.
    ///
    /// # Errors
    /// If `layout` does not have three planes, or the clips do not have the sizes that it needs
    /// or the same length.
    fn join_planes(self, others: [Clip; 2], layout: PlaneLayout) -> Result<Clip>;

    /// Shows `other` where `mask` is white, this clip where it is black, and a mix where it is
    /// grey. If the mask has one plane, it counts for all, and is scaled for smaller ones.
    /// Otherwise each plane has its own.
    ///
    /// # Errors
    /// If `other` has another format, size or length, or the mask another size, length or
    /// layout. Also, when rendering, if the mask is interlaced and has to be scaled down.
    fn merge(self, other: Clip, mask: Clip) -> Result<Clip>;

    /// Makes each sample the largest one up to `radius` samples around it, at most 64, so that
    /// what is bright grows by that. In U and V too, each counting its own samples.
    ///
    /// # Errors
    /// If the radius is too large. Also, when rendering, if a frame is interlaced.
    fn grow(self, radius: usize, shape: MaskShape) -> Result<Clip>;

    /// Makes each sample the smallest one around it, so that what is bright shrinks. See
    /// [`grow`](Self::grow).
    ///
    /// # Errors
    /// If the radius is too large. Also, when rendering, if a frame is interlaced.
    fn shrink(self, radius: usize, shape: MaskShape) -> Result<Clip>;

    /// Fills each plane with its smallest sample, so that formulas can use the number for every
    /// sample:
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::Result;
    /// use revontulet_filters::FiltersExt;
    /// use revontulet_filters::Formula;
    /// use revontulet_filters::PlaneFormulas;
    ///
    /// /// Moves the darkest sample of the first plane to 0.
    /// fn darken(clip: Clip) -> Result<Clip> {
    ///     let least = clip.clone().plane_minimum();
    ///     clip.calculate([least], &PlaneFormulas::first(Formula::clip(0) - Formula::clip(1)))
    /// }
    /// ```
    ///
    /// Floats that are no number have no place in an order. With one in a plane, the CPU and the
    /// GPU can find other samples.
    fn plane_minimum(self) -> Clip;

    /// Fills each plane with its largest sample. See [`plane_minimum`](Self::plane_minimum).
    fn plane_maximum(self) -> Clip;

    /// Fills each plane with the average of its samples. In whole numbers that is rounded. See
    /// [`plane_minimum`](Self::plane_minimum).
    fn plane_average(self) -> Clip;

    /// Mixes each sample with those around it, along rows and columns. Beyond the edges the
    /// last sample repeats. U and V are blurred by as many of their own samples, which is
    /// twice as far in 4:2:0.
    ///
    /// # Errors
    /// If a number is out of range. Also, when rendering, if `down` is not [`Blur::None`] and a
    /// frame is interlaced.
    fn blur(self, across: Blur, down: Blur) -> Result<Clip>;

    /// Makes a clip of `frame_count` frames, of which `choose` says for each number where it
    /// comes from: this clip, which is 0, or one of `others`. So frames can be left out,
    /// repeated, moved or replaced. All clips need the same format and size.
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::Result;
    /// use revontulet_filters::FiltersExt;
    /// use revontulet_filters::FramePick;
    ///
    /// /// Takes frames 100 to 199 from another clip.
    /// fn replaced(clip: Clip, other: Clip) -> Result<Clip> {
    ///     let count = clip.info().frame_count;
    ///     clip.rearrange([other], count, |n| FramePick::new(usize::from((100..200).contains(&n)), n))
    /// }
    /// ```
    ///
    /// The frame rate stays that of this clip, and times count from 0 at that rate. If there is
    /// none, the frames have no timestamps.
    ///
    /// # Errors
    /// If a clip has another format or size. When rendering, if `choose` names a frame that is
    /// not there.
    fn rearrange(
        self,
        others: impl IntoIterator<Item = Clip>,
        frame_count: usize,
        choose: impl Fn(usize) -> FramePick + Send + Sync + 'static,
    ) -> Result<Clip>;

    /// Shows, in each frame, this clip or one of `others`, as `choice` says: the first sample of
    /// its frame is the number of the clip, rounded. This clip is 0, and the others follow. As in
    /// [`calculate`](Self::calculate), numbers go from 0 to 255 in all formats. The others make a
    /// frame only where they are chosen, so they may take long. This clip makes all of its frames.
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::Result;
    /// use revontulet_filters::FiltersExt;
    /// use revontulet_filters::Formula;
    /// use revontulet_filters::PlaneFormulas;
    ///
    /// /// Takes dark frames from another clip.
    /// fn lit(clip: Clip, other: Clip) -> Result<Clip> {
    ///     let average = clip.clone().plane(0)?.plane_average().crop(0..1, 0..1)?;
    ///     let is_dark = Formula::clip(0).is_below(40.0).choose(1.0, 0.0);
    ///     let choice = average.calculate([], &PlaneFormulas::all(is_dark))?;
    ///     clip.pick_by([other], choice)
    /// }
    /// ```
    ///
    /// All clips need the same format, size and length, but `choice` only the length. Frames keep
    /// what they state, and the frame rate is that of this clip.
    ///
    /// This works on the CPU. So `choice` should be cropped to one sample, or whole frames of it are
    /// copied from the GPU. Frames of a source that is read by nothing but one of `others` can be
    /// asked for out of order, which makes it slower.
    ///
    /// # Errors
    /// If a clip does not fit, or there are more than 255 others. When rendering, if there is no
    /// clip with the chosen number.
    fn pick_by(self, others: impl IntoIterator<Item = Clip>, choice: Clip) -> Result<Clip>;

    /// Plays the frames backwards. The fields of interlaced frames change their order too.
    ///
    /// # Errors
    /// Not for a valid clip.
    fn reverse(self) -> Result<Clip>;

    /// Shows the first frame of this clip and of each of `others`, then the second ones, and so
    /// on, at a frame rate that is as many times higher. If the clips have different rates, the
    /// result has none.
    ///
    /// # Errors
    /// If a clip has another format, size or length.
    fn interleave(self, others: impl IntoIterator<Item = Clip>) -> Result<Clip>;

    /// Of every `cycle` frames, keeps those whose numbers are in `offsets`, in that order.
    /// `select_every(2, &[0])` keeps every second frame. The frame rate changes with that.
    ///
    /// # Errors
    /// If an offset is not below `cycle`, or no frame is left.
    fn select_every(self, cycle: usize, offsets: &[usize]) -> Result<Clip>;

    /// States whether frames are interlaced, and which field comes first then, where they state
    /// nothing or something wrong. It changes no samples: `revontulet-fields` deinterlaces.
    fn set_field_order(self, order: FieldOrder) -> Clip;

    /// States how wide a pixel is shown for its height, without changing a sample: 32/27 for a
    /// wide DVD with 480 rows, or 64/45 with 576.
    ///
    /// # Errors
    /// If a part of it is not above 0.
    fn set_pixel_aspect(self, aspect: Rational) -> Result<Clip>;

    /// Plays the same frames at another rate. Times count from 0 at that rate.
    ///
    /// # Errors
    /// If the rate is not above 0.
    fn set_frame_rate(self, rate: Rational) -> Result<Clip>;

    /// Flips or turns the picture. Samples keep their values.
    ///
    /// # Errors
    /// If a 4:2:2 clip would be turned by a quarter. Also, when rendering, if rows of an
    /// interlaced frame would change places, or if the colours of 4:2:0 or 4:2:2 would come to
    /// lie where no [`ChromaLocation`](revontulet_api::ChromaLocation) says. That is so for
    /// `Left`, the usual one, if left and right change places. Convert such a clip to 4:4:4
    /// first.
    fn turn(self, turn: Turn) -> Result<Clip>;

    /// Shows this clip and `others` next to each other, up to 14 in all, for example to compare
    /// them. The frames state what those of this clip do.
    ///
    /// # Errors
    /// If a clip has another sample format, layout or length, or does not fit next to the
    /// others. Also, when rendering, if interlaced frames would start at an odd row.
    fn stack(
        self,
        others: impl IntoIterator<Item = Clip>,
        direction: StackDirection,
    ) -> Result<Clip>;

    /// Adds rows and columns of one colour around the picture. `colour` is a number from 0 to
    /// 255 for each plane, whatever the format. Black is `[16.0, 128.0, 128.0]` for whole numbers
    /// in limited range, `[0.0, 128.0, 128.0]` for those in full range and for floats, and
    /// `[0.0; 3]` for RGB.
    ///
    /// # Errors
    /// If a border would start or end inside of a chroma sample, or the picture gets too
    /// large. Also, when rendering, if an odd number of rows goes on top of an interlaced frame,
    /// or on top of its colours.
    fn add_borders(self, borders: Borders, colour: [f32; 3]) -> Result<Clip>;
}

impl FiltersExt for Clip {
    fn trim(self, frames: impl RangeBounds<usize>) -> Result<Clip> {
        trim::trim(self, &frames)
    }

    fn splice(self, others: impl IntoIterator<Item = Clip>) -> Result<Clip> {
        splice::splice(joined(self, others))
    }

    fn crop(self, columns: impl RangeBounds<usize>, rows: impl RangeBounds<usize>) -> Result<Clip> {
        crop::crop(self, &columns, &rows)
    }

    fn set_colour(self, colour: ColourDescription) -> Clip {
        set_colour::set_colour(self, colour)
    }

    fn resize(self, width: usize, height: usize, kernel: ResizeKernel) -> Result<Clip> {
        resize::resize(self, width, height, kernel)
    }

    fn convert(self, conversion: &Conversion) -> Result<Clip> {
        convert::convert(self, conversion)
    }

    fn calculate(
        self,
        others: impl IntoIterator<Item = Clip>,
        formulas: &PlaneFormulas,
    ) -> Result<Clip> {
        calculate::calculate(joined(self, others), formulas)
    }

    fn plane(self, plane: usize) -> Result<Clip> {
        planes::plane(self, plane)
    }

    fn join_planes(self, others: [Clip; 2], layout: PlaneLayout) -> Result<Clip> {
        let [second, third] = others;
        planes::join_planes([self, second, third], layout)
    }

    fn merge(self, other: Clip, mask: Clip) -> Result<Clip> {
        masks::merge(self, other, mask)
    }

    fn grow(self, radius: usize, shape: MaskShape) -> Result<Clip> {
        masks::extreme(self, Extreme::Largest, radius, shape)
    }

    fn shrink(self, radius: usize, shape: MaskShape) -> Result<Clip> {
        masks::extreme(self, Extreme::Smallest, radius, shape)
    }

    fn plane_minimum(self) -> Clip {
        plane_number::fill(self, PlaneNumber::Smallest)
    }

    fn plane_maximum(self) -> Clip {
        plane_number::fill(self, PlaneNumber::Largest)
    }

    fn plane_average(self) -> Clip {
        plane_number::fill(self, PlaneNumber::Average)
    }

    fn blur(self, across: Blur, down: Blur) -> Result<Clip> {
        blur::blur(self, across, down)
    }

    fn rearrange(
        self,
        others: impl IntoIterator<Item = Clip>,
        frame_count: usize,
        choose: impl Fn(usize) -> FramePick + Send + Sync + 'static,
    ) -> Result<Clip> {
        rearrange::rearrange(joined(self, others), frame_count, choose)
    }

    fn pick_by(self, others: impl IntoIterator<Item = Clip>, choice: Clip) -> Result<Clip> {
        pick_by::pick_by(joined(self, others), choice)
    }

    fn reverse(self) -> Result<Clip> {
        rearrange::reverse(self)
    }

    fn interleave(self, others: impl IntoIterator<Item = Clip>) -> Result<Clip> {
        rearrange::interleave(joined(self, others))
    }

    fn select_every(self, cycle: usize, offsets: &[usize]) -> Result<Clip> {
        rearrange::select_every(self, cycle, offsets)
    }

    fn set_field_order(self, order: FieldOrder) -> Clip {
        set_field_order::set_field_order(self, order)
    }

    fn set_pixel_aspect(self, aspect: Rational) -> Result<Clip> {
        set_pixel_aspect::set_pixel_aspect(self, aspect)
    }

    fn set_frame_rate(self, rate: Rational) -> Result<Clip> {
        rearrange::set_frame_rate(self, rate)
    }

    fn turn(self, turn: Turn) -> Result<Clip> {
        turn::turn(self, turn)
    }

    fn stack(
        self,
        others: impl IntoIterator<Item = Clip>,
        direction: StackDirection,
    ) -> Result<Clip> {
        compose::stack(joined(self, others), direction)
    }

    fn add_borders(self, borders: Borders, colour: [f32; 3]) -> Result<Clip> {
        compose::add_borders(self, borders, colour)
    }
}

fn joined(first: Clip, others: impl IntoIterator<Item = Clip>) -> Vec<Clip> {
    let mut clips = vec![first];
    clips.extend(others);
    clips
}
