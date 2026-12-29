//! Video a driver keeps switched off. Mesa's ANV (Intel, Mesa 26.3) offers
//! Vulkan Video only when `ANV_DEBUG` names `video-decode`. Without it the
//! device has no video queue at all, so the error says how to turn it on.

use vulkanalia::vk;

/// The variable Mesa reads once, when the driver loads.
const VARIABLE: &str = "ANV_DEBUG";
/// The word that turns decoding on.
const DECODE: &str = "video-decode";
const ANV_SWITCH: &str = "set ANV_DEBUG=video-decode in the environment";

/// Why `driver` shows no video decoding, when a switch turns it on.
pub(crate) fn hidden_decoding(driver: vk::DriverId) -> Option<&'static str> {
    let switched_on = std::env::var(VARIABLE).is_ok_and(|value| names_decode(&value));
    (driver == vk::DriverId::INTEL_OPEN_SOURCE_MESA && !switched_on).then_some(ANV_SWITCH)
}

/// Whether `value` turns decoding on, as Mesa reads it (`parse_debug_string`:
/// words split at commas, spaces and new lines; `all` names every word).
fn names_decode(value: &str) -> bool {
    value
        .split([',', ' ', '\n'])
        .any(|word| word == DECODE || word == "all")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_anv_is_switched() {
        assert_eq!(hidden_decoding(vk::DriverId::MESA_RADV), None);
        assert_eq!(hidden_decoding(vk::DriverId::NVIDIA_PROPRIETARY), None);
    }

    #[test]
    fn values_are_read_as_mesa_reads_them() {
        assert!(names_decode("bindless, video-decode"), "among others");
        assert!(names_decode("all"), "all");
        assert!(!names_decode("video-encode"), "another word");
        assert!(!names_decode("video"), "part of the word");
        assert!(!names_decode(""), "empty");
    }
}
