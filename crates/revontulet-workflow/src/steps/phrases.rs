//! Settings that are a word, some with numbers behind it, such as `gaussian:1.5`.

use std::str::FromStr;

use revontulet::Blur;
use revontulet::FieldOrder;
use revontulet::Rational;
use revontulet_colour::ToneCurve;
use revontulet_doubling::FilledRows;
use revontulet_doubling::KeptField;
use revontulet_motion::InterpolateRate;
use revontulet_motion::MotionMaskKind;
use revontulet_networks::RifeRate;

use crate::setting::Choose;
use crate::setting::Clips;
use crate::setting::Setting;
use crate::setting_info::Choice;
use crate::setting_info::Input;

/// The numbers behind a word, all of which have to be there.
pub(super) fn numbers<T: FromStr, const N: usize>(text: &str) -> Option<[T; N]> {
    let numbers: Option<Vec<T>> = text.split(':').map(|one| one.parse().ok()).collect();
    numbers?.try_into().ok()
}

/// What is wrong with a text that no value has.
pub(super) fn unfit<T: Setting>(text: &str) -> String {
    format!("it is `{text}`, but takes {}", T::input().describe())
}

impl Setting for Blur {
    fn input() -> Input {
        Input::Phrase(
            "gaussian:1.5 for a bell curve of that width, mean:2 for an even mean of so many \
             samples to each side, binomial:1 for a soft one, or none",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let (word, rest) = text.split_once(':').unwrap_or((text, ""));
        let read = match word {
            "none" if word == text => Some(Self::None),
            "gaussian" => numbers(rest).map(|[deviation]| Self::Gaussian(deviation)),
            "mean" => numbers(rest).map(|[reach]| Self::Mean(reach)),
            "binomial" => numbers(rest).map(|[reach]| Self::Binomial(reach)),
            _ => None,
        };
        read.ok_or_else(|| unfit::<Self>(text))
    }

    fn show(&self) -> String {
        match self {
            Self::None => "none".to_owned(),
            Self::Gaussian(deviation) => format!("gaussian:{deviation}"),
            Self::Mean(reach) => format!("mean:{reach}"),
            Self::Binomial(reach) => format!("binomial:{reach}"),
            _ => "a value that files cannot name".to_owned(),
        }
    }
}

impl Setting for ToneCurve {
    fn input() -> Input {
        Input::Phrase(
            "mobius:4.9:0.3 (the peak, and up to where nothing changes), reinhard:4.9:0.5 (the \
             peak, and how bright the middle gets) or hable:11.2 (the peak)",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let (word, rest) = text.split_once(':').unwrap_or((text, ""));
        let read = match word {
            "hable" => numbers(rest).map(|[peak]| Self::hable(peak)),
            "mobius" => numbers(rest).map(|[peak, until]| Self::mobius(peak, until)),
            "reinhard" => numbers(rest).map(|[peak, contrast]| Self::reinhard(peak, contrast)),
            _ => None,
        };
        read.ok_or_else(|| unfit::<Self>(text))
    }

    fn show(&self) -> String {
        match self {
            Self::Hable { peak, .. } => format!("hable:{peak}"),
            Self::Mobius {
                peak, linear_until, ..
            } => format!("mobius:{peak}:{linear_until}"),
            Self::Reinhard { peak, contrast, .. } => format!("reinhard:{peak}:{contrast}"),
            _ => "a value that files cannot name".to_owned(),
        }
    }
}

/// Two plugins have such a type, as neither can use that of the other.
macro_rules! read_rate {
    ($rate:ty) => {
        impl Setting for $rate {
            fn input() -> Input {
                Input::Phrase(
                    "2x for twice as many frames, or frames a second, such as 60 or 60000/1001",
                )
            }

            fn read(text: &str, clips: &Clips) -> Result<Self, String> {
                let read = match text.strip_suffix('x') {
                    Some(times) => Rational::read(times, clips).map(Self::Times),
                    None => Rational::read(text, clips).map(Self::Exactly),
                };
                read.map_err(|_| unfit::<Self>(text))
            }

            fn show(&self) -> String {
                match self {
                    Self::Times(times) => format!("{}x", times.show()),
                    Self::Exactly(rate) => rate.show(),
                    _ => "a value that files cannot name".to_owned(),
                }
            }
        }
    };
}

read_rate!(InterpolateRate);
read_rate!(RifeRate);

impl Setting for MotionMaskKind {
    fn input() -> Input {
        Input::Phrase(
            "length:100 (how far things move, with white at so many samples), difference:400 \
             (how much they changed, added up over 64 samples in steps of 8-bit video), \
             covered:0.5 (where one thing covers another, as a share of the way from one block to \
             the next), or other_scene",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let (word, rest) = text.split_once(':').unwrap_or((text, ""));
        let read = match word {
            "other_scene" if word == text => Some(Self::OtherScene),
            "length" => numbers(rest).map(|[white]| Self::Length(white)),
            "difference" => numbers(rest).map(|[white]| Self::Difference(white)),
            "covered" => numbers(rest).map(|[white]| Self::Covered(white)),
            _ => None,
        };
        read.ok_or_else(|| unfit::<Self>(text))
    }

    fn show(&self) -> String {
        match self {
            Self::Length(white) => format!("length:{white}"),
            Self::Difference(white) => format!("difference:{white}"),
            Self::Covered(white) => format!("covered:{white}"),
            Self::OtherScene => "other_scene".to_owned(),
            _ => "a value that files cannot name".to_owned(),
        }
    }
}

impl Choose for FilledRows {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "deinterlace",
            about: "Makes the second field of each interlaced frame anew. Half of the moments are \
                    lost.",
        },
        Choice {
            name: "deinterlace_double",
            about: "Makes a whole frame of each field, so twice as many.",
        },
        Choice {
            name: "keep_top",
            about: "Keeps the rows 0, 2, 4 and so on, and makes the others anew. Smooths jagged \
                    edges.",
        },
        Choice {
            name: "keep_bottom",
            about: "Keeps the rows 1, 3, 5 and so on, and makes the others anew.",
        },
        Choice {
            name: "twice_height",
            about: "Makes the picture twice as high. It moves up by a quarter of a row, which \
                    `enlarge` corrects.",
        },
        Choice {
            name: "twice_width",
            about: "Makes the picture twice as wide. It moves left by a quarter of a column.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::of_first_fields(FieldOrder::Unspecified),
        Self::of_both_fields(FieldOrder::Unspecified),
        Self::replaced(KeptField::Top, [true; 3]),
        Self::replaced(KeptField::Bottom, [true; 3]),
        Self::Doubled(KeptField::Top),
        Self::DoubledWidth(KeptField::Top),
    ];

