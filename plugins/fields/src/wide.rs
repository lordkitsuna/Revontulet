//! Sums that are too large for a float to hold exactly. Shaders keep them as two
//! whole numbers: how many times 65536, and the rest. That is exact up to 2^40, more than
//! any sum here in 8 bits. In 16 bits, pictures far above 8K can pass that. The low bits
//! of such sums are lost, which could only change a decision that is that close.

/// WGSL for such sums. `more` is a whole number below 16 million.
pub(crate) const TEXT: &str = "
fn added(sum: vec2<f32>, more: f32) -> vec2<f32> {
    let low = sum.y + more;
    let carry = floor(low * (1.0 / 65536.0));
    return vec2(sum.x + carry, low - carry * 65536.0);
}
fn joined(one: vec2<f32>, other: vec2<f32>) -> vec2<f32> {
    return added(vec2(one.x + other.x, one.y), other.y);
}
fn is_less(one: vec2<f32>, other: vec2<f32>) -> bool {
    return one.x < other.x || (one.x == other.x && one.y < other.y);
}
";

pub(crate) fn split(sum: u64) -> [f32; 2] {
    [(sum >> 16) as f32, (sum & 0xffff) as f32]
}

pub(crate) fn join([high, low]: [f32; 2]) -> u64 {
    ((high as u64) << 16) + low as u64
}

/// `percent` of the largest sum of differences that `samples` samples can have.
pub(crate) fn share(percent: f64, highest_level: i32, samples: usize) -> u64 {
    (f64::from(highest_level) * samples as f64 * percent / 100.0) as u64
}
