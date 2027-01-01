//! `Setting`: what can be read from a workflow file.

use std::any;
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::PathBuf;
use std::str::FromStr;

use revontulet::Clip;

use crate::setting_info::Choice;
use crate::setting_info::Input;
use crate::similar;

/// The clips that `as` gave a name.
pub(crate) type Clips = BTreeMap<String, Clip>;

/// A type that settings have.
pub(crate) trait Setting: Sized {
    fn input() -> Input;

    /// Reads it. Fails with what was expected.
    fn read(text: &str, clips: &Clips) -> Result<Self, String>;

    /// The text that gives this value.
    fn show(&self) -> String;
}

/// A type with a few values to choose from.
pub(crate) trait Choose: Sized + Clone + 'static {
    /// The names, and what they stand for.
    const CHOICES: &'static [Choice];
    const VALUES: &'static [Self];

    /// Which of `VALUES` it is. `None` if it is one that files cannot name.
    fn place(&self) -> Option<usize>;
}

impl<T: Choose> Setting for T {
    fn input() -> Input {
        Input::Choice(T::CHOICES)
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        let wanted = text.to_lowercase().replace('-', "_");
        let names = T::CHOICES.iter().map(|choice| choice.name);
        match names.clone().position(|name| name == wanted) {
            Some(place) => Ok(T::VALUES[place].clone()),
            None => Err(format!(
                "it is `{text}`, but takes {}{}",
                Self::input().describe(),
                similar::suggestion(text, names)
            )),
        }
    }

    fn show(&self) -> String {
        self.place().map_or_else(
            || "a value that files cannot name".to_owned(),
            |place| T::CHOICES[place].name.to_owned(),
        )
    }
}

fn number<T: FromStr>(text: &str, input: &Input) -> Result<T, String> {
    text.parse().map_err(|_| {
        // "a whole number" is true of 300 as well, where a `u8` is needed.
        let limits = match any::type_name::<T>() {
            "u8" => " from 0 to 255",
            "u16" => " from 0 to 65535",
            "i8" => " from -128 to 127",
            "usize" | "u32" => " that is not negative",
            _ => "",
        };
        format!("it is `{text}`, but takes {}{limits}", input.describe())
    })
}

macro_rules! numbers {
    ($input:expr, $($number:ty),*) => {$(
        impl Setting for $number {
            fn input() -> Input {
                $input
            }

            fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
                number(text, &$input)
            }

            fn show(&self) -> String {
                self.to_string()
            }
        }
    )*};
}

numbers!(Input::Number, f32, f64);
numbers!(Input::WholeNumber, u8, u16, u32, usize, i8, i64, isize);

impl Setting for bool {
    fn input() -> Input {
        Input::YesNo
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        match text.to_lowercase().as_str() {
            "yes" | "true" | "on" => Ok(true),
            "no" | "false" | "off" => Ok(false),
            _ => Err(format!("it is `{text}`, but takes yes or no")),
        }
    }

    fn show(&self) -> String {
        if *self { "yes" } else { "no" }.to_owned()
    }
}

impl Setting for String {
    fn input() -> Input {
        Input::Text
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        Ok(text.to_owned())
    }

    fn show(&self) -> String {
        self.clone()
    }
}

impl Setting for PathBuf {
    fn input() -> Input {
        Input::File
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        if text.is_empty() {
            return Err("it is empty, but takes a file".to_owned());
        }
        Ok(text.into())
    }

    fn show(&self) -> String {
        self.display().to_string()
    }
}

impl Setting for Clip {
    fn input() -> Input {
        Input::Clip
    }

    fn read(text: &str, clips: &Clips) -> Result<Self, String> {
        clips.get(text).cloned().ok_or_else(|| {
            let names = clips.keys().map(String::as_str);
            format!(
                "no clip above is named `{text}`{}. A line with `as {text}` gives the clip above \
                 it that name",
                similar::suggestion(text, names)
            )
        })
    }

    fn show(&self) -> String {
        "a clip".to_owned()
    }
}

impl<T: Setting> Setting for Option<T> {
    fn input() -> Input {
        Input::OrNone(Box::new(T::input()))
    }

    fn read(text: &str, clips: &Clips) -> Result<Self, String> {
        if text == "none" {
            return Ok(None);
        }
        T::read(text, clips).map(Some)
    }

    fn show(&self) -> String {
        self.as_ref().map_or_else(|| "none".to_owned(), T::show)
    }
}

impl<T: Setting> Setting for Vec<T> {
    fn input() -> Input {
        Input::List(Box::new(T::input()))
    }

    fn read(text: &str, clips: &Clips) -> Result<Self, String> {
        text.split(',')
            .map(|part| T::read(part.trim(), clips))
            .collect()
    }

    fn show(&self) -> String {
        show_all(self)
    }
}

impl<T: Setting, const N: usize> Setting for [T; N] {
    fn input() -> Input {
        Input::List(Box::new(T::input()))
    }

    fn read(text: &str, clips: &Clips) -> Result<Self, String> {
        let values = Vec::<T>::read(text, clips)?;
        let count = values.len();
        Self::try_from(values)
            .map_err(|_| format!("it has {count} values, but takes {N} with commas between"))
    }

    fn show(&self) -> String {
        show_all(self)
    }
}

fn show_all<T: Setting>(values: &[T]) -> String {
    let values: Vec<String> = values.iter().map(T::show).collect();
    values.join(",")
}

impl<T: Setting> Setting for Range<T> {
    fn input() -> Input {
        Input::Range
    }

    fn read(text: &str, clips: &Clips) -> Result<Self, String> {
        let Some((start, end)) = text.split_once("..") else {
            return Err(format!(
                "it is `{text}`, but takes {}",
                Self::input().describe()
            ));
        };
        Ok(T::read(start, clips)?..T::read(end, clips)?)
    }

    fn show(&self) -> String {
        format!("{}..{}", self.start.show(), self.end.show())
    }
}
