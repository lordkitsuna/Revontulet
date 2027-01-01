//! Settings of `dfttest` and `compress_blocks` that are a word with numbers behind it.

use revontulet_frequency::BlockCodec;
use revontulet_frequency::DfttestRule;
use revontulet_frequency::DfttestSigma;
use revontulet_frequency::DfttestSigmaPoint;

use crate::setting::Clips;
use crate::setting::Setting;
use crate::setting_info::Input;
use crate::steps::phrases;

impl Setting for DfttestRule {
    fn input() -> Input {
        Input::Phrase(
            "wiener:1 (weakens by how much is noise; below 1 it removes less), threshold (removes \
             what is weaker than sigma), multiply (all by sigma), multiply_range:10:500:1 (what is \
             from 10 to 500 by sigma, and all else by 1) or enhance:10:500 (makes what is between \
             them strong)",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let (word, rest) = text.split_once(':').unwrap_or((text, ""));
        let read = match word {
            "wiener" => phrases::numbers(rest).map(|[power]| Self::wiener(power)),
            "threshold" if word == text => Some(Self::Threshold),
            "multiply" if word == text => Some(Self::Multiply),
            "multiply_range" => phrases::numbers(rest)
                .map(|[least, most, outside]| Self::multiply_range(least, most, outside)),
            "enhance" => phrases::numbers(rest).map(|[least, most]| Self::enhance(least, most)),
            _ => None,
        };
        read.ok_or_else(|| phrases::unfit::<Self>(text))
    }

    fn show(&self) -> String {
        match self {
            Self::Wiener { power, .. } => format!("wiener:{power}"),
            Self::Threshold => "threshold".to_owned(),
            Self::Multiply => "multiply".to_owned(),
            Self::MultiplyRange {
                least,
                most,
                outside,
                ..
            } => format!("multiply_range:{least}:{most}:{outside}"),
            Self::Enhance { least, most, .. } => format!("enhance:{least}:{most}"),
            _ => "a value that files cannot name".to_owned(),
        }
    }
}

impl Setting for DfttestSigma {
    fn input() -> Input {
        Input::Phrase(
            "a number for all, or points from 0 (what is flat and still) to 1 (the finest details) \
             with the strength there, such as 0:2,0.5:8,1:12",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let read = if text.contains(':') {
            let point = |text| {
                phrases::numbers(text)
                    .map(|[frequency, sigma]| DfttestSigmaPoint::new(frequency, sigma))
            };
            let points: Option<Vec<DfttestSigmaPoint>> =
                text.split(',').map(str::trim).map(point).collect();
            points.map(Self::Radial)
        } else {
            text.parse().ok().map(Self::Same)
        };
        read.ok_or_else(|| phrases::unfit::<Self>(text))
    }

    fn show(&self) -> String {
        match self {
            Self::Same(sigma) => sigma.to_string(),
            Self::Radial(points) => {
                let points = points.iter();
                let points = points.map(|point| format!("{}:{}", point.frequency, point.sigma));
                points.collect::<Vec<String>>().join(",")
            }
            _ => "a value that files cannot name".to_owned(),
        }
    }
}

impl Setting for BlockCodec {
    fn input() -> Input {
        Input::Phrase(
            "mpeg2:8 (from 1 to 31, and more is worse), mpeg2:8:10 (with 8 to 11 bits for the mean \
             of a block) or jpeg:50 (from 1 to 100, and more is better)",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let (word, rest) = text.split_once(':').unwrap_or((text, ""));
        let read = match word {
            "mpeg2" => phrases::numbers(rest)
                .map(|[scale]| Self::mpeg2(scale))
                .or_else(|| {
                    let numbers = phrases::numbers(rest);
                    numbers.map(|[scale, bits]| Self::mpeg2_with_mean_bits(scale, bits))
                }),
            "jpeg" => phrases::numbers(rest).map(|[quality]| Self::jpeg(quality)),
            _ => None,
        };
        read.ok_or_else(|| phrases::unfit::<Self>(text))
    }

    fn show(&self) -> String {
        match *self {
            Self::Jpeg { quality, .. } => format!("jpeg:{quality}"),
            Self::Mpeg2 {
                scale, mean_bits, ..
            } => {
                if *self == Self::mpeg2(scale) {
                    format!("mpeg2:{scale}")
                } else {
                    format!("mpeg2:{scale}:{mean_bits}")
                }
            }
            _ => "a value that files cannot name".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read<T: Setting>(text: &str) -> Result<String, String> {
        T::read(text, &Clips::new()).map(|value| value.show())
    }

    #[test]
    fn what_is_shown_can_be_read() {
        for text in [
            "wiener:1",
            "threshold",
            "multiply",
            "multiply_range:10:500:1",
            "enhance:10:500",
        ] {
            assert_eq!(read::<DfttestRule>(text).as_deref(), Ok(text), "rule");
        }
        for text in ["8", "0:2,0.5:8,1:12"] {
            assert_eq!(read::<DfttestSigma>(text).as_deref(), Ok(text), "sigma");
        }
        for text in ["mpeg2:8", "mpeg2:8:10", "jpeg:50"] {
            assert_eq!(read::<BlockCodec>(text).as_deref(), Ok(text), "codec");
        }
    }

    #[test]
    fn what_is_missing_or_too_much_is_told() {
        for text in [
            "",
            "wiener",
            "threshold:1",
            "multiply_range:1:2",
            "enhance:1",
        ] {
            let told = read::<DfttestRule>(text).expect_err("it is wrong");
            assert!(told.contains("wiener:1"), "{text}: {told}");
        }
        for text in ["", "strong", "0:1,2", "0:1:2", "0:1,"] {
            assert!(read::<DfttestSigma>(text).is_err(), "{text}");
        }
        for text in ["mpeg2", "mpeg2:300", "mpeg2:1:8:1", "jpeg:1:2", "png:1"] {
            assert!(read::<BlockCodec>(text).is_err(), "{text}");
        }
    }
}
