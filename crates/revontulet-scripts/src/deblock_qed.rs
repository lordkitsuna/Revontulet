//! Removing the edges of blocks of 8x8 samples, and what they left inside the blocks. After
//! `deblock_qed` of vs-jetpack (MIT), whose idea is Didée's.

use revontulet_api::Clip;
use revontulet_api::Error;
use revontulet_api::PlaneLayout;
use revontulet_api::Result;
use revontulet_edges::DeblockSettings;
use revontulet_edges::EdgesExt;
use revontulet_filters::FiltersExt;
use revontulet_filters::Formula;
use revontulet_filters::PlaneFormulas;
use revontulet_frequency::DctFilterSettings;
use revontulet_frequency::FrequencyExt;

use crate::floats;

/// Rows and columns of a block.
const SIZE: f32 = 8.0;

/// How [`deblock_qed`](crate::ScriptsExt::deblock_qed) works.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct DeblockQedSettings {
    /// How to filter the outermost samples of each block. By default with a strength of 24 and offsets
    /// of 1 and 2.
    pub borders: DeblockSettings,
    /// A second way to filter, by default stronger. Only the slow part of what it changes at the borders
    /// of a block is carried into it. By default with a strength of 26 and offsets of 1 and 2.
    pub insides: DeblockSettings,
    /// What happens to U and V. This alone decides about them: `filters_chroma` of `borders` and
    /// `insides` has to stay on. [`DeblockedColours::LikeBrightness`] by default.
    pub colours: DeblockedColours,
}

/// How [`deblock_qed`](crate::ScriptsExt::deblock_qed) treats U and V. Grey clips and RGB
/// have none, so all planes are filtered like the brightness.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum DeblockedColours {
    /// Like the brightness.
    #[default]
    LikeBrightness,
    /// With `borders` alone, everywhere.
    LikeBorders,
    /// With `insides` alone, everywhere, which is stronger by default.
    LikeInsides,
    /// They stay as they are.
    Untouched,
}

impl Default for DeblockQedSettings {
    fn default() -> Self {
        let mut borders = DeblockSettings::default();
        borders.strength = 24;
        borders.alpha_offset = 1;
        borders.beta_offset = 2;
        let mut insides = borders.clone();
        insides.strength = 26;
        Self {
            borders,
            insides,
            colours: DeblockedColours::default(),
        }
    }
}

pub(crate) fn deblock_qed(clip: Clip, settings: &DeblockQedSettings) -> Result<Clip> {
    for (argument, way) in [
        ("borders.filters_chroma", &settings.borders),
        ("insides.filters_chroma", &settings.insides),
    ] {
        if !way.filters_chroma {
            let reason = "leave it on: `colours` decides about U and V";
            return Err(Error::invalid_argument("deblock_qed", argument, reason));
        }
    }
    let colours = match clip.info().layout {
        PlaneLayout::Grey | PlaneLayout::Rgb => DeblockedColours::LikeBrightness,
        _ => settings.colours,
    };
    let is_alike = colours == DeblockedColours::LikeBrightness;
    let deblocked = |mut settings: DeblockSettings, alone: DeblockedColours| {
        settings.filters_chroma = is_alike || colours == alone;
        clip.clone().deblock(&settings)
    };
    let normal = deblocked(settings.borders.clone(), DeblockedColours::LikeBorders)?;
    let strong = deblocked(settings.insides.clone(), DeblockedColours::LikeInsides)?;
    let formulas = |formula| {
        if is_alike {
            PlaneFormulas::all(formula)
        } else {
            PlaneFormulas::first(formula)
        }
    };
    let changed = Formula::clip(2) - Formula::clip(1);
    let changed = for_borders(changed, 0.0);
    let mut slow = DctFilterSettings::default();
    slow.factors = [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    slow.planes = [true, is_alike, is_alike];
    let change = floats::format_of(clip.clone())?
        .calculate([clip.clone(), strong.clone()], &formulas(changed))?
        .dct_filter(&slow)?;
    let [sample, normal_sample, change_sample] = [1, 2, 3].map(Formula::clip);
    let result = for_borders(normal_sample, sample + change_sample);
    // This has the U and V to keep.
    let colours_from = match colours {
        DeblockedColours::LikeBorders => normal.clone(),
        DeblockedColours::LikeInsides => strong,
        _ => clip.clone(),
    };
    colours_from.calculate([clip, normal, change], &formulas(result))
}

/// One number for the outermost samples of each block, and another for those inside.
fn for_borders(at_borders: impl Into<Formula>, inside: impl Into<Formula>) -> Formula {
    let at_borders = at_borders.into();
    let mut chosen = inside.into();
    for place in [Formula::column(), Formula::row()] {
        let in_block = &place - (&place / SIZE).floor() * SIZE;
        // 0 or 7, which are the farthest from the middle.
        let is_outermost = (in_block - (SIZE - 1.0) / 2.0).abs().is_above(3.0);
        chosen = is_outermost.choose(&at_borders, chosen);
    }
    chosen
}
