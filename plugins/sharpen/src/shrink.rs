//! Bringing the edge mask of luma to the size of chroma.

use revontulet_api::ChromaLocation;
use revontulet_api::Error;
use revontulet_api::FrameProperties;
use revontulet_api::Result;

use crate::near::Near;
use crate::step_filter::Rule;

/// Each chroma sample's share of four luma samples: the one before those it
/// covers, these two, and the one after.
const ON_FIRST: [f32; 4] = [0.25, 0.5, 0.25, 0.0];
const BETWEEN: [f32; 4] = [0.0, 0.5, 0.5, 0.0];
const ON_SECOND: [f32; 4] = [0.0, 0.25, 0.5, 0.25];
/// For a direction in which chroma has as many samples as luma.
const SAME: [f32; 4] = [0.0, 1.0, 0.0, 0.0];

pub(crate) struct Shrink {
    pub filter: &'static str,
    /// How many rows of luma one row of chroma covers, 1 or 2. It always covers
    /// two columns.
    pub rows: isize,
    pub is_integer: bool,
}

impl Rule for Shrink {
    fn made(&self, near: &Near<'_>) -> f32 {
        let (x, y) = (near.x.cast_signed() * 2, near.y.cast_signed() * self.rows);
        let (across, down) = near.numbers.split_at(4);
        let mut sum = 0.0;
        for (row, down) in (-1..).zip(down) {
            for (column, across) in (-1..).zip(across) {
                sum += near.sample(0, x + column, y + row) * across * down;
            }
        }
        if self.is_integer {
            (sum + 0.5).floor()
        } else {
            sum
        }
    }

    fn text(&self) -> String {
        let result = if self.is_integer {
            "floor(sum + 0.5)"
        } else {
            "sum"
        };
        format!(
            "
fn pixel(at: vec2<i32>) -> f32 {{
    var across = array(number0(), number1(), number2(), number3());
    var down = array(number4(), number5(), number6(), number7());
    let first = at * vec2(2, {}) - 1;
    var sum = 0.0;
    for (var y = 0; y < 4; y++) {{
        for (var x = 0; x < 4; x++) {{
            sum += source0(first + vec2(x, y)) * across[x] * down[y];
        }}
    }}
    return {result};
}}
",
            self.rows
        )
    }

    fn number_count(&self) -> usize {
        8
    }

    fn numbers(&self, properties: &FrameProperties) -> Result<Vec<f32>> {
        let location = match properties.colour.chroma_location {
            // The only place that the standards give 4:2:2.
            ChromaLocation::Unspecified if self.rows == 1 => ChromaLocation::Left,
            stated => stated,
        };
        let (across, down) = match location {
            ChromaLocation::Left => (ON_FIRST, BETWEEN),
            ChromaLocation::Center => (BETWEEN, BETWEEN),
            ChromaLocation::TopLeft => (ON_FIRST, ON_FIRST),
            ChromaLocation::Top => (BETWEEN, ON_FIRST),
            ChromaLocation::BottomLeft => (ON_FIRST, ON_SECOND),
            ChromaLocation::Bottom => (BETWEEN, ON_SECOND),
            _ => {
                return Err(Error::InvalidArgument {
                    filter: self.filter,
                    argument: "clip",
                    reason: "its chroma location is unknown: state it with set_colour".to_owned(),
                });
            }
        };
        let down = if self.rows == 1 { SAME } else { down };
        Ok([across, down].concat())
    }
}