    fn place(&self) -> Option<usize> {
        Self::VALUES.iter().position(|value| value == self)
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
        for text in ["none", "gaussian:1.5", "mean:2", "binomial:1"] {
            assert_eq!(read::<Blur>(text).as_deref(), Ok(text), "blur");
        }
        for text in ["hable:11.2", "mobius:4.9:0.3", "reinhard:4.9:0.5"] {
            assert_eq!(read::<ToneCurve>(text).as_deref(), Ok(text), "curve");
        }
        for text in ["length:100", "difference:400", "covered:0.5", "other_scene"] {
            assert_eq!(read::<MotionMaskKind>(text).as_deref(), Ok(text), "mask");
        }
        for text in ["2x", "5/2x", "60", "60000/1001"] {
            assert_eq!(read::<InterpolateRate>(text).as_deref(), Ok(text), "rate");
            assert_eq!(read::<RifeRate>(text).as_deref(), Ok(text), "rate");
        }
    }

    #[test]
    fn what_is_missing_or_too_much_is_told() {
        for text in [
            "",
            "gaussian",
            "gaussian:",
            "mean:1.5",
            "mean:1:2",
            "mean:-1",
            "none:1",
        ] {
            let told = read::<Blur>(text).expect_err("it is wrong");
            assert!(told.contains("gaussian:1.5"), "{text}: {told}");
        }
        for text in ["hable", "mobius:4.9", "reinhard:1:2:3"] {
            assert!(read::<ToneCurve>(text).is_err(), "{text}");
        }
        for text in ["x", "twice", "1/0"] {
            assert!(read::<InterpolateRate>(text).is_err(), "{text}");
        }
    }
}
