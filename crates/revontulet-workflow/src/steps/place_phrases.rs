//! Settings that say where something is, or what enlarges the picture.

use revontulet_descale::DescaleArea;
use revontulet_doubling::Eedi2Settings;
use revontulet_doubling::Enlarger;
use revontulet_doubling::Nnedi3Settings;
use revontulet_doubling::SangnomSettings;
use revontulet_grain::DebandSlopes;
use revontulet_scripts::Doubler;
use revontulet_scripts::EdgeLine;

use crate::setting::Clips;
use crate::setting::Setting;
use crate::setting_info::Input;
use crate::steps::phrases;

impl Setting for Enlarger {
    fn input() -> Input {
        Input::Phrase("nnedi3, eedi2 or sangnom, each with its usual settings")
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        match text {
            "nnedi3" => Ok(Self::Nnedi3(Nnedi3Settings::default())),
            "eedi2" => Ok(Self::Eedi2(Eedi2Settings::default())),
            "sangnom" => Ok(Self::Sangnom(SangnomSettings::default())),
            _ => Err(phrases::unfit::<Self>(text)),
        }
    }

    fn show(&self) -> String {
        match self {
            Self::Nnedi3(_) => "nnedi3".to_owned(),
            Self::Eedi2(_) => "eedi2".to_owned(),
            Self::Sangnom(_) => "sangnom".to_owned(),
            _ => "a value that files cannot name".to_owned(),
        }
    }
}

impl Setting for Doubler {
    fn input() -> Input {
        Enlarger::input()
    }

    fn read(text: &str, clips: &Clips) -> Result<Self, String> {
        Enlarger::read(text, clips).map(Self::AlongEdges)
    }

    fn show(&self) -> String {
        match self {
            Self::AlongEdges(enlarger) => enlarger.show(),
            _ => "a value that files cannot name".to_owned(),
        }
    }
}

impl Setting for DescaleArea {
    fn input() -> Input {
        Input::Phrase("left:top:width:height, such as 0.5:0:1280:720, which can have fractions")
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        phrases::numbers(text)
            .map(|[left, top, width, height]| Self::new(left, top, width, height))
            .ok_or_else(|| phrases::unfit::<Self>(text))
    }

    fn show(&self) -> String {
        format!("{}:{}:{}:{}", self.left, self.top, self.width, self.height)
    }
}

impl Setting for DebandSlopes {
    fn input() -> Input {
        Input::Phrase(
            "boost:angle, such as 1.5:27: what to multiply the limits by, and by how many degrees \
             the directions may differ",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let [boost, most_angle] =
            phrases::numbers(text).ok_or_else(|| phrases::unfit::<Self>(text))?;
        let mut slopes = Self::default();
        slopes.boost = boost;
        slopes.most_angle = most_angle;
        Ok(slopes)
    }

    fn show(&self) -> String {
        format!("{}:{}", self.boost, self.most_angle)
    }
}

impl Setting for EdgeLine {
    fn input() -> Input {
        Input::Phrase(
            "line:brighter, such as 0:10 to make the first one brighter by 10 %, or -1:-5 to make the \
             last one darker by 5 %",
        )
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let read = text.split_once(':').and_then(|(line, brighter)| {
            Some(Self::new(line.parse().ok()?, brighter.parse().ok()?))
        });
        read.ok_or_else(|| phrases::unfit::<Self>(text))
    }

    fn show(&self) -> String {
        if self.planes.is_some() {
            return "a value that files cannot name".to_owned();
        }
        format!("{}:{}", self.line, self.brighter)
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
        for text in ["nnedi3", "eedi2", "sangnom"] {
            assert_eq!(read::<Enlarger>(text).as_deref(), Ok(text), "enlarger");
            assert_eq!(read::<Doubler>(text).as_deref(), Ok(text), "doubler");
        }
        let area = "0.5:-1:1280:720.25";
        assert_eq!(read::<DescaleArea>(area).as_deref(), Ok(area), "area");
        assert_eq!(
            read::<DebandSlopes>("2:30").as_deref(),
            Ok("2:30"),
            "slopes"
        );
        let lines = "0:10,-1:-5.5";
        assert_eq!(read::<Vec<EdgeLine>>(lines).as_deref(), Ok(lines), "lines");
    }

    #[test]
    fn what_is_missing_or_too_much_is_told() {
        assert!(read::<Enlarger>("artcnn").is_err(), "it needs a file");
        assert!(read::<DescaleArea>("0:0:1280").is_err(), "no height");
        assert!(read::<DebandSlopes>("2").is_err(), "no angle");
        for text in ["", "0", "1.5:10", "0:10:1", "0:10,"] {
            let told = read::<Vec<EdgeLine>>(text).expect_err("it is wrong");
            assert!(told.contains("line:brighter"), "{text}: {told}");
        }
    }
}
