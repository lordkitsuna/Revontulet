//! The step `formula`.

use revontulet::Clip;
use revontulet::FiltersExt;
use revontulet::Formula;
use revontulet::FramePick;
use revontulet::PlaneFormulas;

use crate::formula::reader;
use crate::given::Description;
use crate::given::Given;
use crate::setting::Choose;
use crate::setting::Clips;
use crate::setting::Setting;
use crate::setting_info::Choice;
use crate::setting_info::Input;
use crate::step_info::Apply;
use crate::step_info::StepInfo;

/// Most formulas have spaces, and so need quotes.
pub(crate) const STEP: StepInfo = StepInfo {
    name: "formula",
    group: "basics",
    about: "Makes each sample by a formula, such as `formula \"(film + clean) / 2\"`. Names that \
            `as` gave are the samples of those clips, and `clip` is the clip above.\n\
            Samples are numbers from 0 to 255, for all numbers of bits. U and V without colour are \
            128. In floats, black is 0 and white is 255.\n\
            There are `+ - * / %`, brackets, and `abs`, `sqrt`, `exp`, `log`, `sin`, `cos`, \
            `floor`, `round`, `trunc`, `pow(a, b)`, `min(a, b)`, `max(a, b)`, `median(a, b, c)` \
            and `clamp(a, least, most)`.\n\
            `if(a > b, 255, 0)` chooses. Comparisons are `> < >= <= == !=`, and `and`, `or` and \
            `not` put them together.\n\
            `film[-1, 2]` is the sample one column to the left and two rows down, and \
            `film[0, 0, -1]` that of the frame before.\n\
            `column`, `row`, `width`, `height` and `frame` are where the sample is, from 0, and how \
            large its plane is.",
    describe,
    apply: Apply::Filter(formula),
};

/// A formula as it is written. What it means depends on all clips.
struct Written(String);

/// Which planes a formula is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Planes {
    All,
    First,
    Second,
    Third,
    Colours,
}

fn describe(list: &mut Description) {
    list.needs::<Written>("formula", "What to make each sample of.");
    list.has(
        "planes",
        "Which planes it is for. The others stay as they are.",
        &Planes::All,
    );
    list.has(
        "clips",
        "Clips that the formula does not name yet, for the page in the browser. Files do not need \
         it.",
        &None::<Vec<Clip>>,
    );
}

fn formula(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut planes = Planes::All;
    given.set("planes", &mut planes)?;
    given.find::<Option<Vec<Clip>>>("clips")?;
    let Written(text) = given.need("formula")?;
    let found =
        reader::read(&text, given.clips()).map_err(|reason| format!("`formula`: {reason}"))?;
    let mut clips = Vec::with_capacity(found.clips.len());
    for (name, other) in found.names.iter().zip(found.clips) {
        clips.push(fitting(name, other, &clip, planes)?);
    }
    let formulas = planes.formulas(&found.formula);
    let made = clip.calculate(clips, &formulas);
    made.map_err(|error| error.to_string())
}

/// The other clip, if it goes with this one. A picture becomes as long.
fn fitting(name: &str, other: Clip, clip: &Clip, planes: Planes) -> Result<Clip, String> {
    let (own, wanted) = (other.info(), clip.info());
    for plane in (0..wanted.plane_count()).filter(|plane| planes.has(*plane)) {
        let Some(size) = own.plane_size(plane) else {
            return Err(format!(
                "`{name}` has no plane {}, but the formula is for that too. `planes=first` is for \
                 the first only",
                plane + 1
            ));
        };
        if Some(size) != wanted.plane_size(plane) {
            return Err(format!(
                "`{name}` has {} by {} pixels and the planes `{}`, but this clip has {} by {} and \
                 `{}`. Use `resize` or `convert` first",
                own.width,
                own.height,
                own.layout.show(),
                wanted.width,
                wanted.height,
                wanted.layout.show()
            ));
        }
    }
    let (count, wanted) = (own.frame_count, wanted.frame_count);
    if count == wanted {
        return Ok(other);
    }
    if count != 1 {
        return Err(format!(
            "`{name}` has {count} frames, but this clip has {wanted}"
        ));
    }
    let held = other.rearrange([], wanted, |_| FramePick::new(0, 0));
    held.map_err(|error| error.to_string())
}

impl Planes {
    fn has(self, plane: usize) -> bool {
        match self {
            Self::All => true,
            Self::First => plane == 0,
            Self::Second => plane == 1,
            Self::Third => plane == 2,
            Self::Colours => plane > 0,
        }
    }

    fn formulas(self, formula: &Formula) -> PlaneFormulas {
        PlaneFormulas::new([0, 1, 2].map(|plane| self.has(plane).then(|| formula.clone())))
    }
}

impl Choose for Planes {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "all",
            about: "",
        },
        Choice {
            name: "first",
            about: "The brightness, or red.",
        },
        Choice {
            name: "second",
            about: "U, or green.",
        },
        Choice {
            name: "third",
            about: "V, or blue.",
        },
        Choice {
            name: "colours",
            about: "The second and the third.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::All,
        Self::First,
        Self::Second,
        Self::Third,
        Self::Colours,
    ];

    fn place(&self) -> Option<usize> {
        Self::VALUES.iter().position(|value| value == self)
    }
}

impl Setting for Written {
    fn input() -> Input {
        Input::Formula
    }

    fn read(text: &str, _clips: &Clips) -> Result<Self, String> {
        Ok(Self(text.to_owned()))
    }

    fn show(&self) -> String {
        self.0.clone()
    }
}
