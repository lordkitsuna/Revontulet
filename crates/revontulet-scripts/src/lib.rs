//! Filters that are put together from the built-in ones and from plugins.
//!
//! ```no_run
//! use revontulet_api::FieldOrder;
//! use revontulet_scripts::QtgmcSettings;
//! use revontulet_scripts::ScriptsExt;
//!
//! # fn deinterlace(clip: revontulet_api::Clip) -> revontulet_api::Result<()> {
//! let smooth = clip.qtgmc(FieldOrder::TopFirst, &QtgmcSettings::default())?;
//! # Ok(())
//! # }
//! ```

#![forbid(unsafe_code)]
#![warn(missing_docs)]

mod along_motion;
mod based_aa;
mod colour_noise;
mod colours_over_time;
mod comb_mask;
mod combed_frames;
mod contrasharpen;
mod crossfade;
mod darken_lines;
mod deblend;
mod deblock_qed;
mod dehalo;
mod doubler;
mod edge_lines;
mod fades;
mod field_leftovers;
mod field_rows;
mod fine_sharp;
mod floats;
mod guided_filter;
mod levels;
mod linear_light;
mod masks;
mod missing_frames;
mod overlay;
mod qtgmc;
mod remove_banding;
mod scene_starts;
mod scripts_ext;
mod sealed;
mod sharpened_planes;
mod soothe;
mod vinverse;

pub use based_aa::BasedAaSettings;
pub use colour_noise::ColourNoisePlaces;
pub use colour_noise::ColourNoiseSettings;
pub use colours_over_time::ColourDistanceWeight;
pub use colours_over_time::ColourFalloff;
pub use colours_over_time::ColourLikeness;
pub use colours_over_time::ColoursOverTimeSettings;
pub use comb_mask::CombMaskSettings;
pub use combed_frames::CombedFramesSettings;
pub use darken_lines::DarkenLinesSettings;
pub use deblend::BlendedSource;
pub use deblend::DeblendSettings;
pub use deblock_qed::DeblockQedSettings;
pub use deblock_qed::DeblockedColours;
pub use dehalo::DehaloAlphaSettings;
pub use dehalo::DeringSettings;
pub use dehalo::EdgeCleanerSettings;
pub use dehalo::FineDehalo2Settings;
pub use dehalo::FineDehaloSettings;
pub use dehalo::VineDehaloSettings;
pub use dehalo::YahrSettings;
pub use doubler::Doubler;
pub use edge_lines::EdgeLine;
pub use edge_lines::EdgeLinesSettings;
pub use fades::FadeStrength;
pub use field_leftovers::FieldLeftoversSettings;
pub use fine_sharp::FineSharpSettings;
pub use fine_sharp::FineSharpSurroundings;
pub use guided_filter::GuidedEdges;
pub use guided_filter::GuidedFilterSettings;
pub use linear_light::GoodResizeSettings;
pub use linear_light::LinearLightSettings;
pub use linear_light::LinearLightSigmoid;
pub use masks::DetailEdges;
pub use masks::DetailMaskSettings;
pub use masks::RingingMaskSettings;
pub use masks::TextureMaskSettings;
pub use missing_frames::ReplaceRepeatedSettings;
pub use overlay::OverlaySettings;
pub use qtgmc::QtgmcBackBlend;
pub use qtgmc::QtgmcLossless;
pub use qtgmc::QtgmcNoise;
pub use qtgmc::QtgmcNoiseRows;
pub use qtgmc::QtgmcSettings;
pub use qtgmc::QtgmcSharpenLimit;
pub use qtgmc::QtgmcSourceMatch;
pub use qtgmc::RepairDeinterlacedSettings;
pub use remove_banding::BandingMethod;
pub use remove_banding::RemoveBandingSettings;
// What settings and functions here take from the plugins.
pub use revontulet_doubling::Eedi2Settings;
pub use revontulet_doubling::Eedi3DirectionCheck;
pub use revontulet_doubling::Eedi3Settings;
pub use revontulet_doubling::Eedi3Strictness;
pub use revontulet_doubling::Enlarger;
pub use revontulet_doubling::Nnedi3Neurons;
pub use revontulet_doubling::Nnedi3Prescreen;
pub use revontulet_doubling::Nnedi3Settings;
pub use revontulet_doubling::Nnedi3TrainedFor;
pub use revontulet_doubling::Nnedi3Window;
pub use revontulet_doubling::SangnomSettings;
pub use revontulet_edges::DeblockSettings;
pub use revontulet_fields::CombMetric;
pub use revontulet_filters::Blur;
pub use revontulet_frequency::DfttestRule;
pub use revontulet_frequency::DfttestSettings;
pub use revontulet_frequency::DfttestSigma;
pub use revontulet_frequency::DfttestSigmaPoint;
pub use revontulet_frequency::DfttestWindow;
pub use revontulet_motion::Motion;
pub use revontulet_networks::NetworkWeights;
pub use scripts_ext::ScriptsExt;
pub use soothe::SootheSettings;
pub use vinverse::VinverseSettings;
