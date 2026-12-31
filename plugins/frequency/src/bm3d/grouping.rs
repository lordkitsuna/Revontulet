//! What the filters that remove noise from groups of alike blocks have in common.

use revontulet_api::Clip;
use revontulet_api::Result;

use super::added_up;
use super::groups;
use super::settings::Bm3dSettings;

/// How to remove noise from a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Removal {
    /// By weakening frequencies.
    Frequencies,
    /// By making the blocks more alike: see [`low_rank`](super::low_rank).
    LowRank(LowRank),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LowRank {
    /// Whether to set the mean of the blocks aside first.
    pub keeps_mean: bool,
    /// Whether groups that became simpler count more.
    pub weighs_groups: bool,
}

/// A filter that works on groups.
#[derive(Clone, Debug)]
pub(crate) struct Grouping {
    /// What users call it.
    pub name: &'static str,
    /// What it shares with `bm3d`, whose settings these are.
    pub settings: Bm3dSettings,
    pub removal: Removal,
}

impl Grouping {
    /// Whether the basic clip tells how much is noise, and not only which blocks are alike.
    pub(crate) fn weakens_by_basic(&self) -> bool {
        self.removal == Removal::Frequencies && self.settings.basic.is_some()
    }

    pub(crate) fn filter(&self, clip: Clip) -> Result<Clip> {
        clip.info().validate()?;
        let least_range = match self.removal {
            Removal::Frequencies => 1,
            // With less, blocks at the edges have too few others around them.
            Removal::LowRank(_) => 2,
        };
        self.settings.check(self.name, &clip, least_range)?;
        let groups = groups::groups(clip.clone(), self)?;
        Ok(added_up::added_up(clip, groups, self))
    }
}
