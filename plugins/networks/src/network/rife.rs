//! What RIFE needs beside what its file says: two frames of different scenes are not mixed.

use super::layer::Bend;
use super::operation::Combine;
use super::operation::Form;
use super::operation::Operand;
use super::operation::Operation;
use super::operation::Program;
use super::operation::Sign;

/// What it gets: two frames, how far the new one is between them, and four planes with places.
pub(crate) const PLANES: usize = 11;

/// Where these begin.
const BEFORE: usize = 0;
const AFTER: usize = 3;
const TIME: usize = 6;

/// How bright red, green and blue look, as in BT.709.
const BRIGHTNESS: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// So steep that what is a little above 0 becomes 1.
const STEEP: f32 = 1e9;

/// Adds operations to a program.
struct Adder {
    program: Program,
}

impl Adder {
    fn add(&mut self, operation: Operation, channels: usize) -> usize {
        let batches = 1;
        self.program.operations.push(operation);
        self.program.forms.push(Form { batches, channels });
        self.program.operations.len()
    }

    fn take(&mut self, source: usize, first: usize, channels: usize) -> usize {
        self.add(Operation::Take { source, first }, channels)
    }

    /// The result has as many planes as the picture on the left.
    fn combine(&mut self, sign: Sign, left: usize, right: Operand) -> usize {
        let channels = self.program.forms[left].channels;
        let left = Operand::Picture(left);
        let combine = Combine { sign, left, right };
        self.add(Operation::Combine(combine), channels)
    }

    fn bend(&mut self, source: usize, bend: Bend) -> usize {
        let channels = self.program.forms[source].channels;
        self.add(Operation::Bend { source, bend }, channels)
    }

    /// 1 where a picture is above the limit, and otherwise 0.
    fn is_above(&mut self, picture: usize, limit: f32) -> usize {
        let above = self.combine(Sign::Minus, picture, Operand::Number(limit));
        let steep = self.combine(Sign::Times, above, Operand::Number(STEEP));
        self.bend(steep, Bend::Within(0.0, 1.0))
    }

    /// One picture where `which` is 0, and the other where it is 1.
    fn choose(&mut self, which: usize, [zero, one]: [usize; 2]) -> usize {
        let turned = self.combine(Sign::Minus, which, Operand::Number(1.0));
        let turned = self.bend(turned, Bend::Leaking(-1.0));
        let zero = self.combine(Sign::Times, zero, Operand::Picture(turned));
        let one = self.combine(Sign::Times, one, Operand::Picture(which));
        self.combine(Sign::Plus, zero, Operand::Picture(one))
    }

    /// How much two pictures differ in the mean, as one sample.
    fn difference(&mut self, one: usize, other: usize) -> usize {
        let difference = self.combine(Sign::Minus, one, Operand::Picture(other));
        // Turns what is below 0 around.
        let source = self.bend(difference, Bend::Leaking(-1.0));
        let mean = self.add(Operation::Mean { source }, BRIGHTNESS.len());
        let [red, green, blue] = [0, 1, 2].map(|plane| {
            let colour = self.take(mean, plane, 1);
            self.combine(Sign::Times, colour, Operand::Number(BRIGHTNESS[plane]))
        });
        let sum = self.combine(Sign::Plus, red, Operand::Picture(green));
        self.combine(Sign::Plus, sum, Operand::Picture(blue))
    }
}

/// Where the two frames that RIFE gets differ by more than `limit` in the mean, the result
/// becomes the nearer one of them.
pub(crate) fn with_scenes(program: Program, limit: f32) -> Program {
    let result = program.result;
    let mut adder = Adder { program };
    let before = adder.take(0, BEFORE, 3);
    let after = adder.take(0, AFTER, 3);
    let time = adder.take(0, TIME, 1);
    let is_late = adder.is_above(time, 0.5);
    let nearer = adder.choose(is_late, [before, after]);
    let difference = adder.difference(before, after);
    let is_other = adder.is_above(difference, limit);
    let result = adder.choose(is_other, [result, nearer]);
    Program {
        result,
        ..adder.program
    }
}
