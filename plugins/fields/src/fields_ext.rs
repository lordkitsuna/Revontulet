//! The trait that adds the filters to clips.

use revontulet_api::Clip;
use revontulet_api::FieldOrder;
use revontulet_api::Rational;
use revontulet_api::Result;

use crate::DeinterlaceSettings;
use crate::FieldChoice;
use crate::deinterlace;
use crate::deinterlace::Method;
use crate::field_moves;

/// Adds the filters for interlaced video to [`Clip`].
///
/// - An interlaced frame holds two fields, pictures of two moments: one in the rows
///   0, 2, 4 and so on, the top field, and one in the others, the bottom field.
/// - Filters that need to know which comes first go by what each frame states. Where
///   it states nothing, or something wrong, give the order.
pub trait FieldsExt: Sized {
    /// Turns fields into full frames. Where the picture moves, it fills in missing
    /// rows from those around with a kernel made for that, and elsewhere from the
    /// fields before and after. The best of the simple deinterlacers.
    ///
    /// # Errors
    /// If `order` is `Progressive`, or `guide` has another format, size or length
    /// than the result. When rendering, if the field order is neither stated nor
    /// given.
    fn bwdif(self, settings: &DeinterlaceSettings) -> Result<Clip>;

    /// The same with another guess: the mean along the edge that fits best.
    ///
    /// # Errors
    /// As for [`bwdif`](Self::bwdif).
    fn yadif(self, settings: &DeinterlaceSettings) -> Result<Clip>;

    /// Makes a frame of half the height from each field, so twice as many frames.
    /// `Unspecified` goes by the order that each frame states.
    ///
    /// # Errors
    /// If `order` is `Progressive`, or the height is no multiple of 2, or of 4 in
    /// 4:2:0. When rendering, if the order is not given and a frame does not state
    /// which field comes first.
    fn separate_fields(self, order: FieldOrder) -> Result<Clip>;

    /// Undoes [`separate_fields`](Self::separate_fields): puts every two frames
    /// together as the fields of one. `order` says which the first of them is.
    ///
    /// # Errors
    /// If `order` is not `TopFirst` or `BottomFirst`, the number of frames is odd,
    /// the height is odd in 4:2:0, or it becomes too large. When rendering, if the two state different
    /// colours.
    fn weave_fields(self, order: FieldOrder) -> Result<Clip>;

    /// Makes one frame for each choice, from the fields of any two frames. This undoes
    /// telecine whose pattern is known. Properties are those of the frame that gives the
    /// top field.
    ///
    /// With a `frame_rate`, frames are shown evenly at that rate from time 0. Without
    /// one, each keeps its time, and the clip has no constant rate.
    ///
    /// # Errors
    /// If there are no choices, one asks for a frame that does not exist, or the rate is
    /// not above 0. When
    /// rendering, if the two frames state different colours.
    fn choose_fields(self, choices: Vec<FieldChoice>, frame_rate: Option<Rational>)
    -> Result<Clip>;
}

impl FieldsExt for Clip {
    fn bwdif(self, settings: &DeinterlaceSettings) -> Result<Clip> {
        deinterlace::deinterlace(self, "bwdif", Method::Bwdif, settings)
    }

    fn yadif(self, settings: &DeinterlaceSettings) -> Result<Clip> {
        let checks_rows = settings.checks_rows;
        deinterlace::deinterlace(self, "yadif", Method::Yadif { checks_rows }, settings)
    }

    fn separate_fields(self, order: FieldOrder) -> Result<Clip> {
        field_moves::separate_fields(self, order)
    }

    fn weave_fields(self, order: FieldOrder) -> Result<Clip> {
        field_moves::weave_fields(self, order)
    }

    fn choose_fields(
        self,
        choices: Vec<FieldChoice>,
        frame_rate: Option<Rational>,
    ) -> Result<Clip> {
        field_moves::choose_fields(self, choices, frame_rate)
    }
}
