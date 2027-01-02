//! WGSL for a fast Fourier transform of a few numbers.
//!
//! One invocation reads all of them once and makes all of the results, so this is for shaders with
//! [`GpuShader::block`](revontulet_api::GpuShader::block).

use std::fmt::Write;

use crate::complex::Factor;

/// As many samples as a block can have.
const MOST: usize = 16;

/// Whether [`transform`] can do so many numbers.
pub(crate) fn is_fast(size: usize) -> bool {
    size.is_power_of_two() && size <= MOST
}

/// The text that transforms `size` numbers, and the names of the results. `read` is a number, with
/// `STEP` for which one. Each has two complex numbers. `sign` is -1 to transform back.
///
/// The text needs the function `turned`.
pub(crate) fn transform(size: usize, read: &str, sign: f64) -> (String, Vec<String>) {
    let mut lines = Lines {
        text: String::new(),
        count: 0,
        sign,
    };
    let numbers = (0..size).map(|step| lines.named(&read.replace("STEP", &step.to_string())));
    let numbers: Vec<_> = numbers.collect();
    let results = lines.transformed(&numbers);
    (lines.text, results)
}

struct Lines {
    text: String,
    /// How many names there are.
    count: usize,
    sign: f64,
}

impl Lines {
    fn named(&mut self, value: &str) -> String {
        let name = format!("number_{}", self.count);
        self.count += 1;
        writeln!(self.text, "    let {name} = {value};").expect("a String takes everything");
        name
    }

    /// Those at even and at odd places are transformed by themselves, and then put together.
    fn transformed(&mut self, numbers: &[String]) -> Vec<String> {
        if numbers.len() < 2 {
            return numbers.to_vec();
        }
        let size = numbers.len();
        let [even, odd] = [0, 1].map(|first| {
            let half: Vec<_> = numbers.iter().skip(first).step_by(2).cloned().collect();
            self.transformed(&half)
        });
        let (mut low, mut high) = (Vec::new(), Vec::new());
        for (place, (even, odd)) in even.iter().zip(odd).enumerate() {
            let odd = match place {
                0 => odd,
                // A quarter of a circle.
                _ if 4 * place == size => {
                    let signs = if self.sign > 0.0 {
                        "1.0, -1.0, 1.0, -1.0"
                    } else {
                        "-1.0, 1.0, -1.0, 1.0"
                    };
                    self.named(&format!("{odd}.yxwz * vec4({signs})"))
                }
                _ => {
                    let turn = Factor::turn(-self.sign * place as f64 / size as f64);
                    let (real, imaginary) = (turn.real, turn.imaginary);
                    self.named(&format!("turned({odd}, vec2({real:?}, {imaginary:?}))"))
                }
            };
            low.push(self.named(&format!("{even} + {odd}")));
            high.push(self.named(&format!("{even} - {odd}")));
        }
        low.append(&mut high);
        low
    }
}
