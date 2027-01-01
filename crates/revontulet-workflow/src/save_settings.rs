//! `SaveSettings`: what `save` can be told.

use std::path::PathBuf;

use crate::given::Description;
use crate::given::Given;
use crate::setting::Choose;
use crate::setting_info::Choice;
use crate::similar;

/// The endings of files that hold video.
const CONTAINERS: [&str; 8] = ["mkv", "mp4", "m4v", "mov", "webm", "avi", "ts", "nut"];

/// The presets of x264 and x265.
const SPEEDS: [&str; 10] = [
    "ultrafast",
    "superfast",
    "veryfast",
    "faster",
    "fast",
    "medium",
    "slow",
    "slower",
    "veryslow",
    "placebo",
];

/// How to encode.
#[derive(Clone, Debug)]
pub(crate) struct SaveSettings {
    pub(crate) codec: Codec,
    pub(crate) quality: Option<u8>,
    pub(crate) speed: Option<String>,
    pub(crate) audio: String,
    pub(crate) overwrite: bool,
}

impl Default for SaveSettings {
    fn default() -> Self {
        Self {
            codec: Codec::X264,
            quality: None,
            speed: None,
            audio: "copy".to_owned(),
            overwrite: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Codec {
    X264,
    X265,
    Av1,
    Ffv1,
}

impl Choose for Codec {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "x264",
            about: "H.264, which plays everywhere.",
        },
        Choice {
            name: "x265",
            about: "HEVC: smaller, and for HDR.",
        },
        Choice {
            name: "av1",
            about: "Smaller still, with SVT-AV1.",
        },
        Choice {
            name: "ffv1",
            about: "Loses nothing. Large files, to work on further.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::X264, Self::X265, Self::Av1, Self::Ffv1];

    fn place(&self) -> Option<usize> {
        Self::VALUES.iter().position(|codec| codec == self)
    }
}

impl SaveSettings {
    pub(crate) fn describe(&self, list: &mut Description) {
        list.needs::<PathBuf>(
            "file",
            "Where to save it, from the workflow file. Its ending says the container, such as mkv \
             or mp4.",
        );
        list.has("codec", "How to encode the video.", &self.codec);
        list.has(
            "quality",
            "Lower is better and larger. About 18 for x264, 20 for x265 and 25 for av1 is hard to \
             tell from the original. None takes what the encoder does by itself.",
            &self.quality,
        );
        list.has(
            "speed",
            "The encoder's preset: such as `slow` for x264 and x265, or 0 to 13 for av1.",
            &self.speed,
        );
        list.has(
            "audio",
            "`copy` takes the sound of the opened file, `none` leaves it out, and a file's name \
             takes the sound of that.",
            &self.audio,
        );
        list.has(
            "overwrite",
            "Whether to replace a file that is there already.",
            &self.overwrite,
        );
    }

    pub(crate) fn read(given: &mut Given<'_>) -> Result<(PathBuf, Self), String> {
        let mut settings = Self::default();
        given.set("codec", &mut settings.codec)?;
        given.set("quality", &mut settings.quality)?;
        given.set("speed", &mut settings.speed)?;
        given.set("audio", &mut settings.audio)?;
        given.set("overwrite", &mut settings.overwrite)?;
        let file: PathBuf = given.need("file")?;
        settings.check()?;
        let ending = file
            .extension()
            .map(|ending| ending.to_string_lossy().to_lowercase());
        let Some(ending) = ending else {
            return Err("the file needs an ending, such as .mkv".to_owned());
        };
        if !CONTAINERS.contains(&ending.as_str()) {
            let containers = CONTAINERS.join(", ");
            return Err(format!(
                "no video is saved as `.{ending}`, but as one of {containers}"
            ));
        }
        Ok((file, settings))
    }

    /// Finds what the encoder would refuse, which it does only when it starts.
    fn check(&self) -> Result<(), String> {
        let best_to_worst = match self.codec {
            Codec::X264 | Codec::X265 => 0..=51,
            Codec::Av1 => 1..=63,
            Codec::Ffv1 if self.quality.is_some() || self.speed.is_some() => {
                let reason = "ffv1 loses nothing, so it has no `quality` and no `speed`";
                return Err(reason.to_owned());
            }
            Codec::Ffv1 => return Ok(()),
        };
        if let Some(quality) = self.quality
            && !best_to_worst.contains(&quality)
        {
            let (best, worst) = best_to_worst.into_inner();
            return Err(format!(
                "`quality`: it is {quality}, but goes from {best} to {worst}"
            ));
        }
        let Some(speed) = &self.speed else {
            return Ok(());
        };
        if self.codec == Codec::Av1 {
            return match speed.parse::<u8>() {
                Ok(0..=13) => Ok(()),
                _ => Err(format!(
                    "`speed`: it is `{speed}`, but goes from 0 to 13 for av1"
                )),
            };
        }
        if SPEEDS.contains(&speed.as_str()) {
            return Ok(());
        }
        Err(format!(
            "`speed`: it is `{speed}`, but takes one of {}{}",
            SPEEDS.join(", "),
            similar::suggestion(speed, SPEEDS.iter().copied())
        ))
    }
}
