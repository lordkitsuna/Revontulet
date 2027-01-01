//! Settings of `hdr_to_sdr` that are a word with a number behind it.

use revontulet_colour::HdrBrightness;
use revontulet_colour::HdrToneCurve;

use crate::setting::Clips;
use crate::setting::Setting;
use crate::setting_info::Input;
use crate::steps::phrases;

impl Setting for HdrBrightness {
    fn input() -> Input {
        Input::Phrase(
            "measured:20 to measure each frame and so many before it, or fixed:1000 for that many \
             candela per square metre in all frames",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let (word, rest) = text.split_once(':').unwrap_or((text, ""));
        let read = match word {
            "measured" => phrases::numbers(rest).map(|[before]| Self::measured(before)),
            "fixed" => phrases::numbers(rest).map(|[peak]| Self::fixed(peak)),
            _ => None,
        };
        read.ok_or_else(|| phrases::unfit::<Self>(text))
    }

    fn show(&self) -> String {
        match self {
            Self::Measured { frames_before, .. } => format!("measured:{frames_before}"),
            Self::Fixed { peak, .. } => format!("fixed:{peak}"),
            _ => "a value that files cannot name".to_owned(),
        }
    }
}

impl Setting for HdrToneCurve {
    fn input() -> Input {
        Input::Phrase(
            "spline:0.5 (the contrast of the middle; best for most videos), bt2390:1 (with more, it \
             squeezes from a darker point on), bt2446a (for broadcasts), st2094_10 (simpler than \
             spline), reinhard:0.5 (how bright the middle gets), mobius:0.3 or gamma:0.3 (up to where \
             nothing changes, with 1 as white), hable (like film, and dark), linear:1 (only \
             multiplies) or clip (cuts off what is too bright)",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let (word, rest) = text.split_once(':').unwrap_or((text, ""));
        let number = || phrases::numbers(rest).map(|[number]: [f32; 1]| number);
        let read = match word {
            "spline" => number().map(Self::spline),
            "bt2390" => number().map(Self::bt2390),
            "reinhard" => number().map(Self::reinhard),
            "mobius" => number().map(Self::mobius),
            "gamma" => number().map(Self::gamma),
            "linear" => number().map(Self::linear),
            _ => match text {
                "bt2446a" => Some(Self::Bt2446a),
                "st2094_10" => Some(Self::St2094_10),
                "hable" => Some(Self::Hable),
                "clip" => Some(Self::Clip),
                _ => None,
            },
        };
        read.ok_or_else(|| phrases::unfit::<Self>(text))
    }

    fn show(&self) -> String {
        match self {
            Self::Spline { contrast, .. } => format!("spline:{contrast}"),
            Self::Bt2390 { knee_offset, .. } => format!("bt2390:{knee_offset}"),
            Self::Bt2446a => "bt2446a".to_owned(),
            Self::St2094_10 => "st2094_10".to_owned(),
            Self::Reinhard { contrast, .. } => format!("reinhard:{contrast}"),
            Self::Mobius { linear_until, .. } => format!("mobius:{linear_until}"),
            Self::Hable => "hable".to_owned(),
            Self::Gamma { linear_until, .. } => format!("gamma:{linear_until}"),
            Self::Linear { exposure, .. } => format!("linear:{exposure}"),
            Self::Clip => "clip".to_owned(),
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
        for text in ["measured:20", "fixed:1000"] {
            assert_eq!(
                read::<HdrBrightness>(text).as_deref(),
                Ok(text),
                "brightness"
            );
        }
        for text in [
            "spline:0.5",
            "bt2390:1",
            "bt2446a",
            "st2094_10",
            "reinhard:0.4",
            "mobius:0.3",
            "hable",
            "gamma:0.2",
            "linear:1.5",
            "clip",
        ] {
            assert_eq!(read::<HdrToneCurve>(text).as_deref(), Ok(text), "curve");
        }
    }

    #[test]
    fn what_is_missing_or_too_much_is_told() {
        for text in [
            "",
            "spline",
            "spline:",
            "spline:1:2",
            "hable:1",
            "clip:",
            "film",
        ] {
            let told = read::<HdrToneCurve>(text).expect_err("it is wrong");
            assert!(told.contains("spline:0.5"), "{text}: {told}");
        }
        for text in ["measured", "measured:-1", "measured:1.5", "1000"] {
            assert!(read::<HdrBrightness>(text).is_err(), "{text}");
        }
    }
}
