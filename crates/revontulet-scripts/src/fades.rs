//! Repairing fades that were made after telecine, so that both fields of a frame differ in
//! brightness. After `FixInterlacedFades` of vs-jetpack (MIT).

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::Result;
use revontulet_filters::Condition;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;

use crate::floats;

/// A field whose average is this close to the colour, in steps of 8-bit video, has reached it. In floats
/// rounding can leave a rest, which must not be scaled up.
const AT_COLOUR: f32 = 0.001;

/// Which strength of a fade [`even_out_fades`](crate::ScriptsExt::even_out_fades) gives to both
/// fields of a frame.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum FadeStrength {
    /// The one in the middle. Where one field has almost reached the colour, this can turn its noise
    /// into bright dots.
    #[default]
    Average,
    /// That of the field which is closer to the colour of the fade. This never makes noise stronger, but
    /// a fade to black gets darker.
    Nearer,
}

pub(crate) fn even_out_fades(clip: Clip, colour: [f32; 3], strength: FadeStrength) -> Result<Clip> {
    if let Some(wrong) = colour.iter().find(|part| !(0.0..=255.0).contains(*part)) {
        return Err(Error::InvalidArgument {
            filter: "even_out_fades",
            argument: "colour",
            reason: format!("one part is {wrong}, but they must be from 0 to 255"),
        });
    }
    let format = floats::format_of(clip.clone())?;
    let average_distance = |rows: Rows| -> Result<Clip> {
        let formulas = colour.map(|colour| Some(rows.distance(colour)));
        let distances = format
            .clone()
            .calculate([clip.clone()], &PlaneFormulas::new(formulas))?;
        Ok(distances.plane_average())
    };
    let upper = average_distance(Rows::Upper)?;
    let lower = average_distance(Rows::Lower)?;
    let formulas = PlaneFormulas::new(colour.map(|colour| Some(evened(colour, strength))));
    clip.calculate([upper, lower], &formulas)
}

/// The rows of one field.
#[derive(Clone, Copy)]
enum Rows {
    Upper,
    Lower,
}

impl Rows {
    /// How far each sample of these rows is from the colour, and 0 in the others.
    fn distance(self, colour: f32) -> Formula {
        let distance = (Formula::clip(1) - colour).abs();
        match self {
            Self::Upper => is_lower().choose(0.0, distance),
            Self::Lower => is_lower().choose(distance, 0.0),
        }
    }
}

fn is_lower() -> Condition {
    let half = Formula::row() / 2.0;
    (&half - half.floor()).is_above(0.25)
}

/// Clips 1 and 2 have the average distances from the colour in the upper and lower rows, with 0 for
/// all other rows.
fn evened(colour: f32, strength: FadeStrength) -> Formula {
    let height = Formula::height();
    let lower_rows = (&height / 2.0).floor();
    let upper_rows = &height - &lower_rows;
    let upper = Formula::clip(1) * &height / upper_rows;
    let lower = Formula::clip(2) * &height / &lower_rows;
    let wanted = match strength {
        FadeStrength::Average => (&upper + &lower) / 2.0,
        FadeStrength::Nearer => upper.min(&lower),
    };
    let own = is_lower().choose(lower, upper);
    let sample = Formula::clip(0);
    let changed = (&sample - colour) * wanted / &own + colour;
    // A field that has reached the colour stays, and so does a plane of one row.
    (own.is_above(AT_COLOUR) & lower_rows.is_above(0.0)).choose(changed, sample)
}
