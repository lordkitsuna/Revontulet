//! The steps that follow from the filters. `scripts/gen-workflow-steps.py` writes this
//! file: change that or the filters' comments, not this.

use std::ops::Range;
use std::path::PathBuf;

use revontulet::Blur;
use revontulet::ChromaLocation;
use revontulet::Clip;
use revontulet::ColourPrimaries;
use revontulet::ColourRange;
use revontulet::Dither;
use revontulet::FieldOrder;
use revontulet::FiltersExt;
use revontulet::MaskShape;
use revontulet::MatrixCoefficients;
use revontulet::PlaneLayout;
use revontulet::StackDirection;
use revontulet::TransferFunction;
use revontulet::Turn;
use revontulet_colour::ClaheSettings;
use revontulet_colour::ColourExt;
use revontulet_colour::HdrGamut;
use revontulet_colour::HdrGamutMapping;
use revontulet_colour::HdrToSdrSettings;
use revontulet_colour::RetinexRgbSettings;
use revontulet_colour::RetinexSettings;
use revontulet_colour::ToneCurve;
use revontulet_colour::TweakSettings;
use revontulet_descale::DescaleEdges;
use revontulet_descale::DescaleExt;
use revontulet_descale::DescaleSettings;
use revontulet_doubling::DoublingExt;
use revontulet_doubling::Eedi2Settings;
use revontulet_doubling::Eedi3Settings;
use revontulet_doubling::Eedi3Strictness;
use revontulet_doubling::EnlargeSettings;
use revontulet_doubling::EnlargeSides;
use revontulet_doubling::FilledRows;
use revontulet_doubling::Nnedi3Neurons;
use revontulet_doubling::Nnedi3Prescreen;
use revontulet_doubling::Nnedi3Settings;
use revontulet_doubling::Nnedi3TrainedFor;
use revontulet_doubling::Nnedi3Window;
use revontulet_doubling::SangnomSettings;
use revontulet_edges::CannySettings;
use revontulet_edges::DeblockSettings;
use revontulet_edges::EdgeMaskSettings;
use revontulet_edges::EdgeOperator;
use revontulet_edges::EdgesExt;
use revontulet_edges::MatchEdgesSettings;
use revontulet_edges::MosquitoNoiseSettings;
use revontulet_fields::BwdifSettings;
use revontulet_fields::CombCheck;
use revontulet_fields::CombMetric;
use revontulet_fields::DecimateSettings;
use revontulet_fields::FieldMatchSettings;
use revontulet_fields::FieldsExt;
use revontulet_fields::TdeintAgreement;
use revontulet_fields::TdeintContrast;
use revontulet_fields::TdeintNeighbours;
use revontulet_fields::TdeintSettings;
use revontulet_fields::YadifSettings;
use revontulet_frequency::Bm3dSettings;
use revontulet_frequency::CompressBlocksSettings;
use revontulet_frequency::DctFilterSettings;
use revontulet_frequency::DfttestSettings;
use revontulet_frequency::DfttestWindow;
use revontulet_frequency::FrequencyExt;
use revontulet_frequency::WnnmSettings;
use revontulet_grain::DebandSamples;
use revontulet_grain::DebandSettings;
use revontulet_grain::FilmGrainSettings;
use revontulet_grain::GrainExt;
use revontulet_grain::GrainSettings;
use revontulet_motion::CameraCompensateSettings;
use revontulet_motion::CameraEdges;
use revontulet_motion::CameraMoves;
use revontulet_motion::CameraSettings;
use revontulet_motion::CompensateSettings;
use revontulet_motion::DegrainSettings;
use revontulet_motion::InterpolateSettings;
use revontulet_motion::MotionBlurSettings;
use revontulet_motion::MotionExt;
use revontulet_motion::MotionMaskSettings;
use revontulet_motion::MotionPrecision;
use revontulet_motion::RebuildReason;
use revontulet_motion::RebuildSettings;
use revontulet_motion::SteadySettings;
use revontulet_networks::DpirSettings;
use revontulet_networks::DpirTask;
use revontulet_networks::FfdnetSettings;
use revontulet_networks::NetworksExt;
use revontulet_networks::RifeSettings;
use revontulet_networks::RunNetworkSettings;
use revontulet_nl_means::NlMeansExt;
use revontulet_nl_means::NlMeansSettings;
use revontulet_nl_means::NlMeansWeighting;
use revontulet_scripts::BandingMethod;
use revontulet_scripts::BasedAaSettings;
use revontulet_scripts::ColourDistanceWeight;
use revontulet_scripts::ColourFalloff;
use revontulet_scripts::ColourNoiseSettings;
use revontulet_scripts::ColoursOverTimeSettings;
use revontulet_scripts::CombMaskSettings;
use revontulet_scripts::CombedFramesSettings;
use revontulet_scripts::DarkenLinesSettings;
use revontulet_scripts::DeblockQedSettings;
use revontulet_scripts::DeblockedColours;
use revontulet_scripts::DehaloAlphaSettings;
use revontulet_scripts::DeringSettings;
use revontulet_scripts::DetailEdges;
use revontulet_scripts::DetailMaskSettings;
use revontulet_scripts::EdgeCleanerSettings;
use revontulet_scripts::EdgeLinesSettings;
use revontulet_scripts::FadeStrength;
use revontulet_scripts::FieldLeftoversSettings;
use revontulet_scripts::FineDehalo2Settings;
use revontulet_scripts::FineDehaloSettings;
use revontulet_scripts::FineSharpSettings;
use revontulet_scripts::FineSharpSurroundings;
use revontulet_scripts::GuidedEdges;
use revontulet_scripts::GuidedFilterSettings;
use revontulet_scripts::QtgmcBackBlend;
use revontulet_scripts::QtgmcLossless;
use revontulet_scripts::QtgmcNoiseRows;
use revontulet_scripts::QtgmcSettings;
use revontulet_scripts::QtgmcSharpenLimit;
use revontulet_scripts::QtgmcSourceMatch;
use revontulet_scripts::RemoveBandingSettings;
use revontulet_scripts::RepairDeinterlacedSettings;
use revontulet_scripts::ReplaceRepeatedSettings;
use revontulet_scripts::RingingMaskSettings;
use revontulet_scripts::ScriptsExt;
use revontulet_scripts::SootheSettings;
use revontulet_scripts::TextureMaskSettings;
use revontulet_scripts::VineDehaloSettings;
use revontulet_scripts::VinverseSettings;
use revontulet_scripts::YahrSettings;
use revontulet_sharpen::SharpenExt;
use revontulet_sharpen::WarpBlur;
use revontulet_sharpen::WarpChroma;
use revontulet_sharpen::WarpSharpSettings;
use revontulet_smooth::BilateralSettings;
use revontulet_smooth::ClenseFrames;
use revontulet_smooth::DegrainMedianSettings;
use revontulet_smooth::DotCrawlSettings;
use revontulet_smooth::FluxSmoothSettings;
use revontulet_smooth::LimitChangeSettings;
use revontulet_smooth::SmartMedianSettings;
use revontulet_smooth::SmoothExt;
use revontulet_smooth::TemporalRepairMode;
use revontulet_smooth::TemporalSmoothSettings;

use crate::given::Description;
use crate::given::Given;
use crate::setting::Choose;
use crate::setting_info::Choice;
use crate::step_info::Apply;
use crate::step_info::StepInfo;
use crate::steps::motion;

pub(crate) const STEPS: &[StepInfo] = &[
    StepInfo {
        name: "plane",
        group: "basics",
        about: "Shows one plane, counted from 0, as a grey picture. That without colour in U and V becomes 128 of 255, also in floats.",
        describe: describe_plane,
        apply: Apply::Filter(plane),
    },
    StepInfo {
        name: "join_planes",
        group: "basics",
        about: "Makes a clip of the first planes of three: this one, and then `others`. That undoes `plane`, but floats can change in their last digits. The frames state what those of this clip do, and its sample format is that of the result.",
        describe: describe_join_planes,
        apply: Apply::Filter(join_planes),
    },
    StepInfo {
        name: "merge",
        group: "basics",
        about: "Shows `other` where `mask` is white, this clip where it is black, and a mix where it is grey. If the mask has one plane, it counts for all, and is scaled for smaller ones. Otherwise each plane has its own.",
        describe: describe_merge,
        apply: Apply::Filter(merge),
    },
    StepInfo {
        name: "grow",
        group: "basics",
        about: "Makes each sample the largest one up to `radius` samples around it, at most 64, so that what is bright grows by that. In U and V too, each counting its own samples.",
        describe: describe_grow,
        apply: Apply::Filter(grow),
    },
    StepInfo {
        name: "shrink",
        group: "basics",
        about: "Makes each sample the smallest one around it, so that what is bright shrinks. See `grow`.",
        describe: describe_shrink,
        apply: Apply::Filter(shrink),
    },
    StepInfo {
        name: "plane_minimum",
        group: "basics",
        about: "Fills each plane with its smallest sample, so that formulas can use the number for every sample:\nFloats that are no number have no place in an order. With one in a plane, the CPU and the GPU can find other samples.",
        describe: describe_plane_minimum,
        apply: Apply::Filter(plane_minimum),
    },
    StepInfo {
        name: "plane_maximum",
        group: "basics",
        about: "Fills each plane with its largest sample. See `plane_minimum`.",
        describe: describe_plane_maximum,
        apply: Apply::Filter(plane_maximum),
    },
    StepInfo {
        name: "plane_average",
        group: "basics",
        about: "Fills each plane with the average of its samples. In whole numbers that is rounded. See `plane_minimum`.",
        describe: describe_plane_average,
        apply: Apply::Filter(plane_average),
    },
    StepInfo {
        name: "blur",
        group: "basics",
        about: "Mixes each sample with those around it, along rows and columns. Beyond the edges the last sample repeats. U and V are blurred by as many of their own samples, which is twice as far in 4:2:0.",
        describe: describe_blur,
        apply: Apply::Filter(blur),
    },
    StepInfo {
        name: "pick_by",
        group: "basics",
        about: "Shows, in each frame, this clip or one of `others`, as `choice` says: the first sample of its frame is the number of the clip, rounded. This clip is 0, and the others follow. Numbers go from 0 to 255 in all formats. The others make a frame only where they are chosen, so they may take long. This clip makes all of its frames.\nAll clips need the same format, size and length, but `choice` only the length. Frames keep what they state, and the frame rate is that of this clip.\nThis works on the CPU. So `choice` should be cropped to one sample, or whole frames of it are copied from the GPU. Frames of a source that is read by nothing but one of `others` can be asked for out of order, which makes it slower.",
        describe: describe_pick_by,
        apply: Apply::Filter(pick_by),
    },
    StepInfo {
        name: "reverse",
        group: "basics",
        about: "Plays the frames backwards. The fields of interlaced frames change their order too.",
        describe: describe_reverse,
        apply: Apply::Filter(reverse),
    },
    StepInfo {
        name: "interleave",
        group: "basics",
        about: "Shows the first frame of this clip and of each of `others`, then the second ones, and so on, at a frame rate that is as many times higher. If the clips have different rates, the result has none.",
        describe: describe_interleave,
        apply: Apply::Filter(interleave),
    },
    StepInfo {
        name: "select_every",
        group: "basics",
        about: "Of every `cycle` frames, keeps those whose numbers are in `offsets`, in that order. `select_every 2 0` keeps every second frame. The frame rate changes with that.",
        describe: describe_select_every,
        apply: Apply::Filter(select_every),
    },
    StepInfo {
        name: "set_field_order",
        group: "basics",
        about: "States whether frames are interlaced, and which field comes first then, where they state nothing or something wrong. It changes no samples: `revontulet-fields` deinterlaces.",
        describe: describe_set_field_order,
        apply: Apply::Filter(set_field_order),
    },
    StepInfo {
        name: "turn",
        group: "basics",
        about: "Flips or turns the picture. Samples keep their values.",
        describe: describe_turn,
        apply: Apply::Filter(turn),
    },
    StepInfo {
        name: "stack",
        group: "basics",
        about: "Shows this clip and `others` next to each other, up to 14 in all, for example to compare them. The frames state what those of this clip do.",
        describe: describe_stack,
        apply: Apply::Filter(stack),
    },
    StepInfo {
        name: "nl_means",
        group: "noise",
        about: "Removes noise by averaging samples whose surroundings look alike. Frames around the current one are left out if they are interlaced or state other colours, or if those of a guide are or do.",
        describe: describe_nl_means,
        apply: Apply::Filter(nl_means),
    },
    StepInfo {
        name: "remove_grain",
        group: "noise",
        about: "Holds each sample to what the eight around it allow. The outermost rows and columns stay as they are.\n1: held between the least and the greatest neighbour.\n2, 3, 4: the same with the second, third and fourth of each.\n5: held between two opposite neighbours, those that change it least.\n6, 7, 8: the same, but prefers opposite neighbours that are alike, more with each mode.\n9: held between the two opposite neighbours most alike.\n10: the neighbour nearest in value.\n11, 12: a blur with weights 1 2 1.\n13, 14: fills in even or odd rows, counted from 0, from those around, along edges.\n15, 16: the same, smoother.\n17: held to the range that all four pairs of opposite neighbours share, or to the gap if they share none.\n18: held between the two opposite neighbours whose further one is nearest.\n19: the mean of the neighbours.\n20: the mean of all nine.\n21, 22: held between the means of opposite neighbours, 22 rounding both up.\n23, 24: removes small edges and halos, 24 more carefully.",
        describe: describe_remove_grain,
        apply: Apply::Filter(remove_grain),
    },
    StepInfo {
        name: "repair",
        group: "noise",
        about: "Limits how far this clip may differ from `original`, to undo damage done by a filter: give the filtered clip here and the original as `original`. The outermost rows and columns stay as they are.\n1 to 4: held like `remove_grain` does, to the nine samples of the original.\n5 to 9: held like `remove_grain` does, with the middle one part of each pair.\n10: the nearest of the nine.\n11: the same as 1.\n12 to 18: held to the range that modes 2, 3, 4, 5, 6, 17 and 18 of `remove_grain` find in the original, and its middle sample.\n19, 20: as far from the original as its nearest or second nearest neighbour is.\n21: the same with the pair of opposite neighbours that allows least.\n22 to 24: like 19 to 21, with this clip and the middle of the original exchanged.",
        describe: describe_repair,
        apply: Apply::Filter(repair),
    },
    StepInfo {
        name: "vertical_cleaner",
        group: "noise",
        about: "Removes thin horizontal lines and rests of combing: mode 1 is the median of each sample and the ones above and below. Mode 2 is more careful and looks at two on each side.",
        describe: describe_vertical_cleaner,
        apply: Apply::Filter(vertical_cleaner),
    },
    StepInfo {
        name: "clense",
        group: "noise",
        about: "Holds each sample to a range that two other frames give, against spots that last one frame. `clense_frames` says which.",
        describe: describe_clense,
        apply: Apply::Filter(clense),
    },
    StepInfo {
        name: "flux_smooth",
        group: "noise",
        about: "Smooths samples that are above those of the frames before and after, or below both: it takes the mean with those of the two that differ by no more than `temporal`. With `spatial`, neighbours in the same frame that differ by no more than that are part of the mean, and the outermost rows and columns stay as they are.",
        describe: describe_flux_smooth,
        apply: Apply::Filter(flux_smooth),
    },
    StepInfo {
        name: "temporal_median",
        group: "noise",
        about: "The median of each sample over up to `frames` frames before and after, from 1 to 6.",
        describe: describe_temporal_median,
        apply: Apply::Filter(temporal_median),
    },
    StepInfo {
        name: "temporal_smooth",
        group: "noise",
        about: "The mean over time of samples that stay alike. It stops at the first frame that differs too much.",
        describe: describe_temporal_smooth,
        apply: Apply::Filter(temporal_smooth),
    },
    StepInfo {
        name: "average_frames",
        group: "noise",
        about: "The mean over several frames. `weights` go from the earliest to the latest, with the current frame in the middle, and need not add up to 1.",
        describe: describe_average_frames,
        apply: Apply::Filter(average_frames),
    },
    StepInfo {
        name: "degrain_median",
        group: "noise",
        about: "Removes noise by holding each sample to two opposite ones around it, in the same frame or in those before and after. Lines and edges stay, as the pair along them is the most alike. The outermost rows and columns stay as they are.",
        describe: describe_degrain_median,
        apply: Apply::Filter(degrain_median),
    },
    StepInfo {
        name: "remove_dot_crawl",
        group: "noise",
        about: "Removes dot crawl from NTSC video: the moving pattern of dots along the edges of colours that analogue video leaves in the brightness. It mixes frames where the picture stands still, and smooths a little where it moves. In PAL video, dots move another way, and most of them stay.\nUse it first. Dots have to change from bright to dark from each frame to the next, which ends when frames are removed, as in undoing telecine, when fields are separated, and when the size changes. Interlaced frames are fine. The first and the last frame keep half of the dots, and the two outermost rows at the top and the bottom all.",
        describe: describe_remove_dot_crawl,
        apply: Apply::Filter(remove_dot_crawl),
    },
    StepInfo {
        name: "temporal_repair",
        group: "noise",
        about: "Brings back details of `original` that stand still, where a filter made them move or removed them: give the filtered clip here and the one before it as `original`. Each sample is held near the one of the original, the closer the less that changes from frame to frame.\nThe first and the last frame stay as they are, as does each whose neighbours state other colours.",
        describe: describe_temporal_repair,
        apply: Apply::Filter(temporal_repair),
    },
    StepInfo {
        name: "median",
        group: "noise",
        about: "The median of the square that reaches `radius` samples to each side, from 1 to 7.",
        describe: describe_median,
        apply: Apply::Filter(median),
    },
    StepInfo {
        name: "interquartile_mean",
        group: "noise",
        about: "The mean of the middle half of the samples in the square that reaches `radius` samples to each side, from 1 to 3. The darkest and the brightest quarter do not count. Smoother than a `median`, and single bad samples change it less than a mean.",
        describe: describe_interquartile_mean,
        apply: Apply::Filter(interquartile_mean),
    },
    StepInfo {
        name: "smart_median",
        group: "noise",
        about: "A median that leaves edges and details alone. Each sample is limited to the two in the middle of those around it. That is only done where the two are close to the mean, as in even surfaces. Elsewhere samples stay as they are, even with the highest threshold.",
        describe: describe_smart_median,
        apply: Apply::Filter(smart_median),
    },
    StepInfo {
        name: "bilateral",
        group: "noise",
        about: "Blurs while keeping edges.",
        describe: describe_bilateral,
        apply: Apply::Filter(bilateral),
    },
    StepInfo {
        name: "limit_change",
        group: "noise",
        about: "Takes back what a filter changed too much: give the filtered clip here and the one before it as `original`. Small changes stay, large ones go, and between both the clips are mixed. So a strong filter against banding or noise leaves lines and detail alone.",
        describe: describe_limit_change,
        apply: Apply::Filter(limit_change),
    },
    StepInfo {
        name: "bm3d",
        group: "noise",
        about: "Removes noise. For each block of 8x8 samples it finds those most alike, in the frame and the ones around it, and removes the weak frequencies of all of them together.\nIt is best run twice, the second time with the first result as `guide`.\nFrames around the current one that are interlaced or state other colours are not used.",
        describe: describe_bm3d,
        apply: Apply::Filter(bm3d),
    },
    StepInfo {
        name: "compress_blocks",
        group: "noise",
        about: "Damages the picture as a keyframe of MPEG-2 or a JPEG picture does: with edges between blocks of 8x8 samples, and ringing and dots around edges. Made for testing filters that remove these. The result has steps of 8 bits in every format, as these codecs have.",
        describe: describe_compress_blocks,
        apply: Apply::Filter(compress_blocks),
    },
    StepInfo {
        name: "dct_filter",
        group: "noise",
        about: "Weakens frequencies in blocks of 8x8 samples, as JPEG and older video codecs have them. The blocks do not overlap, so strong changes make their edges visible.",
        describe: describe_dct_filter,
        apply: Apply::Filter(dct_filter),
    },
    StepInfo {
        name: "dfttest",
        group: "noise",
        about: "Removes noise. It cuts the picture and the frames around it into overlapping blocks, takes those apart into frequencies in space and time, and weakens the ones that are no stronger than noise.\nFrames around the current one that are interlaced or state other colours are not used. The current one takes their place, as it does beyond the ends of the clip.",
        describe: describe_dfttest,
        apply: Apply::Filter(dfttest),
    },
    StepInfo {
        name: "wnnm",
        group: "noise",
        about: "Removes noise. As `bm3d` it finds those blocks of 8x8 samples that are most alike, but then keeps only what is strong in several of them at once, by weighted nuclear norm minimization. That leaves fewer patterns behind.\nFrames around the current one that are interlaced or state other colours are not used.",
        describe: describe_wnnm,
        apply: Apply::Filter(wnnm),
    },
    StepInfo {
        name: "add_grain",
        group: "grain and banding",
        about: "Adds random grain, known as AddGrain. The same settings always give the same grain.",
        describe: describe_add_grain,
        apply: Apply::Filter(add_grain),
    },
    StepInfo {
        name: "deband",
        group: "grain and banding",
        about: "Smooths the steps that gradients have in few bits, known as f3kdb. Integer formats are dithered, so that no new steps appear. Before a conversion to fewer bits it does more good than after. When rendering, it refuses frames known to be interlaced, as their rows belong to two moments.",
        describe: describe_deband,
        apply: Apply::Filter(deband),
    },
    StepInfo {
        name: "film_grain",
        group: "grain and banding",
        about: "Draws the picture anew from grains, as film does: white discs at random places on black, more of them where it is brighter, seen through a soft lens. The grain comes out by itself: strongest in the middle greys, and none in black. In YUV only the brightness is drawn, and in RGB each plane has grains of its own.\nThe lens makes the picture softer, and grains of bright places reach into dark ones. So fine dark detail between bright samples gets brighter, the more the larger the grains are. Large grains with little blur also leave dark specks in white. For less of all this, mix the result with the clip, for example with `merge`.",
        describe: describe_film_grain,
        apply: Apply::Filter(film_grain),
    },
    StepInfo {
        name: "grain_mask",
        group: "grain and banding",
        about: "A grey picture of how much grain `luma_scaling` lets through: white for all of it. Known as adaptivegrain. `luma_scaling` goes from 0 to 1000.",
        describe: describe_grain_mask,
        apply: Apply::Filter(grain_mask),
    },
    StepInfo {
        name: "contrast_adaptive_sharpen",
        group: "sharpness",
        about: "Sharpens fine detail more than strong edges, known as CAS. `sharpness` goes from 0, which still sharpens a little, to 1. 0.5 is a good start. U and V stay as they are.",
        describe: describe_contrast_adaptive_sharpen,
        apply: Apply::Filter(contrast_adaptive_sharpen),
    },
    StepInfo {
        name: "warp_sharp",
        group: "sharpness",
        about: "Makes edges thinner by moving samples towards them, known as aWarpSharp2. It adds no halos, but strong settings bend fine detail.",
        describe: describe_warp_sharp,
        apply: Apply::Filter(warp_sharp),
    },
    StepInfo {
        name: "deblock",
        group: "edges and blocks",
        about: "Smooths the edges between blocks of 4x4 samples that compression leaves, with the filter of H.264. Crop only by multiples of 4 before this, or 8 where U and V have half the size.",
        describe: describe_deblock,
        apply: Apply::Filter(deblock),
    },
    StepInfo {
        name: "remove_mosquito_noise",
        group: "edges and blocks",
        about: "Removes mosquito noise: the restless dots around edges that strong compression leaves. Each sample is smoothed along the line through it that is most even, so edges stay sharp.",
        describe: describe_remove_mosquito_noise,
        apply: Apply::Filter(remove_mosquito_noise),
    },
    StepInfo {
        name: "match_edge_lines",
        group: "edges and blocks",
        about: "Repairs rows and columns at the edges of the picture that are too dark, too bright or faded, as old masters and crops often have. From the inside to the outside, each gets the brightness and the contrast of the line beside it. Known as Continuity in EdgeFixer, and close to `bbmod`. Lines that are black or hold another picture cannot be repaired: crop them.",
        describe: describe_match_edge_lines,
        apply: Apply::Filter(match_edge_lines),
    },
    StepInfo {
        name: "edge_mask",
        group: "edges and blocks",
        about: "Shows how strong edges are, in each plane on its own: 0 where there are none. Known as TCanny with `mode=1`.",
        describe: describe_edge_mask,
        apply: Apply::Filter(edge_mask),
    },
    StepInfo {
        name: "canny",
        group: "edges and blocks",
        about: "Finds thin, connected edges, in each plane on its own: white on edges and 0 elsewhere. Known as TCanny with `mode=0`. The last step always runs on the CPU.",
        describe: describe_canny,
        apply: Apply::Filter(canny),
    },
    StepInfo {
        name: "bwdif",
        group: "interlacing",
        about: "Turns fields into full frames. Where the picture moves, it fills in missing rows from those around with a kernel made for that, and elsewhere from the fields before and after. The best of the simple deinterlacers.",
        describe: describe_bwdif,
        apply: Apply::Filter(bwdif),
    },
    StepInfo {
        name: "yadif",
        group: "interlacing",
        about: "The same with another guess: the mean along the edge that fits best.",
        describe: describe_yadif,
        apply: Apply::Filter(yadif),
    },
    StepInfo {
        name: "tdeint",
        group: "interlacing",
        about: "Looks at many fields around each moment, and weaves the fields together wherever the picture stands still over most of them. That keeps every detail there. What moves is filled in from the rows above and below, or from a `fallback`.",
        describe: describe_tdeint,
        apply: Apply::Filter(tdeint),
    },
    StepInfo {
        name: "match_fields",
        group: "interlacing",
        about: "Undoes telecine, which spreads the fields of film over more frames of video: finds the fields that belong together. Some frames then come twice, and `decimate` removes those.\nIt keeps one field of each frame, and takes the other from there or from a frame beside it. The names are those of the originals, for the default settings:\n`p`: this frame; the frame before.\n`c`: this frame; this frame.\n`n`: this frame; the frame after.\n`b`: the frame before; this frame.\n`u`: the frame after; this frame.\nA mode compares some of these. Where `comb_check` applies it then tries others, and takes one that has clearly fewer combs:\n0: `p`, `c`; the other of those.\n1: `p`, `c`; `n`.\n2: `p`, `c`; `u`.\n3: `p`, `c`; `n`, `u`, `b`.\n4: `p`, `c`, `n`; the other of `p` and `c`.\n5: `p`, `c`, `n`; `u`, `b`.",
        describe: describe_match_fields,
        apply: Apply::Filter(match_fields),
    },
    StepInfo {
        name: "decimate",
        group: "interlacing",
        about: "Removes one frame of each cycle: the one that repeats the frame before it most. This is the second step of undoing telecine, and turns 30000/1001 frames per second into 24000/1001.\nThe others share the time of their cycle equally. The last cycle keeps all its frames, and their times, if it is not complete. The frame rate of the clip is that of the complete cycles.",
        describe: describe_decimate,
        apply: Apply::Filter(decimate),
    },
    StepInfo {
        name: "separate_fields",
        group: "interlacing",
        about: "Makes a frame of half the height from each field, so twice as many frames. `unspecified` goes by the order that each frame states.",
        describe: describe_separate_fields,
        apply: Apply::Filter(separate_fields),
    },
    StepInfo {
        name: "weave_fields",
        group: "interlacing",
        about: "Undoes `separate_fields`: puts every two frames together as the fields of one. `order` says which the first of them is.",
        describe: describe_weave_fields,
        apply: Apply::Filter(weave_fields),
    },
    StepInfo {
        name: "sangnom",
        group: "size",
        about: "Fills in rows along the direction in which the rows above and below differ least, out of nine. Fast, and known for smoothing jagged edges.",
        describe: describe_sangnom,
        apply: Apply::Filter(sangnom),
    },
    StepInfo {
        name: "nnedi3",
        group: "size",
        about: "Fills in rows with small neural networks. Slower, and the best at keeping fine detail and straight edges.",
        describe: describe_nnedi3,
        apply: Apply::Filter(nnedi3),
    },
    StepInfo {
        name: "eedi2",
        group: "size",
        about: "Fills in rows along edges whose directions it finds and tidies up first, and takes the mean of the rows above and below everywhere else. Good at long and flat edges.",
        describe: describe_eedi2,
        apply: Apply::Filter(eedi2),
    },
    StepInfo {
        name: "eedi3",
        group: "size",
        about: "Fills in rows along the cheapest path of directions through each row. The best at long and nearly flat edges, and slow. `nnedi3` makes a good `fallback` for the places without edges.",
        describe: describe_eedi3,
        apply: Apply::Filter(eedi3),
    },
    StepInfo {
        name: "enlarge",
        group: "size",
        about: "Makes a picture 2, 4 or 8 times as wide and as high, or one of both, with one of these filters, and keeps everything in its place, the chroma too. For other sizes use `resize` after it.",
        describe: describe_enlarge,
        apply: Apply::Filter(enlarge),
    },
    StepInfo {
        name: "descale",
        group: "size",
        about: "Gives back the picture of this size that was enlarged to this one. It finds the one whose enlargement comes closest. That only works well if the kernel and the size are right, and not much happened to the picture since. A direction that keeps its size stays as it is, unless `area` changes it.",
        describe: describe_descale,
        apply: Apply::Filter(descale),
    },
    StepInfo {
        name: "ffdnet",
        group: "neural networks",
        about: "Removes noise with FFDNet, which is small and fast. The settings say how strong the noise is.\nThe weights are in `ffdnet_color.pth` for RGB and in `ffdnet_gray.pth` for grey clips. Those with `clip` in their names are for noise that was cut off at black and white.",
        describe: describe_ffdnet,
        apply: Apply::Filter(ffdnet),
    },
    StepInfo {
        name: "dpir",
        group: "neural networks",
        about: "Removes noise or blocks with the network of DPIR, DRUNet. It is a little better than `ffdnet` and takes about ten times as long.",
        describe: describe_dpir,
        apply: Apply::Filter(dpir),
    },
    StepInfo {
        name: "artcnn",
        group: "neural networks",
        about: "Doubles the width and height with ArtCNN, which was trained on drawn animation. Only for grey clips: take the brightness with `plane 0`, and enlarge U and V with `resize`.\nThe weights are in files such as `ArtCNN_R8F64.onnx`. `C4F16` is the fastest and `R16F96` the best. `DS` in a name stands for one that also sharpens, and `DN` for one that softens; both remove noise.",
        describe: describe_artcnn,
        apply: Apply::Filter(artcnn),
    },
    StepInfo {
        name: "run_network",
        group: "neural networks",
        about: "Runs a network from a file of ONNX, such as those of waifu2x, Real-ESRGAN and Real-CUGAN, which enlarge drawn animation. Most networks of convolutions fit. An error names the part of a network that is not supported.\nA network for 3 planes takes RGB clips, and one for 1 plane grey ones. One that makes 2 planes of 3, such as `ArtCNN_R8F64_Chroma.onnx`, takes YUV 4:4:4. It makes U and V sharper by what Y shows, and Y stays. For 4:2:0, convert to 4:4:4 before, and back after it if you like. Large frames are cut into parts that overlap by up to 64 samples. Where a network looks further than that, which hardly changes a sample, its results there differ a little from those for a whole frame.",
        describe: describe_run_network,
        apply: Apply::Filter(run_network),
    },
    StepInfo {
        name: "rife",
        group: "neural networks",
        about: "Changes the frame rate with RIFE, which makes new frames between those that are there. Every frame that is at the time of an old one stays as it is.\nThe model is a file such as `rife_v4.6.onnx` from the folder `rife` of the models for vs-mlrt. Those in its folder `rife_v2`, and ones for ensembles, do not fit.",
        describe: describe_rife,
        apply: Apply::Filter(rife),
    },
    StepInfo {
        name: "degrain",
        group: "motion",
        about: "Removes noise: each block becomes a mean of itself and of where it was in the frames around. The more a block differs there, the less it counts. Frames that are interlaced or state other colours do not count at all.",
        describe: describe_degrain,
        apply: Apply::Filter(degrain),
    },
    StepInfo {
        name: "degrain_from",
        group: "motion",
        about: "Does the same as `degrain`, but takes the frames around from another clip, such as this one after another filter. If that is sharper, so becomes what can be followed.\nHow much a block counts depends on the clip that is searched for motion, not on `around`. Nothing checks whether `around` shows the same things. Frames of it that are interlaced or state other colours than the clip do not count. A sample of it that is no number can get into the result.",
        describe: describe_degrain_from,
        apply: Apply::Filter(degrain_from),
    },
    StepInfo {
        name: "compensate",
        group: "motion",
        about: "Shows an earlier or later frame, with each block moved to where it is in this one. Where there is no such frame, or only another scene, it shows this frame.",
        describe: describe_compensate,
        apply: Apply::Filter(compensate),
    },
    StepInfo {
        name: "interpolate",
        group: "motion",
        about: "Changes the frame rate, and makes the frames in between from the two around them, with everything moved to where it is at that time. Between two scenes, or frames that do not go together, it shows the nearer one, or the earlier one halfway. After the last frame it shows that one.",
        describe: describe_interpolate,
        apply: Apply::Filter(interpolate),
    },
    StepInfo {
        name: "rebuild_frames",
        group: "motion",
        about: "Makes single frames anew, such as damaged ones, from the nearest others before and after, with everything moved to where it is at that time. The frames to make are never looked at, nor is motion to them. Between two scenes, or frames that do not go together, it shows the nearer one, or the earlier one halfway. At the start and the end of the clip it shows the nearest one. Frames that only repeat another can be made too: see `reason`. Up to 5 in a row can be made.",
        describe: describe_rebuild_frames,
        apply: Apply::Filter(rebuild_frames),
    },
    StepInfo {
        name: "motion_blur",
        group: "motion",
        about: "Blurs things along their motion, as a shutter that stays open for longer does. A frame stays as it is if the one before or after is not there, shows another scene, is interlaced or states other colours.",
        describe: describe_motion_blur,
        apply: Apply::Filter(motion_blur),
    },
    StepInfo {
        name: "motion_mask",
        group: "motion",
        about: "Shows the motion as a grey picture with the sample format of this clip, of which nothing else is used.",
        describe: describe_motion_mask,
        apply: Apply::Filter(motion_mask),
    },
    StepInfo {
        name: "compensate_camera",
        group: "motion",
        about: "Shows another frame as the camera sees it now: shifted, turned and enlarged so that what stands still in the scene is where it is in the current frame. Where it is not known, the current frame is shown, as at another scene or if there is no such frame.",
        describe: describe_compensate_camera,
        apply: Apply::Filter(compensate_camera),
    },
    StepInfo {
        name: "steady_camera",
        group: "motion",
        about: "Steadies a picture that shakes: takes the movement of the camera over some frames, finds the even movement that comes nearest to it, and moves each frame there. Scenes, and stretches between frames whose movement is not known, are steadied by themselves.\nWith `moves=shift`, turns are left alone.",
        describe: describe_steady_camera,
        apply: Apply::Filter(steady_camera),
    },
    StepInfo {
        name: "tweak",
        group: "colour",
        about: "Changes hue, saturation, brightness and contrast of YUV, or the last two of grey.",
        describe: describe_tweak,
        apply: Apply::Filter(tweak),
    },
    StepInfo {
        name: "clahe",
        group: "colour",
        about: "Brings out contrast tile by tile, such as details in fog or in the dark. Each tile gets a curve after how often each level of brightness occurs in it, and in between the curves blend. Works on the brightness alone, or on red, green and blue each. Every frame gets its own curves, so brightness may flicker, and noise grows with contrast.",
        describe: describe_clahe,
        apply: Apply::Filter(clahe),
    },
    StepInfo {
        name: "tone_map",
        group: "colour",
        about: "Fits light that is brighter than white into the range from 0 to 1. Takes RGB in floats, with linear light or PQ, the curve of HDR10: `convert` makes that. Gives linear light, which `convert` takes to any other curve. First it multiplies all light by `exposure`, from 0.001 to 1000. Each colour is mapped by itself, so very bright ones get paler.",
        describe: describe_tone_map,
        apply: Apply::Filter(tone_map),
    },
    StepInfo {
        name: "hdr_to_sdr",
        group: "colour",
        about: "Makes ordinary video of HDR: a picture for screens of BT.709, whose white is as bright as that of the HDR. The brightness of each scene is fitted into the range of the screen, and colours that it cannot show move to near ones of about the same hue. Takes RGB in floats with the primaries of BT.2020 and PQ or HLG, which is what `convert` makes of HDR video, and gives RGB in floats, which `convert` turns into YUV. `docs/filters.md` shows all three steps.",
        describe: describe_hdr_to_sdr,
        apply: Apply::Filter(hdr_to_sdr),
    },
    StepInfo {
        name: "retinex",
        group: "colour",
        about: "Brings out what hides in the dark: each place is compared with its surroundings of several sizes. Works on the brightness alone, and moves colours along. Every frame is stretched to the full range by itself, so brightness may flicker.",
        describe: describe_retinex,
        apply: Apply::Filter(retinex),
    },
    StepInfo {
        name: "retinex_rgb",
        group: "colour",
        about: "The same for red, green and blue apart, which also removes a colour cast. Some of the colour that is lost that way is brought back.",
        describe: describe_retinex_rgb,
        apply: Apply::Filter(retinex_rgb),
    },
    StepInfo {
        name: "dehalo_alpha",
        group: "ready-made",
        about: "Removes halos around edges, the bright lines that too much sharpening leaves. It works on the brightness only, and on everything: detail suffers. See `fine_dehalo`.",
        describe: describe_dehalo_alpha,
        apply: Apply::Filter(dehalo_alpha),
    },
    StepInfo {
        name: "fine_dehalo",
        group: "ready-made",
        about: "The same, but only next to strong edges, such as the lines of animation.",
        describe: describe_fine_dehalo,
        apply: Apply::Filter(fine_dehalo),
    },
    StepInfo {
        name: "dering",
        group: "ready-made",
        about: "Smooths next to edges, where strong compression and some scalers leave ringing. Edges stay as they are. It works on the brightness only. Known as HQDering.",
        describe: describe_dering,
        apply: Apply::Filter(dering),
    },
    StepInfo {
        name: "edge_cleaner",
        group: "ready-made",
        about: "Makes the noise next to edges thinner by moving samples towards the edge. It works on the brightness only.",
        describe: describe_edge_cleaner,
        apply: Apply::Filter(edge_cleaner),
    },
    StepInfo {
        name: "yahr",
        group: "ready-made",
        about: "\"Yet another halo remover\": takes away what is left of halos when edges are moved closer together. For thin halos, and it hardly harms lines. It works on the brightness only.",
        describe: describe_yahr,
        apply: Apply::Filter(yahr),
    },
    StepInfo {
        name: "based_aa",
        group: "ready-made",
        about: "Smooths jagged edges, such as lines of animation that were drawn or enlarged badly. It enlarges the picture, makes each field new from the other one along edges, and shrinks it again. Only strong edges change, and only the brightness. Slow.",
        describe: describe_based_aa,
        apply: Apply::Filter(based_aa),
    },
    StepInfo {
        name: "qtgmc",
        group: "ready-made",
        about: "Turns the fields of interlaced video into full frames, one for each field, and removes the shimmer that is left by simpler ways. It fills in the missing rows with nnedi3, takes the mean with other frames along the motion, and sharpens the result again.\nSlow, and the best deinterlacer here for most video. It takes some noise away too. For as many frames as there were, take every second one with `select_every`.\n`order` says which field comes first, whatever the frames state.",
        describe: describe_qtgmc,
        apply: Apply::Filter(qtgmc),
    },
    StepInfo {
        name: "repair_deinterlaced",
        group: "ready-made",
        about: "Repairs video that was deinterlaced badly, with a frame for each field. Every frame is taken to show one field, the first one that of `order`, and the next one the other. The rows of the other field are filled in anew where the frame differs from the next one, and then the steps are those of `qtgmc`. There are as many frames as before.\nWith the wrong `order` it throws away the good rows. Try both.",
        describe: describe_repair_deinterlaced,
        apply: Apply::Filter(repair_deinterlaced),
    },
    StepInfo {
        name: "remove_shimmer",
        group: "ready-made",
        about: "Removes shimmer from full frames: thin horizontal lines and edges that flicker, as bad deinterlacing or shrinking leaves them. The steps are those of `qtgmc` without filling in rows, so `interpolation` does nothing.",
        describe: describe_remove_shimmer,
        apply: Apply::Filter(remove_shimmer),
    },
    StepInfo {
        name: "crossfade",
        group: "ready-made",
        about: "Fades into `next` over the last `frames` frames of this clip and the first of `next`, which then play at the same time. 0 plays one after the other.",
        describe: describe_crossfade,
        apply: Apply::Filter(crossfade),
    },
    StepInfo {
        name: "fix_edge_lines",
        group: "ready-made",
        about: "Makes single rows and columns brighter or darker, as those at the edges of a picture are often wrong. U and V can be corrected too, which makes them more or less colourful. Whole numbers are taken for full range in RGB and for limited range otherwise.",
        describe: describe_fix_edge_lines,
        apply: Apply::Filter(fix_edge_lines),
    },
    StepInfo {
        name: "subtitle_mask",
        group: "ready-made",
        about: "White on subtitles that are part of the picture, from a clip without them. They have to be nearly white with a nearly black border, or the other way round. With it, `merge` takes only these places from the other clip. It grows by `growth` samples in the end, at most 64, and by default by one for each 200 columns. Whole numbers are taken for limited range.",
        describe: describe_subtitle_mask,
        apply: Apply::Filter(subtitle_mask),
    },
    StepInfo {
        name: "fading_subtitle_mask",
        group: "ready-made",
        about: "The same for subtitles of any colour, also while they fade. It finds edges that are stronger than those in `clean` by `least` steps of 8-bit video, where 20 is a good start. Then it grows by `growth` samples, at most 64. 8 is usual. It finds more wrong places too.",
        describe: describe_fading_subtitle_mask,
        apply: Apply::Filter(fading_subtitle_mask),
    },
    StepInfo {
        name: "descale_mask",
        group: "ready-made",
        about: "White on what was not enlarged with the rest of the picture, such as credits. `enlarged` is this clip after `descale`, enlarged again the same way. The mask has the size of the descaled clip, `width` and `height`. `threshold` says from which difference on, in steps of 8-bit video, where 13 is usual.",
        describe: describe_descale_mask,
        apply: Apply::Filter(descale_mask),
    },
    StepInfo {
        name: "dark_edge_mask",
        group: "ready-made",
        about: "Edges, found in dark scenes too, as those are made brighter with `retinex` first. A `blur` of 1 is usual.",
        describe: describe_dark_edge_mask,
        apply: Apply::Filter(dark_edge_mask),
    },
    StepInfo {
        name: "area_mask",
        group: "ready-made",
        about: "A grey picture that is white in a rectangle and black elsewhere, to filter a part of the picture only. Around the rectangle it gets darker over `softness` samples, from 0 to 1000, so no line shows there.",
        describe: describe_area_mask,
        apply: Apply::Filter(area_mask),
    },
    StepInfo {
        name: "guided_filter",
        group: "ready-made",
        about: "Smooths noise and banding but keeps edges, in every plane. Unlike a bilateral filter, it does not turn soft edges into steps. A guide lends its edges to the result.",
        describe: describe_guided_filter,
        apply: Apply::Filter(guided_filter),
    },
    StepInfo {
        name: "remove_banding",
        group: "ready-made",
        about: "Turns the steps of badly stored gradients into gradients, where `deband` alone is not enough, and leaves lines alone. 8 bits cannot hold what it makes: `convert` the clip to 16 bits or floats first.",
        describe: describe_remove_banding,
        apply: Apply::Filter(remove_banding),
    },
    StepInfo {
        name: "detail_mask",
        group: "ready-made",
        about: "White where there is texture or an edge, and black where it is flat, in grey. For keeping detail while noise is removed: `merge` the clip before that over the result with this mask.\nThe defaults also find the steps of banding in 8-bit video, and would bring them back. Before `remove_banding`, use `prewitt` or an `edge_strength` above 15, or `line_mask`.",
        describe: describe_detail_mask,
        apply: Apply::Filter(detail_mask),
    },
    StepInfo {
        name: "line_mask",
        group: "ready-made",
        about: "White on lines and next to them, but not on faint texture, in grey. `threshold` goes from 0 to 255, and 3.825 is usual. Lines have to be about 8 times as high, in steps of 8-bit video. Above 31.5, only black beside white is found.",
        describe: describe_line_mask,
        apply: Apply::Filter(line_mask),
    },
    StepInfo {
        name: "ringing_mask",
        group: "ready-made",
        about: "White next to strong edges, where ringing and halos are, and black between edges that are close together, in grey. The edges themselves are grey by default, and darker the larger the radius is. `merge` a smoothed clip over the original with it.",
        describe: describe_ringing_mask,
        apply: Apply::Filter(ringing_mask),
    },
    StepInfo {
        name: "texture_mask",
        group: "ready-made",
        about: "White where samples near each other differ a little, as in faint texture and grain, and black where it is flat or there are clear edges, in grey. For keeping texture while noise is removed. The mask is soft, so next to texture an edge is grey too. Smooth but steep gradients count as texture, and by default so do steps of banding from 2 on in part.",
        describe: describe_texture_mask,
        apply: Apply::Filter(texture_mask),
    },
    StepInfo {
        name: "bright_text_mask",
        group: "ready-made",
        about: "Finds bright text such as credits, by edges brighter than `threshold`, in grey. For keeping the text of the original while the picture behind it is changed. `threshold` goes from 0 to 255 in steps of 8-bit video. 213 is usual in limited range, and 229.5 in full range and floats. The mask is as bright as the text where that stands out clearly, and reaches about 6 samples further. In letters with wide strokes the middle can stay black, and strokes of a single sample are not found.",
        describe: describe_bright_text_mask,
        apply: Apply::Filter(bright_text_mask),
    },
    StepInfo {
        name: "scene_starts",
        group: "ready-made",
        about: "Frames that are white in every plane where a scene begins, and black in every plane elsewhere, for `merge` and formulas: `scdetect`. A scene begins where the brightness differs from the frame before by more than `threshold` on average, in steps of 8-bit video from 0 to 255. 25.5 is usual. The first frame is black.\nFlashes and fast movement can count too. `other_scene` follows what moves.",
        describe: describe_scene_starts,
        apply: Apply::Filter(scene_starts),
    },
    StepInfo {
        name: "combed_frames",
        group: "ready-made",
        about: "Frames that are white in every plane where the rows belong to two moments and something moved between them, and black in every plane elsewhere. For video in which only some frames need deinterlacing. Only the brightness counts. Fine horizontal lines can pass for combs. What the frames state about their fields does not matter here.\nA deinterlacer needs to know which field comes first. Where only some frames are combed that is often stated wrongly or not at all, so this says it for all of them.",
        describe: describe_combed_frames,
        apply: Apply::Filter(combed_frames),
    },
    StepInfo {
        name: "comb_mask",
        group: "ready-made",
        about: "White where the rows belong to two moments, and black elsewhere, in each plane on its own. With it, `merge` can take only the combed parts from a deinterlaced clip. Fine horizontal lines can pass for combs. What the frames state about their fields does not matter here, and is kept.",
        describe: describe_comb_mask,
        apply: Apply::Filter(comb_mask),
    },
    StepInfo {
        name: "remove_colour_noise",
        group: "ready-made",
        about: "Removes noise from the colours alone, as old tapes and cameras have it: each colour becomes the mean of the ones like it at up to 24 places around it. The brightness of YUV stays, and helps to tell what is alike. RGB is changed in all three planes.\nDeinterlace first, as video from tapes often needs. The default threshold is for very weak noise.",
        describe: describe_remove_colour_noise,
        apply: Apply::Filter(remove_colour_noise),
    },
    StepInfo {
        name: "smooth_colours_over_time",
        group: "ready-made",
        about: "Removes noise from the colours alone by mixing in those of the frames before and after, where they and the brightness are alike. The brightness stays.\nWhere the picture stands still, the defaults take away about half of the noise of up to 6 steps of 8-bit video. Of 15 steps they leave most, unless a guide shows cleaner colours. Weak colours that move fade and leave traces: a small thing 15 steps from what is around it can lose half of that.",
        describe: describe_smooth_colours_over_time,
        apply: Apply::Filter(smooth_colours_over_time),
    },
    StepInfo {
        name: "replace_repeated",
        group: "ready-made",
        about: "Makes frames anew that only repeat the one before, from those around them, with everything moved to where it is at that time. A clip that stutters runs smoothly then. Repetitions stay at the end of the clip, where there are too many in a row, and where the search for motion finds that another scene follows. Frames keep their times. The search is a part of this.\nAnimation often shows each drawing for two or three frames on purpose. This would replace those too.",
        describe: describe_replace_repeated,
        apply: Apply::Filter(replace_repeated),
    },
    StepInfo {
        name: "undo_decimation",
        group: "ready-made",
        about: "Makes the frames that are missing after one of every `cycle` was removed by mistake, from those around them. The frame rate grows by as much. The first one goes before frame `offset` of the clip, counted from 0, and the others before every `cycle - 1`th after it. With 0 there is none before the first frame. The search for motion is a part of this.",
        describe: describe_undo_decimation,
        apply: Apply::Filter(undo_decimation),
    },
    StepInfo {
        name: "contrasharpen",
        group: "ready-made",
        about: "Sharpens what a noise filter has made soft: give the filtered clip here, and the one before it as `original`. Nothing changes by more than the filter changed the samples around it, so noise does not come back. `radius` is how far the sharpening looks, from 1 to 3. 1 is usual. Only the brightness changes, or all of RGB. Samples are taken as they are, even if the clips state different colours.",
        describe: describe_contrasharpen,
        apply: Apply::Filter(contrasharpen),
    },
    StepInfo {
        name: "contrasharpen_dehaloed",
        group: "ready-made",
        about: "The same for a clip that lost its halos, with the clip before that as `original`. Samples stay between both clips. `sharpness` is from 0 to 10, and 1.4 is usual.",
        describe: describe_contrasharpen_dehaloed,
        apply: Apply::Filter(contrasharpen_dehaloed),
    },
    StepInfo {
        name: "deblock_qed",
        group: "ready-made",
        about: "Removes the edges between blocks of 8x8 samples, as MPEG-2 and other old video has them, and carries that on softly inside the blocks. Detail there stays, other than with a strong `deblock`. Crop only by multiples of 8 before this, or 16 where U and V have half the size.",
        describe: describe_deblock_qed,
        apply: Apply::Filter(deblock_qed),
    },
    StepInfo {
        name: "even_out_fades",
        group: "ready-made",
        about: "Repairs fades to or from one colour that were made after telecine, so that every second row of a frame is brighter. Use it after putting the frames together again, and only on the frames of a fade: it can damage others. `colour` is a number from 0 to 255 for each plane, whatever the format. Black is `16,128,128` for whole numbers in limited range, `0,128,128` for those in full range and for floats, and `0,0,0` for RGB.\nThe steps from frame to frame stay uneven. Close to the end of a fade, where little is left of the picture, some combing can stay, most of all in 8 bits, and noise can become bright dots. `nearer` avoids the dots.\nWhat the frames state about their fields does not matter here, and is kept.",
        describe: describe_even_out_fades,
        apply: Apply::Filter(even_out_fades),
    },
    StepInfo {
        name: "remove_field_leftovers",
        group: "ready-made",
        about: "Removes combs that compression made: where video was telecined before it was compressed, as on many DVDs, coarse steps of one field show in the other, even after the frames are put together again. Each field is held to what the other one shows. Known as mpeg2stinx. It takes a while, as it runs `nnedi3` twice.",
        describe: describe_remove_field_leftovers,
        apply: Apply::Filter(remove_field_leftovers),
    },
    StepInfo {
        name: "vinverse",
        group: "ready-made",
        about: "Removes what is left of combing after deinterlacing or putting frames together again, and brings back some of the detail that this costs. All of the picture gets softer from row to row, so use it only where there is combing.",
        describe: describe_vinverse,
        apply: Apply::Filter(vinverse),
    },
    StepInfo {
        name: "fine_sharp",
        group: "ready-made",
        about: "Sharpens fine detail more than strong edges, and then takes back a part, so that halos stay weaker. Hard edges still get some. For clean pictures: noise gets sharper too. Only the brightness changes, or all of RGB.",
        describe: describe_fine_sharp,
        apply: Apply::Filter(fine_sharp),
    },
    StepInfo {
        name: "soothe",
        group: "ready-made",
        about: "Makes a sharpened clip calmer, with the clip before that as `original`: where the frames before and after did not get sharper in the same way, some of the sharpening is taken back. Only the brightness changes, or all of RGB.",
        describe: describe_soothe,
        apply: Apply::Filter(soothe),
    },
    StepInfo {
        name: "darken_lines",
        group: "ready-made",
        about: "Makes thin dark lines darker, and thinner if you like. For drawings. Only the brightness changes.",
        describe: describe_darken_lines,
        apply: Apply::Filter(darken_lines),
    },
    StepInfo {
        name: "fine_dehalo2",
        group: "ready-made",
        about: "Removes the second ring of halos, which is dark around dark lines and bright around bright ones, a few samples from the line. For the first ring, use `fine_dehalo` or another halo remover. Only the brightness changes.\nIt takes such a ring for granted: beside clean lines it draws a faint one the other way.",
        describe: describe_fine_dehalo2,
        apply: Apply::Filter(fine_dehalo2),
    },
    StepInfo {
        name: "vine_dehalo",
        group: "ready-made",
        about: "Averages samples that look alike, which removes noise and a little of weak halos and ringing. What this took away comes back where it repeats, so textures and lines stay. Only the brightness changes. For clear halos, use `dehalo_alpha` or `fine_dehalo`.",
        describe: describe_vine_dehalo,
        apply: Apply::Filter(vine_dehalo),
    },
];

fn describe_plane(list: &mut Description) {
    list.needs::<usize>(
        "plane",
        "0 for the brightness or red, 1 for U or green, 2 for V or blue.",
    );
}

fn plane(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let plane: usize = given.need("plane")?;
    clip.plane(plane).map_err(|error| error.to_string())
}

fn describe_join_planes(list: &mut Description) {
    list.needs::<[Clip; 2]>(
        "others",
        "The two clips whose first planes become the second and the third.",
    );
    list.needs::<PlaneLayout>("layout", "What the three planes are.");
}

fn join_planes(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let others: [Clip; 2] = given.need("others")?;
    let layout: PlaneLayout = given.need("layout")?;
    clip.join_planes(others, layout)
        .map_err(|error| error.to_string())
}

fn describe_merge(list: &mut Description) {
    list.needs::<Clip>("other", "What to show where the mask is white.");
    list.needs::<Clip>(
        "mask",
        "A clip that is white, black or grey where the two are to show.",
    );
}

fn merge(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let other: Clip = given.need("other")?;
    let mask: Clip = given.need("mask")?;
    clip.merge(other, mask).map_err(|error| error.to_string())
}

fn describe_grow(list: &mut Description) {
    list.needs::<usize>("radius", "How far to look, in samples.");
    list.needs::<MaskShape>("shape", "Which samples around it count.");
}

fn grow(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let radius: usize = given.need("radius")?;
    let shape: MaskShape = given.need("shape")?;
    clip.grow(radius, shape).map_err(|error| error.to_string())
}

fn describe_shrink(list: &mut Description) {
    list.needs::<usize>("radius", "How far to look, in samples.");
    list.needs::<MaskShape>("shape", "Which samples around it count.");
}

fn shrink(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let radius: usize = given.need("radius")?;
    let shape: MaskShape = given.need("shape")?;
    clip.shrink(radius, shape)
        .map_err(|error| error.to_string())
}

fn describe_plane_minimum(_list: &mut Description) {}

fn plane_minimum(clip: Clip, _given: &mut Given<'_>) -> Result<Clip, String> {
    Ok(clip.plane_minimum())
}

fn describe_plane_maximum(_list: &mut Description) {}

fn plane_maximum(clip: Clip, _given: &mut Given<'_>) -> Result<Clip, String> {
    Ok(clip.plane_maximum())
}

fn describe_plane_average(_list: &mut Description) {}

fn plane_average(clip: Clip, _given: &mut Given<'_>) -> Result<Clip, String> {
    Ok(clip.plane_average())
}

fn describe_blur(list: &mut Description) {
    list.needs::<Blur>("across", "How much from left to right.");
    list.needs::<Blur>("down", "How much from top to bottom.");
}

fn blur(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let across: Blur = given.need("across")?;
    let down: Blur = given.need("down")?;
    clip.blur(across, down).map_err(|error| error.to_string())
}

fn describe_pick_by(list: &mut Description) {
    list.needs::<Vec<Clip>>(
        "others",
        "The names of the other clips, with commas between them.",
    );
    list.needs::<Clip>(
        "choice",
        "A clip whose first sample says which one to show.",
    );
}

fn pick_by(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let others: Vec<Clip> = given.need("others")?;
    let choice: Clip = given.need("choice")?;
    clip.pick_by(others, choice)
        .map_err(|error| error.to_string())
}

fn describe_reverse(_list: &mut Description) {}

fn reverse(clip: Clip, _given: &mut Given<'_>) -> Result<Clip, String> {
    clip.reverse().map_err(|error| error.to_string())
}

fn describe_interleave(list: &mut Description) {
    list.needs::<Vec<Clip>>(
        "others",
        "The names of the other clips, with commas between them.",
    );
}

fn interleave(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let others: Vec<Clip> = given.need("others")?;
    clip.interleave(others).map_err(|error| error.to_string())
}

fn describe_select_every(list: &mut Description) {
    list.needs::<usize>("cycle", "How many frames belong together.");
    list.needs::<Vec<usize>>(
        "offsets",
        "Which of them to keep, counted from 0, such as `0` or `0,2`.",
    );
}

fn select_every(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let cycle: usize = given.need("cycle")?;
    let offsets: Vec<usize> = given.need("offsets")?;
    clip.select_every(cycle, &offsets)
        .map_err(|error| error.to_string())
}

fn describe_set_field_order(list: &mut Description) {
    list.needs::<FieldOrder>(
        "order",
        "Which field was filmed first. Most DVDs and broadcasts have the top one first.",
    );
}

fn set_field_order(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let order: FieldOrder = given.need("order")?;
    Ok(clip.set_field_order(order))
}

fn describe_turn(list: &mut Description) {
    list.needs::<Turn>("turn", "Which way.");
}

fn turn(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let turn: Turn = given.need("turn")?;
    clip.turn(turn).map_err(|error| error.to_string())
}

fn describe_stack(list: &mut Description) {
    list.needs::<Vec<Clip>>(
        "others",
        "The names of the other clips, with commas between them.",
    );
    list.needs::<StackDirection>("direction", "Beside or below each other.");
}

fn stack(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let others: Vec<Clip> = given.need("others")?;
    let direction: StackDirection = given.need("direction")?;
    clip.stack(others, direction)
        .map_err(|error| error.to_string())
}

fn describe_nl_means(list: &mut Description) {
    let settings = NlMeansSettings::default();
    list.has("strength", "How different two patches of the first plane, or of any RGB plane, may be and still count as alike: the root of their mean squared difference, in steps of 8-bit video, whatever the sample format. Two or three times the noise is a good start. 0 leaves the planes alone. From 0 to 255, and 4 by default.", &settings.strength);
    list.has(
        "chroma_strength",
        "The same for U and V. 4 by default.",
        &settings.chroma_strength,
    );
    list.has(
        "frames",
        "Frames to look at before and after each frame, up to 8. 1 by default.",
        &settings.frames,
    );
    list.has(
        "search_radius",
        "Samples to look at on each side, up to 16. 2 by default.",
        &settings.search_radius,
    );
    list.has(
        "patch_radius",
        "Size of a patch on each side of its middle, up to 8. 3 by default.",
        &settings.patch_radius,
    );
    list.has(
        "weights",
        "How much patches count that are not quite alike. `compact` by default.",
        &settings.weights,
    );
    list.has("guide", "Patches are compared in this clip, if there is one. That can be a cleaner version of the clip, in which it is easier to see what is alike, or the picture that belongs to a clip of differences. The strength is then about what is left of the noise in the guide. None by default.", &settings.guide);
}

fn nl_means(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = NlMeansSettings::default();
    given.set("strength", &mut settings.strength)?;
    given.set("chroma_strength", &mut settings.chroma_strength)?;
    given.set("frames", &mut settings.frames)?;
    given.set("search_radius", &mut settings.search_radius)?;
    given.set("patch_radius", &mut settings.patch_radius)?;
    given.set("weights", &mut settings.weights)?;
    given.set("guide", &mut settings.guide)?;
    clip.nl_means(&settings).map_err(|error| error.to_string())
}

fn describe_remove_grain(list: &mut Description) {
    list.needs::<Vec<u8>>(
        "modes",
        "The number of the mode, or one for each plane, such as `2,0`. 0 leaves a plane alone.",
    );
}

fn remove_grain(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let modes: Vec<u8> = given.need("modes")?;
    clip.remove_grain(&modes).map_err(|error| error.to_string())
}

fn describe_repair(list: &mut Description) {
    list.needs::<Clip>(
        "original",
        "The clip from before the filter, or the one to compare with.",
    );
    list.needs::<Vec<u8>>(
        "modes",
        "The number of the mode, or one for each plane, such as `2,0`. 0 leaves a plane alone.",
    );
}

fn repair(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let original: Clip = given.need("original")?;
    let modes: Vec<u8> = given.need("modes")?;
    clip.repair(original, &modes)
        .map_err(|error| error.to_string())
}

fn describe_vertical_cleaner(list: &mut Description) {
    list.needs::<Vec<u8>>(
        "modes",
        "The number of the mode, or one for each plane, such as `2,0`. 0 leaves a plane alone.",
    );
}

fn vertical_cleaner(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let modes: Vec<u8> = given.need("modes")?;
    clip.vertical_cleaner(&modes)
        .map_err(|error| error.to_string())
}

fn describe_clense(list: &mut Description) {
    list.needs::<ClenseFrames>("frames", "Which two other frames.");
}

fn clense(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let frames: ClenseFrames = given.need("frames")?;
    clip.clense(frames).map_err(|error| error.to_string())
}

fn describe_flux_smooth(list: &mut Description) {
    let settings = FluxSmoothSettings::default();
    list.has("temporal", "How far samples in the frames before and after may differ and still count, in steps of 8-bit video from 0 to 255. 7 by default.", &settings.temporal);
    list.has("spatial", "The same for the samples around in the same frame. 7 by default, and `none` leaves them out.", &settings.spatial);
}

fn flux_smooth(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = FluxSmoothSettings::default();
    given.set("temporal", &mut settings.temporal)?;
    given.set("spatial", &mut settings.spatial)?;
    clip.flux_smooth(&settings)
        .map_err(|error| error.to_string())
}

fn describe_temporal_median(list: &mut Description) {
    list.needs::<usize>("frames", "How many frames before and after.");
}

fn temporal_median(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let frames: usize = given.need("frames")?;
    clip.temporal_median(frames)
        .map_err(|error| error.to_string())
}

fn describe_temporal_smooth(list: &mut Description) {
    let settings = TemporalSmoothSettings::default();
    list.has("frames", "Frames to look at before and after each frame, from 1 to 6. With a guide, 3 are the most. 3 by default.", &settings.frames);
    list.has("threshold", "Samples of the first plane, or of any RGB plane, have to differ by less than this from the current one, and from the one in the next frame towards it. 0 leaves the planes alone. 4 by default.", &settings.threshold);
    list.has(
        "chroma_threshold",
        "The same for U and V. 5 by default.",
        &settings.chroma_threshold,
    );
    list.has(
        "free",
        "Differences up to this do not lower the weight. 2 by default.",
        &settings.free,
    );
    list.has(
        "chroma_free",
        "The same for U and V. 3 by default.",
        &settings.chroma_free,
    );
    list.has("full_weight_frames", "Frames nearer than this have the full weight, from 1 to 8. Further ones have a half, a third and so on. 2 by default.", &settings.full_weight_frames);
    list.has("guide", "Tells which samples stay alike, if given. With a clip that had its noise removed by other means, noise does not stop the mean, and things that move still do. None by default.", &settings.guide);
}

fn temporal_smooth(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = TemporalSmoothSettings::default();
    given.set("frames", &mut settings.frames)?;
    given.set("threshold", &mut settings.threshold)?;
    given.set("chroma_threshold", &mut settings.chroma_threshold)?;
    given.set("free", &mut settings.free)?;
    given.set("chroma_free", &mut settings.chroma_free)?;
    given.set("full_weight_frames", &mut settings.full_weight_frames)?;
    given.set("guide", &mut settings.guide)?;
    clip.temporal_smooth(&settings)
        .map_err(|error| error.to_string())
}

fn describe_average_frames(list: &mut Description) {
    list.needs::<Vec<f32>>(
        "weights",
        "How much each frame counts, from the first to the last. The middle one is this frame.",
    );
}

fn average_frames(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let weights: Vec<f32> = given.need("weights")?;
    clip.average_frames(&weights)
        .map_err(|error| error.to_string())
}

fn describe_degrain_median(list: &mut Description) {
    let settings = DegrainMedianSettings::default();
    list.has("mode", "From 0, which changes the most, to 5, which changes the least. 1 by default.\nEach sample is held to one pair of opposite samples. 0 takes the pair that is most alike. 5 takes the one that changes the sample least. 1 to 4 weigh both: 1 counts how unlike the pair is four times, 2 twice and 3 once. 4 counts the change twice.", &settings.mode);
    list.has("most_change", "How far a sample may change, from 0 to 255 in steps of 8-bit video. 4 by default. Rounded down in whole numbers. 0 leaves the plane alone.", &settings.most_change);
    list.has(
        "chroma_most_change",
        "The same for U and V. 4 by default.",
        &settings.chroma_most_change,
    );
    list.has("same_row", "Whether the samples to the left and right in the current frame are a pair too. True by default. False also removes noise that runs along rows, and with it thin level lines that move.", &settings.same_row);
    list.has("is_interlaced", "Takes the rows above and below from the same field, for interlaced frames. False by default, and then interlaced frames are refused.", &settings.is_interlaced);
}

fn degrain_median(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DegrainMedianSettings::default();
    given.set("mode", &mut settings.mode)?;
    given.set("most_change", &mut settings.most_change)?;
    given.set("chroma_most_change", &mut settings.chroma_most_change)?;
    given.set("same_row", &mut settings.same_row)?;
    given.set("is_interlaced", &mut settings.is_interlaced)?;
    clip.degrain_median(&settings)
        .map_err(|error| error.to_string())
}

fn describe_remove_dot_crawl(list: &mut Description) {
    let settings = DotCrawlSettings::default();
    list.has("threshold", "Up to which difference another frame counts fully, from 0 to 255. What is compared is four times the mean of three samples above each other, in which the dots cancel out: 12, the default, allows 3 steps. Too high a value leaves trails.", &settings.threshold);
    list.has("fade", "How far beyond `threshold` other frames count less and less, from 1 to 255. 12 by default. What they count less, smoothing in the frame itself counts more.", &settings.fade);
    list.has("still_threshold", "Mixes frames also where noise is above `threshold`. It takes that the frames before and after differ by less than this from each other, and those two away from the current one. From 0 to 255. 0, the default, turns it off. 10 is a good start.", &settings.still_threshold);
    list.has("filters_chroma", "Whether to filter U and V too, which removes some of the rainbows that come along with dot crawl. True by default.", &settings.filters_chroma);
}

fn remove_dot_crawl(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DotCrawlSettings::default();
    given.set("threshold", &mut settings.threshold)?;
    given.set("fade", &mut settings.fade)?;
    given.set("still_threshold", &mut settings.still_threshold)?;
    given.set("filters_chroma", &mut settings.filters_chroma)?;
    clip.remove_dot_crawl(&settings)
        .map_err(|error| error.to_string())
}

fn describe_temporal_repair(list: &mut Description) {
    list.needs::<Clip>(
        "original",
        "The clip from before the filter, or the one to compare with.",
    );
    list.needs::<TemporalRepairMode>("mode", "How to do it.");
}

fn temporal_repair(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let original: Clip = given.need("original")?;
    let mode: TemporalRepairMode = given.need("mode")?;
    clip.temporal_repair(original, mode)
        .map_err(|error| error.to_string())
}

fn describe_median(list: &mut Description) {
    list.needs::<usize>("radius", "How far to look, in samples.");
}

fn median(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let radius: usize = given.need("radius")?;
    clip.median(radius).map_err(|error| error.to_string())
}

fn describe_interquartile_mean(list: &mut Description) {
    list.needs::<usize>("radius", "How far to look, in samples.");
}

fn interquartile_mean(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let radius: usize = given.need("radius")?;
    clip.interquartile_mean(radius)
        .map_err(|error| error.to_string())
}

fn describe_smart_median(list: &mut Description) {
    let settings = SmartMedianSettings::default();
    list.has(
        "radius",
        "How far the square reaches to each side, from 1 to 3 samples. 1 by default.",
        &settings.radius,
    );
    list.has("threshold", "13 times how far the two samples in the middle may be from the mean together, in steps of 8-bit video from 0 to 255: 50 allows about 4 steps and 255 about 20. 50 by default, which suits a radius of 1. 128 suits larger ones.", &settings.threshold);
}

fn smart_median(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = SmartMedianSettings::default();
    given.set("radius", &mut settings.radius)?;
    given.set("threshold", &mut settings.threshold)?;
    clip.smart_median(&settings)
        .map_err(|error| error.to_string())
}

fn describe_bilateral(list: &mut Description) {
    let settings = BilateralSettings::default();
    list.has("spatial", "How far the blur reaches: the standard deviation of a bell curve, from 0.1 to 6 samples. 1.5 by default.", &settings.spatial);
    list.has("contrast", "The same for the differences that still count as alike, from 0.1 to 255 in steps of 8-bit video. 8 by default.", &settings.contrast);
    list.has("guide", "Samples count as alike where they are in this clip, if there is one, so edges stay that are clear there. None by default.", &settings.guide);
}

fn bilateral(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = BilateralSettings::default();
    given.set("spatial", &mut settings.spatial)?;
    given.set("contrast", &mut settings.contrast)?;
    given.set("guide", &mut settings.guide)?;
    clip.bilateral(&settings).map_err(|error| error.to_string())
}

fn describe_limit_change(list: &mut Description) {
    list.needs::<Clip>(
        "original",
        "The clip from before the filter, or the one to compare with.",
    );
    let settings = LimitChangeSettings::default();
    list.has("darker", "Up to which change samples that got darker stay as filtered, in steps of 8-bit video from 0 to 255: `dark_thr`. 1 by default.", &settings.darker);
    list.has(
        "brighter",
        "The same for samples that got brighter: `bright_thr`. 1 by default.",
        &settings.brighter,
    );
    list.has("softness", "How many times this change is taken back fully, from 1 to 65535: `elast`. Between both the two clips are mixed. 2 by default. 1 leaves nothing between, which can show as edges.", &settings.softness);
    list.has(
        "guide",
        "What to measure the change against, if that is not the original: `ref`.",
        &settings.guide,
    );
}

fn limit_change(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let original: Clip = given.need("original")?;
    let mut settings = LimitChangeSettings::default();
    given.set("darker", &mut settings.darker)?;
    given.set("brighter", &mut settings.brighter)?;
    given.set("softness", &mut settings.softness)?;
    given.set("guide", &mut settings.guide)?;
    clip.limit_change(original, &settings)
        .map_err(|error| error.to_string())
}

fn describe_bm3d(list: &mut Description) {
    let settings = Bm3dSettings::default();
    list.has("sigma", "How strong the noise is in each plane, in steps of 8-bit video, up to 1000. Planes with 0 stay as they are. 3 by default.", &settings.sigma);
    list.has("guide", "A clip with less noise, most often one that `bm3d` made without it. Alike blocks are then found there, and its frequencies tell how much of the clip's is noise. `none` by default.", &settings.guide);
    list.has("block_step", "How many rows and columns the blocks are apart for which others are looked for, from 1 to 8. Fewer are better and slower. 8 by default.", &settings.block_step);
    list.has(
        "radius",
        "How many rows and columns away to look for blocks, from 1 to 16. 9 by default.",
        &settings.radius,
    );
    list.has("frames", "How many frames before and after to look at, up to 4, or fewer above 3640 rows. 0 by default.", &settings.frames);
    list.has("followed", "How many of the best blocks of a frame to follow into the next one, from 1 to 8. 2 by default.", &settings.followed);
    list.has(
        "followed_radius",
        "How far these can move from frame to frame, from 1 to 8 rows and columns. 4 by default.",
        &settings.followed_radius,
    );
    list.has("shares_places", "Whether blocks that look alike in the first plane are taken for alike in all planes. It is faster and keeps colours together, and needs three planes of the same size. Off by default.", &settings.shares_places);
}

fn bm3d(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = Bm3dSettings::default();
    given.set("sigma", &mut settings.sigma)?;
    given.set("guide", &mut settings.guide)?;
    given.set("block_step", &mut settings.block_step)?;
    given.set("radius", &mut settings.radius)?;
    given.set("frames", &mut settings.frames)?;
    given.set("followed", &mut settings.followed)?;
    given.set("followed_radius", &mut settings.followed_radius)?;
    given.set("shares_places", &mut settings.shares_places)?;
    clip.bm3d(&settings).map_err(|error| error.to_string())
}

fn describe_compress_blocks(list: &mut Description) {
    let settings = CompressBlocksSettings::default();
    list.has(
        "codec",
        "MPEG-2 with a scale of 8 by default.",
        &settings.codec,
    );
    list.has(
        "planes",
        "Which planes to damage. The others stay as they are. All by default.",
        &settings.planes,
    );
}

fn compress_blocks(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = CompressBlocksSettings::default();
    given.set("codec", &mut settings.codec)?;
    given.set("planes", &mut settings.planes)?;
    clip.compress_blocks(&settings)
        .map_err(|error| error.to_string())
}

fn describe_dct_filter(list: &mut Description) {
    let settings = DctFilterSettings::default();
    list.has("factors", "What to multiply each frequency by, from 0 to 1. The first one is the mean of a block, and the last one changes with every sample. A frequency gets the factor of its row times that of its column. All are 1 by default, which changes nothing but how floats are rounded.", &settings.factors);
    list.has(
        "planes",
        "Which planes to filter. The others stay as they are. All by default.",
        &settings.planes,
    );
}

fn dct_filter(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DctFilterSettings::default();
    given.set("factors", &mut settings.factors)?;
    given.set("planes", &mut settings.planes)?;
    clip.dct_filter(&settings)
        .map_err(|error| error.to_string())
}

fn describe_dfttest(list: &mut Description) {
    let settings = DfttestSettings::default();
    list.has(
        "rule",
        "What to do with each frequency. `wiener` with a power of 1 by default.",
        &settings.rule,
    );
    list.has(
        "sigma",
        "How strong the noise is, or a factor: see `rule`. 8 by default.",
        &settings.sigma,
    );
    list.has(
        "block_size",
        "Rows and columns of a block, from 2 to 64. 16 by default.",
        &settings.block_size,
    );
    list.has("overlap", "How many rows and columns blocks share with the next one. 12 by default. If it is more than half a block, what is left has to divide `block_size`. More make fewer visible blocks, and are slower. At most 16 blocks can cover a place in a row.", &settings.overlap);
    list.has(
        "frames",
        "How many frames before and after to look at, up to 6. 1 by default.",
        &settings.frames,
    );
    list.has(
        "window",
        "How much the samples of a block count by their row and column. `hann` by default.",
        &settings.window,
    );
    list.has(
        "time_window",
        "How much frames count by their distance. `rectangular` by default.",
        &settings.time_window,
    );
    list.has(
        "keeps_mean",
        "Whether the mean of each block stays as it is. On by default.",
        &settings.keeps_mean,
    );
    list.has(
        "planes",
        "Which planes to filter. The others stay as they are. All by default.",
        &settings.planes,
    );
}

fn dfttest(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DfttestSettings::default();
    given.set("rule", &mut settings.rule)?;
    given.set("sigma", &mut settings.sigma)?;
    given.set("block_size", &mut settings.block_size)?;
    given.set("overlap", &mut settings.overlap)?;
    given.set("frames", &mut settings.frames)?;
    given.set("window", &mut settings.window)?;
    given.set("time_window", &mut settings.time_window)?;
    given.set("keeps_mean", &mut settings.keeps_mean)?;
    given.set("planes", &mut settings.planes)?;
    clip.dfttest(&settings).map_err(|error| error.to_string())
}

fn describe_wnnm(list: &mut Description) {
    let settings = WnnmSettings::default();
    list.has("sigma", "How strongly to clean each plane, in steps of 8-bit video, up to 1000. About twice the strength of the noise is best. Planes with 0 stay as they are. 3 by default.", &settings.sigma);
    list.has("guide", "A clip with less noise. Alike blocks are then found there, but it does not tell how much is noise, as it does for `bm3d`. `none` by default.", &settings.guide);
    list.has("block_step", "How many rows and columns the blocks are apart for which others are looked for, from 1 to 8. Fewer are better and slower. 8 by default.", &settings.block_step);
    list.has(
        "radius",
        "How many rows and columns away to look for blocks, from 2 to 16. 7 by default.",
        &settings.radius,
    );
    list.has("frames", "How many frames before and after to look at, up to 4, or fewer above 3640 rows. 0 by default.", &settings.frames);
    list.has("followed", "How many of the best blocks of a frame to follow into the next one, from 1 to 8. 2 by default.", &settings.followed);
    list.has(
        "followed_radius",
        "How far these can move from frame to frame, from 1 to 8 rows and columns. 4 by default.",
        &settings.followed_radius,
    );
    list.has("shares_places", "Whether blocks that look alike in the first plane are taken for alike in all planes. It is faster and keeps colours together, and needs three planes of the same size. Off by default.", &settings.shares_places);
    list.has("keeps_mean", "Whether to set the mean of alike blocks aside, and to remove noise from what each differs from it. Otherwise what they have most in common stays as it is. Off by default.", &settings.keeps_mean);
    list.has("weighs_groups", "Whether blocks count more in the result if little was left of their differences, as they have less noise. On by default.", &settings.weighs_groups);
}

fn wnnm(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = WnnmSettings::default();
    given.set("sigma", &mut settings.sigma)?;
    given.set("guide", &mut settings.guide)?;
    given.set("block_step", &mut settings.block_step)?;
    given.set("radius", &mut settings.radius)?;
    given.set("frames", &mut settings.frames)?;
    given.set("followed", &mut settings.followed)?;
    given.set("followed_radius", &mut settings.followed_radius)?;
    given.set("shares_places", &mut settings.shares_places)?;
    given.set("keeps_mean", &mut settings.keeps_mean)?;
    given.set("weighs_groups", &mut settings.weighs_groups)?;
    clip.wnnm(&settings).map_err(|error| error.to_string())
}

fn describe_add_grain(list: &mut Description) {
    let settings = GrainSettings::default();
    list.has("strength", "How strong the grain is: its standard deviation in steps of 8-bit video, from 0 to 128. In floats a step is 1/255. AddGrain's `var` is the square of this. In RGB it is for all planes, which get the same grain. 1 by default.", &settings.strength);
    list.has(
        "chroma_strength",
        "The same for U and V, which get grain of their own. 0 by default.",
        &settings.chroma_strength,
    );
    list.has("horizontal_correlation", "How much grain has in common with that to its left, from 0 to 0.9. More makes it coarser, and leaves the strength as it is. 0 by default.", &settings.horizontal_correlation);
    list.has(
        "vertical_correlation",
        "The same with the grain above. 0 by default.",
        &settings.vertical_correlation,
    );
    list.has(
        "is_static",
        "Whether all frames get the same grain. Off by default.",
        &settings.is_static,
    );
    list.has(
        "seed",
        "Another number gives other grain. 0 by default.",
        &settings.seed,
    );
    list.has("luma_scaling", "Adds less grain in bright places, above all in bright frames, as adaptivegrain does. 10 is a good start, and more leaves less grain. From 0 to 1000. `none`, the default, treats all places the same.", &settings.luma_scaling);
}

fn add_grain(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = GrainSettings::default();
    given.set("strength", &mut settings.strength)?;
    given.set("chroma_strength", &mut settings.chroma_strength)?;
    given.set(
        "horizontal_correlation",
        &mut settings.horizontal_correlation,
    )?;
    given.set("vertical_correlation", &mut settings.vertical_correlation)?;
    given.set("is_static", &mut settings.is_static)?;
    given.set("seed", &mut settings.seed)?;
    given.set("luma_scaling", &mut settings.luma_scaling)?;
    clip.add_grain(&settings).map_err(|error| error.to_string())
}

fn describe_deband(list: &mut Description) {
    let settings = DebandSettings::default();
    list.has("radius", "How far away to look at most in each direction, in luma samples, from 1 to 255. 15 by default.", &settings.radius);
    list.has("threshold", "Differences below this are banding, in steps of 8-bit video, from 0 to 128. In floats a step is 1/255. f3kdb's `y` is 64 times this. In RGB it is for all planes. 0 leaves the plane alone. 1 by default.", &settings.threshold);
    list.has(
        "chroma_threshold",
        "The same for U and V. 1 by default.",
        &settings.chroma_threshold,
    );
    list.has(
        "samples",
        "Which samples to look at. `square` by default.",
        &settings.samples,
    );
    list.has("compares_mean", "Whether the mean of the samples has to be close, rather than each of them. That smooths more, and loses more detail. On by default.", &settings.compares_mean);
    list.has("detail", "More conditions that keep detail. With them all samples are averaged at once, and `compares_mean` does nothing. In 8 bits it needs thresholds above 1.", &settings.detail.is_some());
    let detail = settings.detail.unwrap_or_default();
    list.has("detail_most_difference", "Each sample has to differ by less, in thresholds of the plane, from 0.01 to 100. Smaller keeps more edges. 1 by default.", &detail.most_difference);
    list.has("detail_most_bend", "How much a line may bend that goes from a sample through the middle to the one across: the sum of the two less twice the middle has to be smaller, in thresholds of the plane, from 0.01 to 100. Smaller keeps more texture. 1 by default.", &detail.most_bend);
    list.has("detail_is_gradual", "Whether smoothing fades out over the last third of each limit, instead of stopping at once at the limit. On by default, which is mode 6. Off is mode 5.", &detail.is_gradual);
    list.has(
        "detail_slopes",
        "Whether to smooth even slopes more, which is mode 7. `none` by default.",
        &detail.slopes,
    );
    list.has(
        "seed",
        "Another number picks other samples. 0 by default.",
        &settings.seed,
    );
}

fn deband(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DebandSettings::default();
    given.set("radius", &mut settings.radius)?;
    given.set("threshold", &mut settings.threshold)?;
    given.set("chroma_threshold", &mut settings.chroma_threshold)?;
    given.set("samples", &mut settings.samples)?;
    given.set("compares_mean", &mut settings.compares_mean)?;
    let mut has_detail = settings.detail.is_some() || given.has_any("detail_");
    given.set("detail", &mut has_detail)?;
    let mut detail = settings.detail.take().unwrap_or_default();
    given.set("detail_most_difference", &mut detail.most_difference)?;
    given.set("detail_most_bend", &mut detail.most_bend)?;
    given.set("detail_is_gradual", &mut detail.is_gradual)?;
    given.set("detail_slopes", &mut detail.slopes)?;
    settings.detail = has_detail.then_some(detail);
    given.set("seed", &mut settings.seed)?;
    clip.deband(&settings).map_err(|error| error.to_string())
}

fn describe_film_grain(list: &mut Description) {
    let settings = FilmGrainSettings::default();
    list.has("radius", "The radius of the grains in samples, from 0.05 to 2. 0.1 by default. Larger grains are easier to see. They also reach farther from bright places into dark ones: at 1, a thin black line on white is gone.", &settings.radius);
    list.has("blur", "How soft the lens is that the grains are seen through: the standard deviation of a blur in samples, from 0.3 to 3. 0.8 by default. The picture gets softer with it too, and the grain weaker.", &settings.blur);
    list.has(
        "seed",
        "Another number gives other grain. 0 by default.",
        &settings.seed,
    );
    list.has(
        "is_static",
        "Whether all frames get their grains at the same places. Off by default.",
        &settings.is_static,
    );
}

fn film_grain(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = FilmGrainSettings::default();
    given.set("radius", &mut settings.radius)?;
    given.set("blur", &mut settings.blur)?;
    given.set("seed", &mut settings.seed)?;
    given.set("is_static", &mut settings.is_static)?;
    clip.film_grain(&settings)
        .map_err(|error| error.to_string())
}

fn describe_grain_mask(list: &mut Description) {
    list.needs::<f32>(
        "luma_scaling",
        "How much less there is of it in bright places. 10 is usual.",
    );
}

fn grain_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let luma_scaling: f32 = given.need("luma_scaling")?;
    clip.grain_mask(luma_scaling)
        .map_err(|error| error.to_string())
}

fn describe_contrast_adaptive_sharpen(list: &mut Description) {
    list.needs::<f32>("sharpness", "How much sharper, from 0 to 1.");
}

fn contrast_adaptive_sharpen(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let sharpness: f32 = given.need("sharpness")?;
    clip.contrast_adaptive_sharpen(sharpness)
        .map_err(|error| error.to_string())
}

fn describe_warp_sharp(list: &mut Description) {
    let settings = WarpSharpSettings::default();
    list.has("threshold", "The most that an edge counts, in steps of 8-bit video. Less sharpens less. 128 by default.", &settings.threshold);
    list.has(
        "blur",
        "How to blur the edges before moving samples. `wide` by default.",
        &settings.blur,
    );
    list.has("blur_passes", "How often to do that, up to 32. More sharpens less. 2 by default, which is good for `wide`. The original takes 3 for the other.", &settings.blur_passes);
    list.has("depth", "How far to move samples. Below 0 it blurs instead. 0 leaves the plane alone. From -128 to 127, and 16 by default.", &settings.depth);
    list.has(
        "chroma_depth",
        "The same for U and V. 8 by default.",
        &settings.chroma_depth,
    );
    list.has(
        "chroma",
        "Which edges U and V follow. `luma_edges` by default.",
        &settings.chroma,
    );
}

fn warp_sharp(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = WarpSharpSettings::default();
    given.set("threshold", &mut settings.threshold)?;
    given.set("blur", &mut settings.blur)?;
    given.set("blur_passes", &mut settings.blur_passes)?;
    given.set("depth", &mut settings.depth)?;
    given.set("chroma_depth", &mut settings.chroma_depth)?;
    given.set("chroma", &mut settings.chroma)?;
    clip.warp_sharp(&settings)
        .map_err(|error| error.to_string())
}

fn describe_deblock(list: &mut Description) {
    let settings = DeblockSettings::default();
    list.has("strength", "How strong to filter, from 0 to 60. Nothing happens if this and one of the offsets add up to less than 16. 25 by default.", &settings.strength);
    list.has("alpha_offset", "Added to the strength where it decides how large a step to filter, and how much. The sum is held to 0 to 60. 0 by default.", &settings.alpha_offset);
    list.has(
        "beta_offset",
        "Added to the strength where it decides how smooth both sides have to be. 0 by default.",
        &settings.beta_offset,
    );
    list.has(
        "filters_chroma",
        "Whether to filter U and V too. On by default.",
        &settings.filters_chroma,
    );
}

fn deblock(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DeblockSettings::default();
    given.set("strength", &mut settings.strength)?;
    given.set("alpha_offset", &mut settings.alpha_offset)?;
    given.set("beta_offset", &mut settings.beta_offset)?;
    given.set("filters_chroma", &mut settings.filters_chroma)?;
    clip.deblock(&settings).map_err(|error| error.to_string())
}

fn describe_remove_mosquito_noise(list: &mut Description) {
    let settings = MosquitoNoiseSettings::default();
    list.has("strength", "How far each sample goes towards the mean of the line through it, from 0 to 1. 0.5 by default.", &settings.strength);
    list.has("restore", "How much of the coarse picture comes back afterwards, from 0 to 1. 1 by default, so that only fine details are smoothed.", &settings.restore);
    list.has(
        "radius",
        "How many samples the line has to each side, 1 or 2. 2 by default.",
        &settings.radius,
    );
    list.has(
        "filters_chroma",
        "Whether to filter U and V too. False by default.",
        &settings.filters_chroma,
    );
}

fn remove_mosquito_noise(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = MosquitoNoiseSettings::default();
    given.set("strength", &mut settings.strength)?;
    given.set("restore", &mut settings.restore)?;
    given.set("radius", &mut settings.radius)?;
    given.set("filters_chroma", &mut settings.filters_chroma)?;
    clip.remove_mosquito_noise(&settings)
        .map_err(|error| error.to_string())
}

fn describe_match_edge_lines(list: &mut Description) {
    let settings = MatchEdgesSettings::default();
    list.has("left", "How many columns on the left are dirty, up to 32. Where U and V have half as many columns, so do their edges, rounded up. 0 by default, as for the other sides.", &settings.left);
    list.has("right", "How many columns on the right.", &settings.right);
    list.has("top", "How many rows at the top.", &settings.top);
    list.has("bottom", "How many rows at the bottom.", &settings.bottom);
    list.has("radius", "How many samples on both sides of each one in a line to compare, from 1 to 1000. Few follow dirt that changes along the line, such as 64, but remove more detail. `none`, the default, compares whole lines, which is best for dirt that is even.", &settings.radius);
    list.has("most_change", "The most that a row or column may change a sample, from 0 to 255, in steps of 8-bit video. Where both cross, it can be twice as much. 255 by default, which is no limit.", &settings.most_change);
    list.has(
        "planes",
        "Which planes to repair. All by default.",
        &settings.planes,
    );
}

fn match_edge_lines(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = MatchEdgesSettings::default();
    given.set("left", &mut settings.left)?;
    given.set("right", &mut settings.right)?;
    given.set("top", &mut settings.top)?;
    given.set("bottom", &mut settings.bottom)?;
    given.set("radius", &mut settings.radius)?;
    given.set("most_change", &mut settings.most_change)?;
    given.set("planes", &mut settings.planes)?;
    clip.match_edge_lines(&settings)
        .map_err(|error| error.to_string())
}

fn describe_edge_mask(list: &mut Description) {
    let settings = EdgeMaskSettings::default();
    list.has("blur", "How much to blur first, against noise: the standard deviation in luma samples, from 0 to 20. 1.5 by default.", &settings.blur);
    list.has(
        "operator",
        "How to measure edges. `prewitt` by default.",
        &settings.operator,
    );
    list.has(
        "scale",
        "Multiplies what the operator finds, above 0 and up to 1000. 1 by default.",
        &settings.scale,
    );
}

fn edge_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = EdgeMaskSettings::default();
    given.set("blur", &mut settings.blur)?;
    given.set("operator", &mut settings.operator)?;
    given.set("scale", &mut settings.scale)?;
    clip.edge_mask(&settings).map_err(|error| error.to_string())
}

fn describe_canny(list: &mut Description) {
    let settings = CannySettings::default();
    list.has("edges_blur", "How much to blur first, against noise: the standard deviation in luma samples, from 0 to 20. 1.5 by default.", &settings.edges.blur);
    list.has(
        "edges_operator",
        "How to measure edges. `prewitt` by default.",
        &settings.edges.operator,
    );
    list.has(
        "edges_scale",
        "Multiplies what the operator finds, above 0 and up to 1000. 1 by default.",
        &settings.edges.scale,
    );
    list.has(
        "high",
        "An edge starts where it is at least this strong, in steps of 8-bit video. 8 by default.",
        &settings.high,
    );
    list.has(
        "low",
        "It goes on while it is at least this strong: above 0 and at most `high`. 1 by default.",
        &settings.low,
    );
}

fn canny(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = CannySettings::default();
    given.set("edges_blur", &mut settings.edges.blur)?;
    given.set("edges_operator", &mut settings.edges.operator)?;
    given.set("edges_scale", &mut settings.edges.scale)?;
    given.set("high", &mut settings.high)?;
    given.set("low", &mut settings.low)?;
    clip.canny(&settings).map_err(|error| error.to_string())
}

fn describe_bwdif(list: &mut Description) {
    let settings = BwdifSettings::default();
    list.has("both_fields", "Makes a frame of each field, so twice as many, and motion stays smooth. If not, the second field only helps to fill in the first. On by default.", &settings.both_fields);
    list.has("order", "Which field comes first. `unspecified`, the default, goes by what each frame states, and leaves progressive frames as they are. The others treat every frame as interlaced. `progressive` is an error.", &settings.order);
    list.has("fallback", "A clip that another filter has deinterlaced, with as many frames as the result. Its samples are the guesses, but for places where the rows above and below differ more than the fields before and after.", &settings.fallback);
}

fn bwdif(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = BwdifSettings::default();
    given.set("both_fields", &mut settings.both_fields)?;
    given.set("order", &mut settings.order)?;
    given.set("fallback", &mut settings.fallback)?;
    clip.bwdif(&settings).map_err(|error| error.to_string())
}

fn describe_yadif(list: &mut Description) {
    let settings = YadifSettings::default();
    list.has(
        "both_fields",
        "The same as for `both_fields`. On by default.",
        &settings.both_fields,
    );
    list.has(
        "order",
        "The same as for `order`. `unspecified` by default.",
        &settings.order,
    );
    list.has("checks_rows", "Whether the rows further up and down also decide what is allowed. On by default: without it more details flicker less, but motion can leave combs.", &settings.checks_rows);
    list.has("fallback", "A clip that another filter has deinterlaced, with as many frames as the result. Its samples are the guesses.", &settings.fallback);
}

fn yadif(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = YadifSettings::default();
    given.set("both_fields", &mut settings.both_fields)?;
    given.set("order", &mut settings.order)?;
    given.set("checks_rows", &mut settings.checks_rows)?;
    given.set("fallback", &mut settings.fallback)?;
    clip.yadif(&settings).map_err(|error| error.to_string())
}

fn describe_tdeint(list: &mut Description) {
    let settings = TdeintSettings::default();
    list.has("both_fields", "Makes a frame of each field, so twice as many, and motion stays smooth. If not, the second field only helps to fill in the first. On by default.", &settings.both_fields);
    list.has("order", "Which field comes first. `unspecified`, the default, goes by what each frame states, and leaves progressive frames as they are. The others treat every frame as interlaced. `progressive` is an error.", &settings.order);
    list.has("fallback", "A clip that another filter has deinterlaced, with as many frames as the result. Its samples are used where the picture moves. Without one, those are a cubic mean of the rows above and below.", &settings.fallback);
    list.has("detects_motion", "Whether to look for motion. On by default. Without it every missing sample counts as moving, which only makes sense with a `comb_threshold`.", &settings.detects_motion);
    list.has("length", "For how many fields in a row a sample has to stand still, from 6 to 16. More make fewer mistakes, but find less that stands still. For the 10 that are the default, 19 fields around each moment are looked at.", &settings.length);
    list.has(
        "agreement",
        "Whether the rows above and below have to agree. `direction` by default.",
        &settings.agreement,
    );
    list.has(
        "contrast",
        "What makes a sample change more without motion. `compensated` by default.",
        &settings.contrast,
    );
    list.has(
        "neighbours",
        "Which samples around one count for its contrast. `eight` by default.",
        &settings.neighbours,
    );
    list.has(
        "noise",
        "By how much noise alone changes a sample, in addition to the contrast. 2 by default.",
        &settings.noise,
    );
    list.has(
        "min_threshold",
        "A sample that changes by no more than this stands still. 4 by default.",
        &settings.min_threshold,
    );
    list.has(
        "max_threshold",
        "One that changes by more than this moves. 75 by default. It wins over the other.",
        &settings.max_threshold,
    );
    list.has("still_neighbours", "A sample that may move or not stands still if that many of the 8 around it do: from 0 to 8, and 4 by default.", &settings.still_neighbours);
    list.has("comb_threshold", "If given, moving samples are only replaced where the frame looks combed, and this is by how much a row has to stand out for that. `none` by default: for video that is all interlaced, that is better.", &settings.comb_threshold);
    list.has(
        "comb_metric",
        "How to tell whether a sample is combed. `shape` by default.",
        &settings.comb_metric,
    );
    list.has("widened_by", "By how many samples to widen what moves to the left and right, up to 64, and half as many in planes with half the columns. None by default.", &settings.widened_by);
    list.has("links_planes", "Whether the colours move wherever the brightness does. For RGB, green and blue follow red. On by default.", &settings.links_planes);
}

fn tdeint(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = TdeintSettings::default();
    given.set("both_fields", &mut settings.both_fields)?;
    given.set("order", &mut settings.order)?;
    given.set("fallback", &mut settings.fallback)?;
    given.set("detects_motion", &mut settings.detects_motion)?;
    given.set("length", &mut settings.length)?;
    given.set("agreement", &mut settings.agreement)?;
    given.set("contrast", &mut settings.contrast)?;
    given.set("neighbours", &mut settings.neighbours)?;
    given.set("noise", &mut settings.noise)?;
    given.set("min_threshold", &mut settings.min_threshold)?;
    given.set("max_threshold", &mut settings.max_threshold)?;
    given.set("still_neighbours", &mut settings.still_neighbours)?;
    given.set("comb_threshold", &mut settings.comb_threshold)?;
    given.set("comb_metric", &mut settings.comb_metric)?;
    given.set("widened_by", &mut settings.widened_by)?;
    given.set("links_planes", &mut settings.links_planes)?;
    clip.tdeint(&settings).map_err(|error| error.to_string())
}

fn describe_match_fields(list: &mut Description) {
    let settings = FieldMatchSettings::default();
    list.has("order", "Which field comes first. `unspecified`, the default, goes by what each frame states, and leaves progressive frames as they are. `progressive` is an error.", &settings.order);
    list.has(
        "mode",
        "Which candidates to try, from 0 to 5 as in the originals. 1 by default.",
        &settings.mode,
    );
    list.has("matches_first_field", "Keeps the second field and looks for the best first one. If not, which is the default, it keeps the first field.", &settings.matches_first_field);
    list.has(
        "compares_chroma",
        "Whether U and V also take part in the comparison. On by default.",
        &settings.compares_chroma,
    );
    list.has(
        "ignored_rows",
        "Rows that are left out of the comparison, such as those with subtitles. None by default.",
        &settings.ignored_rows,
    );
    list.has(
        "comb_check",
        "When to look for a candidate with fewer combs, by default at scene changes.",
        &settings.comb_check,
    );
    list.has("comb_threshold", "By how many steps of 8-bit video a row has to stand out to be combed: from 0 to 255, 9 by default.", &settings.comb_threshold);
    list.has(
        "comb_limit",
        "How many combed samples in a block make a combed frame. 80 by default.",
        &settings.comb_limit,
    );
    list.has(
        "finds_chroma_combs",
        "Whether combs in U and V count too. On by default.",
        &settings.finds_chroma_combs,
    );
    list.has(
        "block_width",
        "Width of a block: a power of 2 from 4 to 512, 16 by default.",
        &settings.block_width,
    );
    list.has(
        "block_height",
        "Its height, with the same limits and default.",
        &settings.block_height,
    );
    list.has("scene_percent", "From how much difference in percent of the possible one on a scene changes. 12 by default.", &settings.scene_percent);
    list.has("output", "Takes the fields of the result from this clip, not from the one that is examined. Any format and size will do, but it needs as many frames.", &settings.output);
    list.has("fallback", "A deinterlaced version of the clip that gives the result, in the same format and size and with the same colours. Its frames replace those that are still combed.", &settings.fallback);
}

fn match_fields(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = FieldMatchSettings::default();
    given.set("order", &mut settings.order)?;
    given.set("mode", &mut settings.mode)?;
    given.set("matches_first_field", &mut settings.matches_first_field)?;
    given.set("compares_chroma", &mut settings.compares_chroma)?;
    given.set("ignored_rows", &mut settings.ignored_rows)?;
    given.set("comb_check", &mut settings.comb_check)?;
    given.set("comb_threshold", &mut settings.comb_threshold)?;
    given.set("comb_limit", &mut settings.comb_limit)?;
    given.set("finds_chroma_combs", &mut settings.finds_chroma_combs)?;
    given.set("block_width", &mut settings.block_width)?;
    given.set("block_height", &mut settings.block_height)?;
    given.set("scene_percent", &mut settings.scene_percent)?;
    given.set("output", &mut settings.output)?;
    given.set("fallback", &mut settings.fallback)?;
    clip.match_fields(&settings)
        .map_err(|error| error.to_string())
}

fn describe_decimate(list: &mut Description) {
    let settings = DecimateSettings::default();
    list.has(
        "cycle",
        "One of this many frames goes: from 2 to 25, 5 by default.",
        &settings.cycle,
    );
    list.has(
        "compares_chroma",
        "Whether U and V count too. On by default, and always in RGB.",
        &settings.compares_chroma,
    );
    list.has("duplicate_percent", "Below how much difference a frame is a repetition: in percent of the possible one in the first plane, in the block that changes most. 1.1 by default. The differences of the other planes are added, so they can reach more than 100 percent.", &settings.duplicate_percent);
    list.has("scene_percent", "Above how much difference a scene changes, in the same percent of the whole picture. If a cycle has no repetition, the first frame of a new scene goes. 15 by default.", &settings.scene_percent);
    list.has(
        "block_width",
        "Width of a block: a power of 2 from 4 to 512, 32 by default.",
        &settings.block_width,
    );
    list.has(
        "block_height",
        "Its height, with the same limits and default.",
        &settings.block_height,
    );
    list.has("output", "Takes the frames of the result from this clip, not from the one that is examined. Any format and size will do, but it needs as many frames.", &settings.output);
}

fn decimate(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DecimateSettings::default();
    given.set("cycle", &mut settings.cycle)?;
    given.set("compares_chroma", &mut settings.compares_chroma)?;
    given.set("duplicate_percent", &mut settings.duplicate_percent)?;
    given.set("scene_percent", &mut settings.scene_percent)?;
    given.set("block_width", &mut settings.block_width)?;
    given.set("block_height", &mut settings.block_height)?;
    given.set("output", &mut settings.output)?;
    clip.decimate(&settings).map_err(|error| error.to_string())
}

fn describe_separate_fields(list: &mut Description) {
    list.needs::<FieldOrder>(
        "order",
        "Which field was filmed first. Most DVDs and broadcasts have the top one first.",
    );
}

fn separate_fields(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let order: FieldOrder = given.need("order")?;
    clip.separate_fields(order)
        .map_err(|error| error.to_string())
}

fn describe_weave_fields(list: &mut Description) {
    list.needs::<FieldOrder>(
        "order",
        "Which field was filmed first. Most DVDs and broadcasts have the top one first.",
    );
}

fn weave_fields(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let order: FieldOrder = given.need("order")?;
    clip.weave_fields(order).map_err(|error| error.to_string())
}

fn describe_sangnom(list: &mut Description) {
    list.needs::<FilledRows>("rows", "Which rows to make.");
    let settings = SangnomSettings::default();
    list.has("threshold", "How much the rows above and below may differ along an edge, for each plane, in steps of 8-bit video from 0 to 128. Where they differ more in every direction, the mean of the samples right above and below is taken. By default 48 each.", &settings.threshold);
}

fn sangnom(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let rows: FilledRows = given.need("rows")?;
    let mut settings = SangnomSettings::default();
    given.set("threshold", &mut settings.threshold)?;
    clip.sangnom(rows, &settings)
        .map_err(|error| error.to_string())
}

fn describe_nnedi3(list: &mut Description) {
    list.needs::<FilledRows>("rows", "Which rows to make.");
    let settings = Nnedi3Settings::default();
    list.has(
        "window",
        "How much of the picture around a sample the network looks at. 32 by 4 by default.",
        &settings.window,
    );
    list.has(
        "neurons",
        "How many neurons the network has. More are slower and a little better. 32 by default.",
        &settings.neurons,
    );
    list.has("both_networks", "Takes the mean of two networks that learned from different pictures. It costs twice the time, and is advised to double the height. Off by default.", &settings.both_networks);
    list.has(
        "trained_for",
        "What the network was trained for. `absolute_error` by default.",
        &settings.trained_for,
    );
    list.has(
        "prescreen",
        "Where to use the network at all. `level0` by default.",
        &settings.prescreen,
    );
}

fn nnedi3(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let rows: FilledRows = given.need("rows")?;
    let mut settings = Nnedi3Settings::default();
    given.set("window", &mut settings.window)?;
    given.set("neurons", &mut settings.neurons)?;
    given.set("both_networks", &mut settings.both_networks)?;
    given.set("trained_for", &mut settings.trained_for)?;
    given.set("prescreen", &mut settings.prescreen)?;
    clip.nnedi3(rows, &settings)
        .map_err(|error| error.to_string())
}

fn describe_eedi2(list: &mut Description) {
    list.needs::<FilledRows>("rows", "Which rows to make.");
    let settings = Eedi2Settings::default();
    list.has(
        "steepness",
        "How steep an edge has to be, up to 510. 10 by default. Lower values find weaker edges.",
        &settings.steepness,
    );
    list.has("line_contrast", "How much a line has to stand out from both sides, up to 1020. 20 by default. Lower values find weaker lines.", &settings.line_contrast);
    list.has("variance", "How much 3 by 3 samples have to vary to be on an edge, up to 20000. This is the variance. 20 by default.", &settings.variance);
    list.has(
        "erode_below",
        "Samples with fewer edges than this around them are not edges. 2 by default.",
        &settings.erode_below,
    );
    list.has(
        "dilate_from",
        "Samples with at least this many edges around them become edges. 4 by default.",
        &settings.dilate_from,
    );
    list.has("most_reach", "How far to look for the direction of an edge, from 1 to 29 samples. 24 by default. In 4:2:0 and 4:2:2 it is half as far for the colours. More follows flatter edges, and makes more mistakes.", &settings.most_reach);
    list.has("tolerance", "How much samples along an edge can differ, up to 256. 50 by default. More finds more directions, and makes more mistakes.", &settings.tolerance);
    list.has("checks_directions", "Whether to drop directions that do not fit those around them, after the rows are made. On by default.", &settings.checks_directions);
    list.has(
        "checks_corners",
        "Whether to look for corners and junctions, and drop the directions there. Off by default.",
        &settings.checks_corners,
    );
}

fn eedi2(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let rows: FilledRows = given.need("rows")?;
    let mut settings = Eedi2Settings::default();
    given.set("steepness", &mut settings.steepness)?;
    given.set("line_contrast", &mut settings.line_contrast)?;
    given.set("variance", &mut settings.variance)?;
    given.set("erode_below", &mut settings.erode_below)?;
    given.set("dilate_from", &mut settings.dilate_from)?;
    given.set("most_reach", &mut settings.most_reach)?;
    given.set("tolerance", &mut settings.tolerance)?;
    given.set("checks_directions", &mut settings.checks_directions)?;
    given.set("checks_corners", &mut settings.checks_corners)?;
    clip.eedi2(rows, &settings)
        .map_err(|error| error.to_string())
}

fn describe_eedi3(list: &mut Description) {
    list.needs::<FilledRows>("rows", "Which rows to make.");
    let settings = Eedi3Settings::default();
    list.has("connects", "How much it counts that the samples around fit along a direction, from 0 to 1: `alpha` of the original. More connects more lines, and makes more mistakes. 0.2 by default.", &settings.connects);
    list.has("steepens", "How much flat directions cost, from 0 to 1: `beta`. More keeps to steep ones. With `connects` it is at most 1 together. What is left of 1 counts how much the made sample differs from those above and below. 0.25 by default.", &settings.steepens);
    list.has("straightens", "How much it costs to change the direction by one sample, from 0 to 10000: `gamma`. 20 by default.", &settings.straightens);
    list.has(
        "radius",
        "How many samples on each side count for `connects`, up to 3: `nrad`. 2 by default.",
        &settings.radius,
    );
    list.has("most_reach", "How many samples to the side a direction may reach, from 1 to 40: `mdis`. More takes more time and memory. 20 by default.", &settings.most_reach);
    list.has(
        "check",
        "How to check the directions that were found. On by default.",
        &settings.check.is_some(),
    );
    let check = settings.check.unwrap_or_default();
    list.has(
        "check_strictness",
        "Which of the two sides counts: `vcheck`. `mean` by default.",
        &check.strictness,
    );
    list.has("check_difference", "From which difference to the samples right above and below on only the `fallback` is taken, in steps of 8-bit video: `vthresh0`. 32 by default.", &check.difference);
    list.has("check_change", "The same for how much more the picture changes along the direction than straight down: `vthresh1`. 64 by default.", &check.change);
    list.has("check_reach", "Directions that reach less far to the side than this are mixed with the `fallback`: `vthresh2`. 4 by default.", &check.reach);
    list.has("fallback", "What to take where a direction fails the check, or goes straight down: `sclip`. This clip has the format, size and length of the result, such as that of `nnedi3`. By default the samples above and below are taken. Without a check it is not used.", &settings.fallback);
}

fn eedi3(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let rows: FilledRows = given.need("rows")?;
    let mut settings = Eedi3Settings::default();
    given.set("connects", &mut settings.connects)?;
    given.set("steepens", &mut settings.steepens)?;
    given.set("straightens", &mut settings.straightens)?;
    given.set("radius", &mut settings.radius)?;
    given.set("most_reach", &mut settings.most_reach)?;
    let mut has_check = settings.check.is_some() || given.has_any("check_");
    given.set("check", &mut has_check)?;
    let mut check = settings.check.take().unwrap_or_default();
    given.set("check_strictness", &mut check.strictness)?;
    given.set("check_difference", &mut check.difference)?;
    given.set("check_change", &mut check.change)?;
    given.set("check_reach", &mut check.reach)?;
    settings.check = has_check.then_some(check);
    given.set("fallback", &mut settings.fallback)?;
    clip.eedi3(rows, &settings)
        .map_err(|error| error.to_string())
}

fn describe_enlarge(list: &mut Description) {
    let settings = EnlargeSettings::default();
    list.has(
        "times",
        "How many times as wide and as high the picture gets: 2, 4 or 8. By default 2.",
        &settings.times,
    );
    list.has(
        "sides",
        "Which sides get longer. Both by default.",
        &settings.sides,
    );
    list.has(
        "doubler",
        "What makes the new samples. By default `nnedi3` with its default settings.",
        &settings.doubler,
    );
}

fn enlarge(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = EnlargeSettings::default();
    given.set("times", &mut settings.times)?;
    given.set("sides", &mut settings.sides)?;
    given.set("doubler", &mut settings.doubler)?;
    clip.enlarge(&settings).map_err(|error| error.to_string())
}

fn describe_descale(list: &mut Description) {
    list.needs::<usize>("width", "In pixels.");
    list.needs::<usize>("height", "In pixels.");
    let settings = DescaleSettings::default();
    list.has("kernel", "The curve that was used. A wrong one gives halos or a blurred picture. `bilinear` by default.", &settings.kernel);
    list.has(
        "beyond_edges",
        "What was taken for samples beyond the edges. `mirrored` by default.",
        &settings.beyond_edges,
    );
    list.has(
        "area",
        "Which part of the small picture was enlarged. `none`, the default, for all of it.",
        &settings.area,
    );
}

fn descale(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let width: usize = given.need("width")?;
    let height: usize = given.need("height")?;
    let mut settings = DescaleSettings::default();
    given.set("kernel", &mut settings.kernel)?;
    given.set("beyond_edges", &mut settings.beyond_edges)?;
    given.set("area", &mut settings.area)?;
    clip.descale(width, height, &settings)
        .map_err(|error| error.to_string())
}

fn describe_ffdnet(list: &mut Description) {
    list.needs::<PathBuf>(
        "weights",
        "The file with what the network has learned, which you have to get yourself.",
    );
    let settings = FfdnetSettings::default();
    list.has("strength", "How far samples usually are from the true ones, in steps of 8-bit video, from 0 to 100. 5 by default.", &settings.strength);
}

fn ffdnet(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let weights = given.weights("weights")?;
    let mut settings = FfdnetSettings::default();
    given.set("strength", &mut settings.strength)?;
    clip.ffdnet(&weights, &settings)
        .map_err(|error| error.to_string())
}

fn describe_dpir(list: &mut Description) {
    list.needs::<PathBuf>(
        "weights",
        "The file with what the network has learned, which you have to get yourself.",
    );
    let settings = DpirSettings::default();
    list.has(
        "removes",
        "What the weights were trained to remove. Noise by default.",
        &settings.removes,
    );
    list.has("strength", "How strong the damage is, from 0 to 100. For noise, it is how far samples usually are from the true ones, in steps of 8-bit video. For blocks, it is about 100 less the quality of a JPEG picture that looks as bad. 5 by default.", &settings.strength);
}

fn dpir(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let weights = given.weights("weights")?;
    let mut settings = DpirSettings::default();
    given.set("removes", &mut settings.removes)?;
    given.set("strength", &mut settings.strength)?;
    clip.dpir(&weights, &settings)
        .map_err(|error| error.to_string())
}

fn describe_artcnn(list: &mut Description) {
    list.needs::<PathBuf>(
        "weights",
        "The file with what the network has learned, which you have to get yourself.",
    );
}

fn artcnn(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let weights = given.weights("weights")?;
    clip.artcnn(&weights).map_err(|error| error.to_string())
}

fn describe_run_network(list: &mut Description) {
    list.needs::<PathBuf>(
        "model",
        "The file of the network, in the format ONNX, which you have to get yourself.",
    );
    let settings = RunNetworkSettings::default();
    list.has("extra_plane", "Fills one more plane, for networks that take one in addition to those of the clip. For those of DPIR it is the strength, where 1 is 255 steps of 8-bit video. From 0 to 1, and none by default.", &settings.extra_plane);
}

fn run_network(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let model = given.model("model")?;
    let mut settings = RunNetworkSettings::default();
    given.set("extra_plane", &mut settings.extra_plane)?;
    clip.run_network(&model, &settings)
        .map_err(|error| error.to_string())
}

fn describe_rife(list: &mut Description) {
    list.needs::<PathBuf>(
        "model",
        "The file of the network, in the format ONNX, which you have to get yourself.",
    );
    let settings = RifeSettings::default();
    list.has(
        "rate",
        "The new frame rate. Twice that of the clip by default.",
        &settings.rate,
    );
    list.has("scene_change", "From how large a difference between two frames on they show different scenes, as the mean over the whole picture, where 1 is the difference between black and white. Between two scenes no new picture is made: the nearer one is shown, or the earlier one halfway. From 0 to 1, where 1 is for never. 0.1 by default.", &settings.scene_change);
}

fn rife(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let model = given.model("model")?;
    let mut settings = RifeSettings::default();
    given.set("rate", &mut settings.rate)?;
    given.set("scene_change", &mut settings.scene_change)?;
    clip.rife(&model, &settings)
        .map_err(|error| error.to_string())
}

fn describe_degrain(list: &mut Description) {
    let settings = DegrainSettings::default();
    list.has("most_difference", "For each plane: a block that differs this much does not count, and one that differs less counts more. This is a sum over 64 samples of all planes, in steps of 8-bit video. From 0 to 16384, and 400 by default. 0 leaves a plane as it is.", &settings.most_difference);
    list.has("frames", "How many frames before and after each one to use at most, of those that the motion is known for. 6 by default, so all of them.", &settings.frames);
    list.has("shares", "How much a block that does not differ at all counts, first for the frames next to this one, then for those after them, and so on. The block itself counts 1. From 0 to 100, and 1 by default, which removes the most noise. With smaller numbers farther away, moving things stay clearer: `0.667,0.167,0,0,0,0` is a binomial blur over five frames.", &settings.shares);
    list.has("most_change", "How much a sample may change at most, in steps of 8-bit video. 255, the default, allows everything.", &settings.most_change);
    let search = motion::search();
    list.has(
        "search_in",
        "A clip in which to look for motion instead of this one, such as one with less noise.",
        &None::<Clip>,
    );
    list.has("block_size", "How many samples a block has along each side: 4, 8, 16 or 32. 8 by default. Large ones are surer, and small ones follow small things.", &search.block_size);
    list.has("overlap", "How many of those samples the next block shares, up to half of them. An even number, 4 by default. More hides the borders between blocks, and takes longer.", &search.overlap);
    list.has(
        "precision",
        "How exact the vectors are. `half` by default.",
        &search.precision,
    );
    list.has("smoothness", "How much a block should move as those around it, from 0 to 256. 16 by default: a vector that is one sample off costs as much as a difference of 16 steps of 8-bit video, added up over 64 samples.", &search.smoothness);
    list.has("scene_difference", "Blocks that differ by more than this count as changed, up to 16384. This is a sum over 64 samples, in steps of 8-bit video. 400 by default.", &search.scene_difference);
    list.has("scene_share", "If more than this share of the blocks has changed, the frames show different scenes, and there is no motion between them. From 0 to 1, and 0.5 by default.", &search.scene_share);
}

fn degrain(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DegrainSettings::default();
    given.set("most_difference", &mut settings.most_difference)?;
    given.set("frames", &mut settings.frames)?;
    given.set("shares", &mut settings.shares)?;
    given.set("most_change", &mut settings.most_change)?;
    let mut search = motion::search();
    search.frames = settings.frames;
    let mut search_in = None::<Clip>;
    given.set("search_in", &mut search_in)?;
    given.set("block_size", &mut search.block_size)?;
    given.set("overlap", &mut search.overlap)?;
    given.set("precision", &mut search.precision)?;
    given.set("smoothness", &mut search.smoothness)?;
    given.set("scene_difference", &mut search.scene_difference)?;
    given.set("scene_share", &mut search.scene_share)?;
    let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;
    clip.degrain(&motion, &settings)
        .map_err(|error| error.to_string())
}

fn describe_degrain_from(list: &mut Description) {
    list.needs::<Clip>("around", "The clip to take the frames around from.");
    let settings = DegrainSettings::default();
    list.has("most_difference", "For each plane: a block that differs this much does not count, and one that differs less counts more. This is a sum over 64 samples of all planes, in steps of 8-bit video. From 0 to 16384, and 400 by default. 0 leaves a plane as it is.", &settings.most_difference);
    list.has("frames", "How many frames before and after each one to use at most, of those that the motion is known for. 6 by default, so all of them.", &settings.frames);
    list.has("shares", "How much a block that does not differ at all counts, first for the frames next to this one, then for those after them, and so on. The block itself counts 1. From 0 to 100, and 1 by default, which removes the most noise. With smaller numbers farther away, moving things stay clearer: `0.667,0.167,0,0,0,0` is a binomial blur over five frames.", &settings.shares);
    list.has("most_change", "How much a sample may change at most, in steps of 8-bit video. 255, the default, allows everything.", &settings.most_change);
    let search = motion::search();
    list.has(
        "search_in",
        "A clip in which to look for motion instead of this one, such as one with less noise.",
        &None::<Clip>,
    );
    list.has("block_size", "How many samples a block has along each side: 4, 8, 16 or 32. 8 by default. Large ones are surer, and small ones follow small things.", &search.block_size);
    list.has("overlap", "How many of those samples the next block shares, up to half of them. An even number, 4 by default. More hides the borders between blocks, and takes longer.", &search.overlap);
    list.has(
        "precision",
        "How exact the vectors are. `half` by default.",
        &search.precision,
    );
    list.has("smoothness", "How much a block should move as those around it, from 0 to 256. 16 by default: a vector that is one sample off costs as much as a difference of 16 steps of 8-bit video, added up over 64 samples.", &search.smoothness);
    list.has("scene_difference", "Blocks that differ by more than this count as changed, up to 16384. This is a sum over 64 samples, in steps of 8-bit video. 400 by default.", &search.scene_difference);
    list.has("scene_share", "If more than this share of the blocks has changed, the frames show different scenes, and there is no motion between them. From 0 to 1, and 0.5 by default.", &search.scene_share);
}

fn degrain_from(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let around: Clip = given.need("around")?;
    let mut settings = DegrainSettings::default();
    given.set("most_difference", &mut settings.most_difference)?;
    given.set("frames", &mut settings.frames)?;
    given.set("shares", &mut settings.shares)?;
    given.set("most_change", &mut settings.most_change)?;
    let mut search = motion::search();
    search.frames = settings.frames;
    let mut search_in = None::<Clip>;
    given.set("search_in", &mut search_in)?;
    given.set("block_size", &mut search.block_size)?;
    given.set("overlap", &mut search.overlap)?;
    given.set("precision", &mut search.precision)?;
    given.set("smoothness", &mut search.smoothness)?;
    given.set("scene_difference", &mut search.scene_difference)?;
    given.set("scene_share", &mut search.scene_share)?;
    let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;
    clip.degrain_from(around, &motion, &settings)
        .map_err(|error| error.to_string())
}

fn describe_compensate(list: &mut Description) {
    let settings = CompensateSettings::default();
    list.has("offset", "Which frame to move, counted from this one: -1, the default, is the one before, and 1 is the next one.", &settings.offset);
    list.has("most_difference", "Blocks that differ this much or more are taken from this frame instead. This is a sum over 64 samples of all planes, in steps of 8-bit video, from 0 to 16384. 10000 by default.", &settings.most_difference);
    let search = motion::search();
    list.has(
        "search_in",
        "A clip in which to look for motion instead of this one, such as one with less noise.",
        &None::<Clip>,
    );
    list.has("block_size", "How many samples a block has along each side: 4, 8, 16 or 32. 8 by default. Large ones are surer, and small ones follow small things.", &search.block_size);
    list.has("overlap", "How many of those samples the next block shares, up to half of them. An even number, 4 by default. More hides the borders between blocks, and takes longer.", &search.overlap);
    list.has(
        "precision",
        "How exact the vectors are. `half` by default.",
        &search.precision,
    );
    list.has("smoothness", "How much a block should move as those around it, from 0 to 256. 16 by default: a vector that is one sample off costs as much as a difference of 16 steps of 8-bit video, added up over 64 samples.", &search.smoothness);
    list.has("scene_difference", "Blocks that differ by more than this count as changed, up to 16384. This is a sum over 64 samples, in steps of 8-bit video. 400 by default.", &search.scene_difference);
    list.has("scene_share", "If more than this share of the blocks has changed, the frames show different scenes, and there is no motion between them. From 0 to 1, and 0.5 by default.", &search.scene_share);
}

fn compensate(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = CompensateSettings::default();
    given.set("offset", &mut settings.offset)?;
    given.set("most_difference", &mut settings.most_difference)?;
    let mut search = motion::search();
    search.frames = motion::as_far_as(settings.offset);
    let mut search_in = None::<Clip>;
    given.set("search_in", &mut search_in)?;
    given.set("block_size", &mut search.block_size)?;
    given.set("overlap", &mut search.overlap)?;
    given.set("precision", &mut search.precision)?;
    given.set("smoothness", &mut search.smoothness)?;
    given.set("scene_difference", &mut search.scene_difference)?;
    given.set("scene_share", &mut search.scene_share)?;
    let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;
    clip.compensate(&motion, &settings)
        .map_err(|error| error.to_string())
}

fn describe_interpolate(list: &mut Description) {
    let settings = InterpolateSettings::default();
    list.has(
        "rate",
        "The new frame rate. Twice that of the clip by default.",
        &settings.rate,
    );
    let search = motion::search();
    list.has(
        "search_in",
        "A clip in which to look for motion instead of this one, such as one with less noise.",
        &None::<Clip>,
    );
    list.has("block_size", "How many samples a block has along each side: 4, 8, 16 or 32. 8 by default. Large ones are surer, and small ones follow small things.", &search.block_size);
    list.has("overlap", "How many of those samples the next block shares, up to half of them. An even number, 4 by default. More hides the borders between blocks, and takes longer.", &search.overlap);
    list.has(
        "precision",
        "How exact the vectors are. `half` by default.",
        &search.precision,
    );
    list.has("smoothness", "How much a block should move as those around it, from 0 to 256. 16 by default: a vector that is one sample off costs as much as a difference of 16 steps of 8-bit video, added up over 64 samples.", &search.smoothness);
    list.has("scene_difference", "Blocks that differ by more than this count as changed, up to 16384. This is a sum over 64 samples, in steps of 8-bit video. 400 by default.", &search.scene_difference);
    list.has("scene_share", "If more than this share of the blocks has changed, the frames show different scenes, and there is no motion between them. From 0 to 1, and 0.5 by default.", &search.scene_share);
}

fn interpolate(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = InterpolateSettings::default();
    given.set("rate", &mut settings.rate)?;
    let mut search = motion::search();
    search.frames = 1;
    let mut search_in = None::<Clip>;
    given.set("search_in", &mut search_in)?;
    given.set("block_size", &mut search.block_size)?;
    given.set("overlap", &mut search.overlap)?;
    given.set("precision", &mut search.precision)?;
    given.set("smoothness", &mut search.smoothness)?;
    given.set("scene_difference", &mut search.scene_difference)?;
    given.set("scene_share", &mut search.scene_share)?;
    let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;
    clip.interpolate(&motion, &settings)
        .map_err(|error| error.to_string())
}

fn describe_rebuild_frames(list: &mut Description) {
    let settings = RebuildSettings::default();
    list.has(
        "numbers",
        "Their numbers, counted from 0, in any order. None by default.",
        &settings.numbers,
    );
    list.has(
        "reason",
        "What is wrong with them. `damaged` by default.",
        &settings.reason,
    );
    let search = motion::search();
    list.has(
        "search_in",
        "A clip in which to look for motion instead of this one, such as one with less noise.",
        &None::<Clip>,
    );
    list.has("block_size", "How many samples a block has along each side: 4, 8, 16 or 32. 8 by default. Large ones are surer, and small ones follow small things.", &search.block_size);
    list.has("overlap", "How many of those samples the next block shares, up to half of them. An even number, 4 by default. More hides the borders between blocks, and takes longer.", &search.overlap);
    list.has(
        "precision",
        "How exact the vectors are. `half` by default.",
        &search.precision,
    );
    list.has("smoothness", "How much a block should move as those around it, from 0 to 256. 16 by default: a vector that is one sample off costs as much as a difference of 16 steps of 8-bit video, added up over 64 samples.", &search.smoothness);
    list.has("scene_difference", "Blocks that differ by more than this count as changed, up to 16384. This is a sum over 64 samples, in steps of 8-bit video. 400 by default.", &search.scene_difference);
    list.has("scene_share", "If more than this share of the blocks has changed, the frames show different scenes, and there is no motion between them. From 0 to 1, and 0.5 by default.", &search.scene_share);
}

fn rebuild_frames(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = RebuildSettings::default();
    given.set("numbers", &mut settings.numbers)?;
    given.set("reason", &mut settings.reason)?;
    let mut search = motion::search();
    search.frames = motion::in_a_row(&settings.numbers, clip.info().frame_count);
    let mut search_in = None::<Clip>;
    given.set("search_in", &mut search_in)?;
    given.set("block_size", &mut search.block_size)?;
    given.set("overlap", &mut search.overlap)?;
    given.set("precision", &mut search.precision)?;
    given.set("smoothness", &mut search.smoothness)?;
    given.set("scene_difference", &mut search.scene_difference)?;
    given.set("scene_share", &mut search.scene_share)?;
    let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;
    clip.rebuild_frames(&motion, &settings)
        .map_err(|error| error.to_string())
}

fn describe_motion_blur(list: &mut Description) {
    let settings = MotionBlurSettings::default();
    list.has("shutter", "How long the shutter is open, as a share of the time from one frame to the next. From 0 to 2, and 0.5 by default, as is common for films.", &settings.shutter);
    list.has("step", "How far apart the samples are at most that are read along the way, from 0.25 to 16. 1 by default. More is faster, and rougher. Ways longer than 64 times this have 64 reads.", &settings.step);
    let search = motion::search();
    list.has(
        "search_in",
        "A clip in which to look for motion instead of this one, such as one with less noise.",
        &None::<Clip>,
    );
    list.has("block_size", "How many samples a block has along each side: 4, 8, 16 or 32. 8 by default. Large ones are surer, and small ones follow small things.", &search.block_size);
    list.has("overlap", "How many of those samples the next block shares, up to half of them. An even number, 4 by default. More hides the borders between blocks, and takes longer.", &search.overlap);
    list.has(
        "precision",
        "How exact the vectors are. `half` by default.",
        &search.precision,
    );
    list.has("smoothness", "How much a block should move as those around it, from 0 to 256. 16 by default: a vector that is one sample off costs as much as a difference of 16 steps of 8-bit video, added up over 64 samples.", &search.smoothness);
    list.has("scene_difference", "Blocks that differ by more than this count as changed, up to 16384. This is a sum over 64 samples, in steps of 8-bit video. 400 by default.", &search.scene_difference);
    list.has("scene_share", "If more than this share of the blocks has changed, the frames show different scenes, and there is no motion between them. From 0 to 1, and 0.5 by default.", &search.scene_share);
}

fn motion_blur(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = MotionBlurSettings::default();
    given.set("shutter", &mut settings.shutter)?;
    given.set("step", &mut settings.step)?;
    let mut search = motion::search();
    search.frames = 1;
    let mut search_in = None::<Clip>;
    given.set("search_in", &mut search_in)?;
    given.set("block_size", &mut search.block_size)?;
    given.set("overlap", &mut search.overlap)?;
    given.set("precision", &mut search.precision)?;
    given.set("smoothness", &mut search.smoothness)?;
    given.set("scene_difference", &mut search.scene_difference)?;
    given.set("scene_share", &mut search.scene_share)?;
    let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;
    clip.motion_blur(&motion, &settings)
        .map_err(|error| error.to_string())
}

fn describe_motion_mask(list: &mut Description) {
    let settings = MotionMaskSettings::default();
    list.has(
        "kind",
        "What makes the mask bright. `length:100` by default.",
        &settings.kind,
    );
    list.has(
        "offset",
        "The motion to which frame, counted from this one. -1, the default, is the one before.",
        &settings.offset,
    );
    list.has("gamma", "A curve: below 1 small numbers get brighter, and above 1 darker. From 0.01 to 100, and 1 by default.", &settings.gamma);
    list.has("other_scene", "How bright the mask is if the other frame shows another scene or is not there, from 0 to 1. 0 by default. `other_scene` does not use it.", &settings.other_scene);
    let search = motion::search();
    list.has(
        "search_in",
        "A clip in which to look for motion instead of this one, such as one with less noise.",
        &None::<Clip>,
    );
    list.has("block_size", "How many samples a block has along each side: 4, 8, 16 or 32. 8 by default. Large ones are surer, and small ones follow small things.", &search.block_size);
    list.has("overlap", "How many of those samples the next block shares, up to half of them. An even number, 4 by default. More hides the borders between blocks, and takes longer.", &search.overlap);
    list.has(
        "precision",
        "How exact the vectors are. `half` by default.",
        &search.precision,
    );
    list.has("smoothness", "How much a block should move as those around it, from 0 to 256. 16 by default: a vector that is one sample off costs as much as a difference of 16 steps of 8-bit video, added up over 64 samples.", &search.smoothness);
    list.has("scene_difference", "Blocks that differ by more than this count as changed, up to 16384. This is a sum over 64 samples, in steps of 8-bit video. 400 by default.", &search.scene_difference);
    list.has("scene_share", "If more than this share of the blocks has changed, the frames show different scenes, and there is no motion between them. From 0 to 1, and 0.5 by default.", &search.scene_share);
}

fn motion_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = MotionMaskSettings::default();
    given.set("kind", &mut settings.kind)?;
    given.set("offset", &mut settings.offset)?;
    given.set("gamma", &mut settings.gamma)?;
    given.set("other_scene", &mut settings.other_scene)?;
    let mut search = motion::search();
    search.frames = motion::as_far_as(settings.offset);
    let mut search_in = None::<Clip>;
    given.set("search_in", &mut search_in)?;
    given.set("block_size", &mut search.block_size)?;
    given.set("overlap", &mut search.overlap)?;
    given.set("precision", &mut search.precision)?;
    given.set("smoothness", &mut search.smoothness)?;
    given.set("scene_difference", &mut search.scene_difference)?;
    given.set("scene_share", &mut search.scene_share)?;
    let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;
    clip.motion_mask(&motion, &settings)
        .map_err(|error| error.to_string())
}

fn describe_compensate_camera(list: &mut Description) {
    let settings = CameraCompensateSettings::default();
    list.has(
        "offset",
        "The frame to show, counted from this one. -1, the default, is the one before.",
        &settings.offset,
    );
    list.has(
        "beyond_edges",
        "What to show where that frame has nothing. `repeat` by default.",
        &settings.beyond_edges,
    );
    let search = motion::search_for_camera();
    list.has(
        "search_in",
        "A clip in which to look for motion instead of this one, such as one with less noise.",
        &None::<Clip>,
    );
    list.has("block_size", "How many samples a block has along each side: 4, 8, 16 or 32. Large ones are surer, and small ones follow small things.", &search.block_size);
    list.has("overlap", "How many of those samples the next block shares, up to half of them. An even number. More hides the borders between blocks, and takes longer.", &search.overlap);
    list.has(
        "precision",
        "How exact the vectors are. `half` by default.",
        &search.precision,
    );
    list.has("smoothness", "How much a block should move as those around it, from 0 to 256. 16 by default: a vector that is one sample off costs as much as a difference of 16 steps of 8-bit video, added up over 64 samples.", &search.smoothness);
    list.has("scene_difference", "Blocks that differ by more than this count as changed, up to 16384. This is a sum over 64 samples, in steps of 8-bit video. 400 by default.", &search.scene_difference);
    list.has("scene_share", "If more than this share of the blocks has changed, the frames show different scenes, and there is no motion between them. From 0 to 1, and 0.5 by default.", &search.scene_share);
    let camera = CameraSettings::default();
    list.has(
        "moves",
        "What the camera can do. `all` by default.",
        &camera.moves,
    );
    list.has("share", "If less than this share of the blocks moves with the camera, its movement is not known. From 0 to 1, and 0.25 by default.", &camera.share);
}

fn compensate_camera(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = CameraCompensateSettings::default();
    given.set("offset", &mut settings.offset)?;
    given.set("beyond_edges", &mut settings.beyond_edges)?;
    let mut search = motion::search_for_camera();
    search.frames = motion::as_far_as(settings.offset);
    let mut search_in = None::<Clip>;
    given.set("search_in", &mut search_in)?;
    given.set("block_size", &mut search.block_size)?;
    given.set("overlap", &mut search.overlap)?;
    given.set("precision", &mut search.precision)?;
    given.set("smoothness", &mut search.smoothness)?;
    given.set("scene_difference", &mut search.scene_difference)?;
    given.set("scene_share", &mut search.scene_share)?;
    let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;
    let mut camera = CameraSettings::default();
    given.set("moves", &mut camera.moves)?;
    given.set("share", &mut camera.share)?;
    let camera = motion::find_camera(&clip, &motion, &camera)?;
    clip.compensate_camera(&camera, &settings)
        .map_err(|error| error.to_string())
}

fn describe_steady_camera(list: &mut Description) {
    let settings = SteadySettings::default();
    list.has("frames", "How many frames before and after each one say how the camera would move if it did not shake, from 1 to 60. 7 by default. More frames also take away slower shaking. But they change even zooms and turns, and need more memory.", &settings.frames);
    list.has("most_shift", "How many samples any place of the picture is moved at most, from 0 to 1000. 16 by default. Where more is needed, some of the shaking stays.", &settings.most_shift);
    list.has(
        "beyond_edges",
        "What to show where a moved frame has nothing. `repeat` by default.",
        &settings.beyond_edges,
    );
    let search = motion::search_for_camera();
    list.has(
        "search_in",
        "A clip in which to look for motion instead of this one, such as one with less noise.",
        &None::<Clip>,
    );
    list.has("block_size", "How many samples a block has along each side: 4, 8, 16 or 32. Large ones are surer, and small ones follow small things.", &search.block_size);
    list.has("overlap", "How many of those samples the next block shares, up to half of them. An even number. More hides the borders between blocks, and takes longer.", &search.overlap);
    list.has(
        "precision",
        "How exact the vectors are. `half` by default.",
        &search.precision,
    );
    list.has("smoothness", "How much a block should move as those around it, from 0 to 256. 16 by default: a vector that is one sample off costs as much as a difference of 16 steps of 8-bit video, added up over 64 samples.", &search.smoothness);
    list.has("scene_difference", "Blocks that differ by more than this count as changed, up to 16384. This is a sum over 64 samples, in steps of 8-bit video. 400 by default.", &search.scene_difference);
    list.has("scene_share", "If more than this share of the blocks has changed, the frames show different scenes, and there is no motion between them. From 0 to 1, and 0.5 by default.", &search.scene_share);
    let camera = CameraSettings::default();
    list.has(
        "moves",
        "What the camera can do. `all` by default.",
        &camera.moves,
    );
    list.has("share", "If less than this share of the blocks moves with the camera, its movement is not known. From 0 to 1, and 0.25 by default.", &camera.share);
}

fn steady_camera(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = SteadySettings::default();
    given.set("frames", &mut settings.frames)?;
    given.set("most_shift", &mut settings.most_shift)?;
    given.set("beyond_edges", &mut settings.beyond_edges)?;
    let mut search = motion::search_for_camera();
    search.frames = 1;
    let mut search_in = None::<Clip>;
    given.set("search_in", &mut search_in)?;
    given.set("block_size", &mut search.block_size)?;
    given.set("overlap", &mut search.overlap)?;
    given.set("precision", &mut search.precision)?;
    given.set("smoothness", &mut search.smoothness)?;
    given.set("scene_difference", &mut search.scene_difference)?;
    given.set("scene_share", &mut search.scene_share)?;
    let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;
    let mut camera = CameraSettings::default();
    given.set("moves", &mut camera.moves)?;
    given.set("share", &mut camera.share)?;
    let camera = motion::find_camera(&clip, &motion, &camera)?;
    clip.steady_camera(&camera, &settings)
        .map_err(|error| error.to_string())
}

fn describe_tweak(list: &mut Description) {
    let settings = TweakSettings::default();
    list.has("hue", "How far to turn all colours around the colour circle, in degrees from -360 to 360. 0 by default.", &settings.hue);
    list.has(
        "saturation",
        "How strong colours are, from 0 for none to 100. 1, the default, leaves them alone.",
        &settings.saturation,
    );
    list.has(
        "brightness",
        "What to add, in steps of 8-bit video, from -255 to 255. 0 by default.",
        &settings.brightness,
    );
    list.has(
        "contrast",
        "How far samples are from black, from 0 to 100. 1, the default, leaves them alone.",
        &settings.contrast,
    );
    list.has("holds_range", "Holds changed planes to black and white, and U and V to the colours between. Otherwise samples of limited range may use the room beyond. Does nothing to floats, which are always held to that. On by default.", &settings.holds_range);
}

fn tweak(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = TweakSettings::default();
    given.set("hue", &mut settings.hue)?;
    given.set("saturation", &mut settings.saturation)?;
    given.set("brightness", &mut settings.brightness)?;
    given.set("contrast", &mut settings.contrast)?;
    given.set("holds_range", &mut settings.holds_range)?;
    clip.tweak(&settings).map_err(|error| error.to_string())
}

fn describe_clahe(list: &mut Description) {
    let settings = ClaheSettings::default();
    list.has("limit", "How far contrast may grow where many samples of a tile are nearly the same, such as in the sky, from 1 to 256. That is about how many times it grows at most. 7 by default. The higher, the more noise shows.\nEven areas get brighter with it: with 7, a black frame becomes 8 steps of 8-bit video, and with 256, white. At 1, contrast hardly grows, but dark pictures still get brighter.", &settings.limit);
    list.has("columns", "How many tiles there are in a row, from 1 to 16. 3 by default. More tiles bring out smaller things. A tile should have some thousand samples: with a few, the result means little.", &settings.columns);
    list.has(
        "rows",
        "How many rows of tiles there are, from 1 to 16. 3 by default.",
        &settings.rows,
    );
}

fn clahe(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = ClaheSettings::default();
    given.set("limit", &mut settings.limit)?;
    given.set("columns", &mut settings.columns)?;
    given.set("rows", &mut settings.rows)?;
    clip.clahe(&settings).map_err(|error| error.to_string())
}

fn describe_tone_map(list: &mut Description) {
    list.needs::<ToneCurve>("curve", "Which curve to squeeze light with, and up to which light. 1 is the white of ordinary video, and HDR made for 1000 candela per square metre has its peak at 4.9.");
    list.needs::<f32>(
        "exposure",
        "What to multiply all light by first. 1 leaves it.",
    );
}

fn tone_map(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let curve: ToneCurve = given.need("curve")?;
    let exposure: f32 = given.need("exposure")?;
    clip.tone_map(curve, exposure)
        .map_err(|error| error.to_string())
}

fn describe_hdr_to_sdr(list: &mut Description) {
    let settings = HdrToSdrSettings::default();
    list.has(
        "brightness",
        "How bright the video is. By default it is measured, with 24 frames before.",
        &settings.brightness,
    );
    list.has(
        "gamut",
        "Which colours it uses. Those of digital cinema by default.",
        &settings.gamut,
    );
    list.has(
        "mapping",
        "Where colours go that ordinary video cannot show. `perceptual` by default.",
        &settings.mapping,
    );
    list.has("curve", "How the brightness is fitted into that of ordinary video. `spline` with a contrast of 0.5 by default.", &settings.curve);
    list.has(
        "detail",
        "Keeps contrast in small details.",
        &settings.detail.is_some(),
    );
    let detail = settings.detail.unwrap_or_default();
    list.has("detail_strength", "How much of the contrast to keep, from 0 to 2. 1 is all of it. Much can leave halos around edges. 0.3 by default.", &detail.strength);
    list.has(
        "detail_size",
        "How large details are, in samples from 1 to 10. 3.5 by default.",
        &detail.size,
    );
}

fn hdr_to_sdr(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = HdrToSdrSettings::default();
    given.set("brightness", &mut settings.brightness)?;
    given.set("gamut", &mut settings.gamut)?;
    given.set("mapping", &mut settings.mapping)?;
    given.set("curve", &mut settings.curve)?;
    let mut has_detail = settings.detail.is_some() || given.has_any("detail_");
    given.set("detail", &mut has_detail)?;
    let mut detail = settings.detail.take().unwrap_or_default();
    given.set("detail_strength", &mut detail.strength)?;
    given.set("detail_size", &mut detail.size)?;
    settings.detail = has_detail.then_some(detail);
    clip.hdr_to_sdr(&settings)
        .map_err(|error| error.to_string())
}

fn describe_retinex(list: &mut Description) {
    let settings = RetinexSettings::default();
    list.has("sizes", "The sizes of the surroundings: standard deviations in samples, from 0.5 to 1000. From 1 to 8 of them. Small ones bring out details, large ones keep the mood. 25, 80 and 250 by default.", &settings.sizes);
    list.has(
        "cut_dark",
        "The part of all samples that becomes black, from 0 to 0.4. 0.001 by default.",
        &settings.cut_dark,
    );
    list.has(
        "cut_bright",
        "The part of all samples that becomes white, from 0 to 0.4. 0.001 by default.",
        &settings.cut_bright,
    );
    list.has("chroma_protect", "How much U and V are kept from getting too strong, from 1 for not at all to 100. 1.2 by default.", &settings.chroma_protect);
}

fn retinex(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = RetinexSettings::default();
    given.set("sizes", &mut settings.sizes)?;
    given.set("cut_dark", &mut settings.cut_dark)?;
    given.set("cut_bright", &mut settings.cut_bright)?;
    given.set("chroma_protect", &mut settings.chroma_protect)?;
    clip.retinex(&settings).map_err(|error| error.to_string())
}

fn describe_retinex_rgb(list: &mut Description) {
    let settings = RetinexRgbSettings::default();
    list.has("sizes", "The same as for `sizes`.", &settings.sizes);
    list.has(
        "cut_dark",
        "The part of all samples that becomes black, from 0 to 0.4. 0.001 by default.",
        &settings.cut_dark,
    );
    list.has(
        "cut_bright",
        "The part of all samples that becomes white, from 0 to 0.4. 0.001 by default.",
        &settings.cut_bright,
    );
    list.has(
        "restore",
        "How much to bring back of the colour that is lost, from 0.1 to 10000. 125 by default.",
        &settings.restore,
    );
}

fn retinex_rgb(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = RetinexRgbSettings::default();
    given.set("sizes", &mut settings.sizes)?;
    given.set("cut_dark", &mut settings.cut_dark)?;
    given.set("cut_bright", &mut settings.cut_bright)?;
    given.set("restore", &mut settings.restore)?;
    clip.retinex_rgb(&settings)
        .map_err(|error| error.to_string())
}

fn describe_dehalo_alpha(list: &mut Description) {
    let settings = DehaloAlphaSettings::default();
    list.has("blur", "About how wide halos are: the standard deviation of a blur in samples, from 0.01 to 16. 1.4 by default.", &settings.blur);
    list.has("low_sensitivity", "How much of its height an edge has to lose by the blur before some of it is kept, in 255ths, from 0 to 100. More removes more. 50 by default.", &settings.low_sensitivity);
    list.has("high_sensitivity", "How fast the original comes back beyond that, from 0 to 100. More removes less. 50 by default.", &settings.high_sensitivity);
    list.has(
        "enlargement",
        "How much larger to work, from 1 to 4. More leaves fewer jagged edges. 1.5 by default.",
        &settings.enlargement,
    );
    list.has(
        "dark",
        "How much of dark halos to remove, from 0 to 1. That often thins lines.",
        &settings.dark,
    );
    list.has(
        "bright",
        "How much of bright halos to remove, from 0 to 1. 1 by default.",
        &settings.bright,
    );
}

fn dehalo_alpha(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DehaloAlphaSettings::default();
    given.set("blur", &mut settings.blur)?;
    given.set("low_sensitivity", &mut settings.low_sensitivity)?;
    given.set("high_sensitivity", &mut settings.high_sensitivity)?;
    given.set("enlargement", &mut settings.enlargement)?;
    given.set("dark", &mut settings.dark)?;
    given.set("bright", &mut settings.bright)?;
    clip.dehalo_alpha(&settings)
        .map_err(|error| error.to_string())
}

fn describe_fine_dehalo(list: &mut Description) {
    let settings = FineDehaloSettings::default();
    list.has("alpha_blur", "About how wide halos are: the standard deviation of a blur in samples, from 0.01 to 16. 1.4 by default.", &settings.alpha.blur);
    list.has("alpha_low_sensitivity", "How much of its height an edge has to lose by the blur before some of it is kept, in 255ths, from 0 to 100. More removes more. 50 by default.", &settings.alpha.low_sensitivity);
    list.has("alpha_high_sensitivity", "How fast the original comes back beyond that, from 0 to 100. More removes less. 50 by default.", &settings.alpha.high_sensitivity);
    list.has(
        "alpha_enlargement",
        "How much larger to work, from 1 to 4. More leaves fewer jagged edges. 1.5 by default.",
        &settings.alpha.enlargement,
    );
    list.has(
        "alpha_dark",
        "How much of dark halos to remove, from 0 to 1. That often thins lines.",
        &settings.alpha.dark,
    );
    list.has(
        "alpha_bright",
        "How much of bright halos to remove, from 0 to 1. 1 by default.",
        &settings.alpha.bright,
    );
    list.has(
        "radius",
        "How far from an edge its halo reaches, from 1 to 16 samples. 2 by default.",
        &settings.radius,
    );
    list.has("strong_edges", "How strong edges with halos are, in steps of 8-bit video: weaker ones than the start do not count, and those from the end on count fully. `80.0..128.0` by default.", &settings.strong_edges);
    list.has(
        "all_edges",
        "The same for edges that are kept where they are close together. `50.0..100.0` by default.",
        &settings.all_edges,
    );
    list.has("keeps_between_edges", "Whether to leave what is between edges that are close together. On by default: it is often detail.", &settings.keeps_between_edges);
}

fn fine_dehalo(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = FineDehaloSettings::default();
    given.set("alpha_blur", &mut settings.alpha.blur)?;
    given.set("alpha_low_sensitivity", &mut settings.alpha.low_sensitivity)?;
    given.set(
        "alpha_high_sensitivity",
        &mut settings.alpha.high_sensitivity,
    )?;
    given.set("alpha_enlargement", &mut settings.alpha.enlargement)?;
    given.set("alpha_dark", &mut settings.alpha.dark)?;
    given.set("alpha_bright", &mut settings.alpha.bright)?;
    given.set("radius", &mut settings.radius)?;
    given.set("strong_edges", &mut settings.strong_edges)?;
    given.set("all_edges", &mut settings.all_edges)?;
    given.set("keeps_between_edges", &mut settings.keeps_between_edges)?;
    clip.fine_dehalo(&settings)
        .map_err(|error| error.to_string())
}

fn describe_dering(list: &mut Description) {
    let settings = DeringSettings::default();
    list.has("smoothed", "What to smooth with, of the size and format of the clip. By default a light smoothing of its own. Only the brightness counts.", &settings.smoothed);
    list.has(
        "radius",
        "How far from an edge its ringing reaches, from 1 to 16 samples. 1 by default.",
        &settings.radius,
    );
    list.has("edge_strength", "From here on something is an edge, from 0 to 255 in steps of 8-bit video. Less smooths more places. 60 by default.", &settings.edge_strength);
    list.has(
        "includes_edges",
        "Whether to smooth the edges themselves too. Off by default.",
        &settings.includes_edges,
    );
    list.has(
        "sharpness",
        "How much to sharpen what was smoothed, from 0 to 10. 1.4 by default.",
        &settings.sharpness,
    );
    list.has("darker", "How much darker a sample may get, in steps of 8-bit video, from 0 to 255. Up to twice as much counts in part, and more is taken back. 12 by default.", &settings.darker);
    list.has(
        "brighter",
        "The same for brighter. `none`, the default, is a quarter of `darker`.",
        &settings.brighter,
    );
}

fn dering(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DeringSettings::default();
    given.set("smoothed", &mut settings.smoothed)?;
    given.set("radius", &mut settings.radius)?;
    given.set("edge_strength", &mut settings.edge_strength)?;
    given.set("includes_edges", &mut settings.includes_edges)?;
    given.set("sharpness", &mut settings.sharpness)?;
    given.set("darker", &mut settings.darker)?;
    given.set("brighter", &mut settings.brighter)?;
    clip.dering(&settings).map_err(|error| error.to_string())
}

fn describe_edge_cleaner(list: &mut Description) {
    let settings = EdgeCleanerSettings::default();
    list.has(
        "depth",
        "How far to move samples, from 1 to 64. 5 by default.",
        &settings.depth,
    );
    list.has("spares_detail", "Whether to spare weak detail too, such as small dots, and to do 4 more elsewhere. Off by default.", &settings.spares_detail);
    list.has(
        "limits_change",
        "Whether to hold each sample to those around it in the clip in the end. Off by default.",
        &settings.limits_change,
    );
}

fn edge_cleaner(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = EdgeCleanerSettings::default();
    given.set("depth", &mut settings.depth)?;
    given.set("spares_detail", &mut settings.spares_detail)?;
    given.set("limits_change", &mut settings.limits_change)?;
    clip.edge_cleaner(&settings)
        .map_err(|error| error.to_string())
}

fn describe_yahr(list: &mut Description) {
    let settings = YahrSettings::default();
    list.has(
        "depth",
        "How far to move samples, from 1 to 64. 32 by default.",
        &settings.depth,
    );
    list.has(
        "blur_passes",
        "How often to blur edges before that, from 1 to 16. 3 by default.",
        &settings.blur_passes,
    );
    list.has(
        "expand",
        "How far around edges to work, from 1 to 32. 5 by default, and `none` is everywhere.",
        &settings.expand,
    );
    list.has("weakest", "How weak edges count, in steps of 8-bit video from 0 to 255. Less counts more. 8 by default.", &settings.weakest);
}

fn yahr(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = YahrSettings::default();
    given.set("depth", &mut settings.depth)?;
    given.set("blur_passes", &mut settings.blur_passes)?;
    given.set("expand", &mut settings.expand)?;
    given.set("weakest", &mut settings.weakest)?;
    clip.yahr(&settings).map_err(|error| error.to_string())
}

fn describe_based_aa(list: &mut Description) {
    let settings = BasedAaSettings::default();
    list.has("enlargement", "How much larger to work, from 1 to 4: `rfactor` of the original. More keeps more detail and takes longer. 2 by default. Above 2 the picture is first made 4 times as wide and high.", &settings.enlargement);
    list.has("doubler", "What enlarges the picture. By default `nnedi3` with its default settings. With an `enlargement` of 1 it has nothing to do.", &settings.doubler);
    list.has("directions_connects", "How much it counts that the samples around fit along a direction, from 0 to 1: `alpha` of the original. More connects more lines, and makes more mistakes.", &settings.directions.connects);
    list.has("directions_steepens", "How much flat directions cost, from 0 to 1: `beta`. More keeps to steep ones. With `directions_connects` it is at most 1 together. What is left of 1 counts how much the made sample differs from those above and below.", &settings.directions.steepens);
    list.has(
        "directions_straightens",
        "How much it costs to change the direction by one sample, from 0 to 10000: `gamma`.",
        &settings.directions.straightens,
    );
    list.has(
        "directions_radius",
        "How many samples on each side count for `directions_connects`, up to 3: `nrad`.",
        &settings.directions.radius,
    );
    list.has("directions_most_reach", "How many samples to the side a direction may reach, from 1 to 40: `mdis`. More takes more time and memory.", &settings.directions.most_reach);
    list.has("edge_strength", "From which strength on edges are smoothed, from 0 to 255: `mask_thr`. 60 by default. `none` smooths everywhere.", &settings.edge_strength);
    list.has("scaling", "How much of what enlarging and shrinking alone change to keep, from 0 to 1: `pscale`. 0 by default.", &settings.scaling);
    list.has(
        "cleans_halos",
        "Whether to remove halos that the smoothing leaves. On by default.",
        &settings.cleans_halos,
    );
}

fn based_aa(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = BasedAaSettings::default();
    given.set("enlargement", &mut settings.enlargement)?;
    given.set("doubler", &mut settings.doubler)?;
    given.set("directions_connects", &mut settings.directions.connects)?;
    given.set("directions_steepens", &mut settings.directions.steepens)?;
    given.set(
        "directions_straightens",
        &mut settings.directions.straightens,
    )?;
    given.set("directions_radius", &mut settings.directions.radius)?;
    given.set("directions_most_reach", &mut settings.directions.most_reach)?;
    given.set("edge_strength", &mut settings.edge_strength)?;
    given.set("scaling", &mut settings.scaling)?;
    given.set("cleans_halos", &mut settings.cleans_halos)?;
    clip.based_aa(&settings).map_err(|error| error.to_string())
}

fn describe_qtgmc(list: &mut Description) {
    list.needs::<FieldOrder>(
        "order",
        "Which field was filmed first. Most DVDs and broadcasts have the top one first.",
    );
    let settings = QtgmcSettings::default();
    list.has("range", "Whether whole numbers use the full range, for the motion search. `limited` by default, as in nearly all video. It makes no difference for floats.", &settings.range);
    list.has(
        "interpolation_window",
        "How much of the picture around a sample the network looks at.",
        &settings.interpolation.window,
    );
    list.has(
        "interpolation_neurons",
        "How many neurons the network has. More are slower and a little better.",
        &settings.interpolation.neurons,
    );
    list.has("interpolation_both_networks", "Takes the mean of two networks that learned from different pictures. It costs twice the time, and is advised to double the height.", &settings.interpolation.both_networks);
    list.has(
        "interpolation_trained_for",
        "What the network was trained for.",
        &settings.interpolation.trained_for,
    );
    list.has(
        "interpolation_prescreen",
        "Where to use the network at all.",
        &settings.interpolation.prescreen,
    );
    list.has("noise", "What to do with the noise of the source. The means take a part of it away. Without this, it stays at that.", &settings.noise.is_some());
    let noise = settings.noise.unwrap_or_default();
    list.has("noise_is_along_motion", "Whether the denoiser sees the frames around as if nothing had moved. Better where there is motion, and slower. On by default.", &noise.is_along_motion);
    list.has("noise_cleans_source", "Whether all else is made from the source without its noise. Off by default: then the noise is only looked for to give it back.", &noise.cleans_source);
    list.has("noise_rows", "Where the noise of the missing rows comes from. Only `qtgmc` takes other than the default, as full frames have noise in all rows. This and `noise_is_steady` only count if a part is given back.", &noise.rows);
    list.has(
        "noise_is_steady",
        "Whether to mix the noise with that of the next frame, so it flickers less. On by default.",
        &noise.is_steady,
    );
    list.has("noise_part_before_last_mean", "How much of the noise to give back before the last mean, from 0 to 2. That keeps what is the same in frames in a row. 0 by default. `lossless=at_the_end` takes it out of the source's rows again.", &noise.part_before_last_mean);
    list.has("noise_part_at_the_end", "How much of it to give back at the end, from 0 to 2. 0.3 by default, with which grain is about as strong as in the source. With `noise_cleans_source` it takes 1 for that. Without that, `lossless=at_the_end` leaves the source's rows as they are: they have all their noise.", &noise.part_at_the_end);
    list.has("smooth_frames", "How many frames before and after to use for the first mean along the motion, from 0 to 3. More remove more shimmer, and can blur. 2 by default. The weights are those of a binomial blur.", &settings.smooth_frames);
    list.has("smooth_difference", "The `most_difference` of that mean, as for `degrain`. 320 by default, which does what 640 does in the original: that counts differences about twice.", &settings.smooth_difference);
    list.has(
        "source_match",
        "How often to bring the result back to what the source shows. `off` by default.",
        &settings.source_match,
    );
    list.has(
        "lossless",
        "Where to put the rows of the source back. `off` by default.",
        &settings.lossless,
    );
    list.has("sharpness", "How much to sharpen what the means have blurred, from 0 to 10. `none`, the default, is 1, or 0 with a `source_match`.", &settings.sharpness);
    list.has("sharpness_margin", "Makes edges between rows stronger, as the means over time blur those the most. Smaller is stronger, from 0 to 255 in steps of 8-bit video. 1 by default, and `none` is not at all.", &settings.sharpness_margin);
    list.has(
        "thinning",
        "How much thinner to make horizontal edges, from 0 to 1. 0 by default.",
        &settings.thinning,
    );
    list.has(
        "back_blend",
        "When to take large, soft changes by sharpening back. `both` by default.",
        &settings.back_blend,
    );
    list.has("limit", "How to keep sharpening from going too far. Without sharpening it does nothing. `none`, the default, is `over_time`, or `off` with a `source_match`.", &settings.limit);
    list.has("limits_last", "Whether to limit after the last mean instead of before it. That is sharper, but can show more faults. Off by default.", &settings.limits_last);
    list.has("limit_radius", "How far the limit looks, in samples or frames, from 1 to 3. More allows more sharpening. 1 by default.", &settings.limit_radius);
    list.has("limit_margin", "How far to let samples go beyond the limit, from 0 to 255 in steps of 8-bit video. 0 by default.", &settings.limit_margin);
    list.has("final_frames", "How many frames before and after to use for the last mean, from 0 to 3. More clean more, and can blur. 1 by default.", &settings.final_frames);
    list.has(
        "final_difference",
        "The `most_difference` of that mean. 128 by default, for 256 in the original.",
        &settings.final_difference,
    );
}

fn qtgmc(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let order: FieldOrder = given.need("order")?;
    let mut settings = QtgmcSettings::default();
    given.set("range", &mut settings.range)?;
    given.set("interpolation_window", &mut settings.interpolation.window)?;
    given.set("interpolation_neurons", &mut settings.interpolation.neurons)?;
    given.set(
        "interpolation_both_networks",
        &mut settings.interpolation.both_networks,
    )?;
    given.set(
        "interpolation_trained_for",
        &mut settings.interpolation.trained_for,
    )?;
    given.set(
        "interpolation_prescreen",
        &mut settings.interpolation.prescreen,
    )?;
    let mut has_noise = settings.noise.is_some() || given.has_any("noise_");
    given.set("noise", &mut has_noise)?;
    let mut noise = settings.noise.take().unwrap_or_default();
    given.set("noise_is_along_motion", &mut noise.is_along_motion)?;
    given.set("noise_cleans_source", &mut noise.cleans_source)?;
    given.set("noise_rows", &mut noise.rows)?;
    given.set("noise_is_steady", &mut noise.is_steady)?;
    given.set(
        "noise_part_before_last_mean",
        &mut noise.part_before_last_mean,
    )?;
    given.set("noise_part_at_the_end", &mut noise.part_at_the_end)?;
    settings.noise = has_noise.then_some(noise);
    given.set("smooth_frames", &mut settings.smooth_frames)?;
    given.set("smooth_difference", &mut settings.smooth_difference)?;
    given.set("source_match", &mut settings.source_match)?;
    given.set("lossless", &mut settings.lossless)?;
    given.set("sharpness", &mut settings.sharpness)?;
    given.set("sharpness_margin", &mut settings.sharpness_margin)?;
    given.set("thinning", &mut settings.thinning)?;
    given.set("back_blend", &mut settings.back_blend)?;
    given.set("limit", &mut settings.limit)?;
    given.set("limits_last", &mut settings.limits_last)?;
    given.set("limit_radius", &mut settings.limit_radius)?;
    given.set("limit_margin", &mut settings.limit_margin)?;
    given.set("final_frames", &mut settings.final_frames)?;
    given.set("final_difference", &mut settings.final_difference)?;
    clip.qtgmc(order, &settings)
        .map_err(|error| error.to_string())
}

fn describe_repair_deinterlaced(list: &mut Description) {
    list.needs::<FieldOrder>(
        "order",
        "Which field was filmed first. Most DVDs and broadcasts have the top one first.",
    );
    let settings = RepairDeinterlacedSettings::default();
    list.has("qtgmc_range", "Whether whole numbers use the full range, for the motion search. `limited` by default, as in nearly all video. It makes no difference for floats.", &settings.qtgmc.range);
    list.has("qtgmc_smooth_frames", "How many frames before and after to use for the first mean along the motion, from 0 to 3. More remove more shimmer, and can blur. 2 by default. The weights are those of a binomial blur.", &settings.qtgmc.smooth_frames);
    list.has("qtgmc_smooth_difference", "The `most_difference` of that mean, as for `degrain`. 320 by default, which does what 640 does in the original: that counts differences about twice.", &settings.qtgmc.smooth_difference);
    list.has(
        "qtgmc_source_match",
        "How often to bring the result back to what the source shows. `off` by default.",
        &settings.qtgmc.source_match,
    );
    list.has(
        "qtgmc_lossless",
        "Where to put the rows of the source back. `off` by default.",
        &settings.qtgmc.lossless,
    );
    list.has("qtgmc_sharpness", "How much to sharpen what the means have blurred, from 0 to 10. `none`, the default, is 1, or 0 with a `qtgmc_source_match`.", &settings.qtgmc.sharpness);
    list.has("qtgmc_sharpness_margin", "Makes edges between rows stronger, as the means over time blur those the most. Smaller is stronger, from 0 to 255 in steps of 8-bit video. 1 by default, and `none` is not at all.", &settings.qtgmc.sharpness_margin);
    list.has(
        "qtgmc_thinning",
        "How much thinner to make horizontal edges, from 0 to 1. 0 by default.",
        &settings.qtgmc.thinning,
    );
    list.has(
        "qtgmc_back_blend",
        "When to take large, soft changes by sharpening back. `both` by default.",
        &settings.qtgmc.back_blend,
    );
    list.has("qtgmc_limit", "How to keep sharpening from going too far. Without sharpening it does nothing. `none`, the default, is `over_time`, or `off` with a `qtgmc_source_match`.", &settings.qtgmc.limit);
    list.has("qtgmc_limits_last", "Whether to limit after the last mean instead of before it. That is sharper, but can show more faults. Off by default.", &settings.qtgmc.limits_last);
    list.has("qtgmc_limit_radius", "How far the limit looks, in samples or frames, from 1 to 3. More allows more sharpening. 1 by default.", &settings.qtgmc.limit_radius);
    list.has("qtgmc_limit_margin", "How far to let samples go beyond the limit, from 0 to 255 in steps of 8-bit video. 0 by default.", &settings.qtgmc.limit_margin);
    list.has("qtgmc_final_frames", "How many frames before and after to use for the last mean, from 0 to 3. More clean more, and can blur. 1 by default.", &settings.qtgmc.final_frames);
    list.has(
        "qtgmc_final_difference",
        "The `most_difference` of that mean. 128 by default, for 256 in the original.",
        &settings.qtgmc.final_difference,
    );
    list.has("difference", "How much a frame has to differ from the next one, along the motion, for the rows that are filled in to take the place of its own completely. Below that they are mixed. At the end of a scene the frame before counts. In the measure of `difference`, 0 or from 0.001 to 16384. 0 always takes the filled in ones. 80 by default, which does about what 10 does in the original.", &settings.difference);
}

fn repair_deinterlaced(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let order: FieldOrder = given.need("order")?;
    let mut settings = RepairDeinterlacedSettings::default();
    given.set("qtgmc_range", &mut settings.qtgmc.range)?;
    given.set("qtgmc_smooth_frames", &mut settings.qtgmc.smooth_frames)?;
    given.set(
        "qtgmc_smooth_difference",
        &mut settings.qtgmc.smooth_difference,
    )?;
    given.set("qtgmc_source_match", &mut settings.qtgmc.source_match)?;
    given.set("qtgmc_lossless", &mut settings.qtgmc.lossless)?;
    given.set("qtgmc_sharpness", &mut settings.qtgmc.sharpness)?;
    given.set(
        "qtgmc_sharpness_margin",
        &mut settings.qtgmc.sharpness_margin,
    )?;
    given.set("qtgmc_thinning", &mut settings.qtgmc.thinning)?;
    given.set("qtgmc_back_blend", &mut settings.qtgmc.back_blend)?;
    given.set("qtgmc_limit", &mut settings.qtgmc.limit)?;
    given.set("qtgmc_limits_last", &mut settings.qtgmc.limits_last)?;
    given.set("qtgmc_limit_radius", &mut settings.qtgmc.limit_radius)?;
    given.set("qtgmc_limit_margin", &mut settings.qtgmc.limit_margin)?;
    given.set("qtgmc_final_frames", &mut settings.qtgmc.final_frames)?;
    given.set(
        "qtgmc_final_difference",
        &mut settings.qtgmc.final_difference,
    )?;
    given.set("difference", &mut settings.difference)?;
    clip.repair_deinterlaced(order, &settings)
        .map_err(|error| error.to_string())
}

fn describe_remove_shimmer(list: &mut Description) {
    let settings = QtgmcSettings::default();
    list.has("range", "Whether whole numbers use the full range, for the motion search. `limited` by default, as in nearly all video. It makes no difference for floats.", &settings.range);
    list.has(
        "interpolation_window",
        "How much of the picture around a sample the network looks at.",
        &settings.interpolation.window,
    );
    list.has(
        "interpolation_neurons",
        "How many neurons the network has. More are slower and a little better.",
        &settings.interpolation.neurons,
    );
    list.has("interpolation_both_networks", "Takes the mean of two networks that learned from different pictures. It costs twice the time, and is advised to double the height.", &settings.interpolation.both_networks);
    list.has(
        "interpolation_trained_for",
        "What the network was trained for.",
        &settings.interpolation.trained_for,
    );
    list.has(
        "interpolation_prescreen",
        "Where to use the network at all.",
        &settings.interpolation.prescreen,
    );
    list.has("noise", "What to do with the noise of the source. The means take a part of it away. Without this, it stays at that.", &settings.noise.is_some());
    let noise = settings.noise.unwrap_or_default();
    list.has("noise_is_along_motion", "Whether the denoiser sees the frames around as if nothing had moved. Better where there is motion, and slower. On by default.", &noise.is_along_motion);
    list.has("noise_cleans_source", "Whether all else is made from the source without its noise. Off by default: then the noise is only looked for to give it back.", &noise.cleans_source);
    list.has("noise_rows", "Where the noise of the missing rows comes from. Only `qtgmc` takes other than the default, as full frames have noise in all rows. This and `noise_is_steady` only count if a part is given back.", &noise.rows);
    list.has(
        "noise_is_steady",
        "Whether to mix the noise with that of the next frame, so it flickers less. On by default.",
        &noise.is_steady,
    );
    list.has("noise_part_before_last_mean", "How much of the noise to give back before the last mean, from 0 to 2. That keeps what is the same in frames in a row. 0 by default. `lossless=at_the_end` takes it out of the source's rows again.", &noise.part_before_last_mean);
    list.has("noise_part_at_the_end", "How much of it to give back at the end, from 0 to 2. 0.3 by default, with which grain is about as strong as in the source. With `noise_cleans_source` it takes 1 for that. Without that, `lossless=at_the_end` leaves the source's rows as they are: they have all their noise.", &noise.part_at_the_end);
    list.has("smooth_frames", "How many frames before and after to use for the first mean along the motion, from 0 to 3. More remove more shimmer, and can blur. 2 by default. The weights are those of a binomial blur.", &settings.smooth_frames);
    list.has("smooth_difference", "The `most_difference` of that mean, as for `degrain`. 320 by default, which does what 640 does in the original: that counts differences about twice.", &settings.smooth_difference);
    list.has(
        "source_match",
        "How often to bring the result back to what the source shows. `off` by default.",
        &settings.source_match,
    );
    list.has(
        "lossless",
        "Where to put the rows of the source back. `off` by default.",
        &settings.lossless,
    );
    list.has("sharpness", "How much to sharpen what the means have blurred, from 0 to 10. `none`, the default, is 1, or 0 with a `source_match`.", &settings.sharpness);
    list.has("sharpness_margin", "Makes edges between rows stronger, as the means over time blur those the most. Smaller is stronger, from 0 to 255 in steps of 8-bit video. 1 by default, and `none` is not at all.", &settings.sharpness_margin);
    list.has(
        "thinning",
        "How much thinner to make horizontal edges, from 0 to 1. 0 by default.",
        &settings.thinning,
    );
    list.has(
        "back_blend",
        "When to take large, soft changes by sharpening back. `both` by default.",
        &settings.back_blend,
    );
    list.has("limit", "How to keep sharpening from going too far. Without sharpening it does nothing. `none`, the default, is `over_time`, or `off` with a `source_match`.", &settings.limit);
    list.has("limits_last", "Whether to limit after the last mean instead of before it. That is sharper, but can show more faults. Off by default.", &settings.limits_last);
    list.has("limit_radius", "How far the limit looks, in samples or frames, from 1 to 3. More allows more sharpening. 1 by default.", &settings.limit_radius);
    list.has("limit_margin", "How far to let samples go beyond the limit, from 0 to 255 in steps of 8-bit video. 0 by default.", &settings.limit_margin);
    list.has("final_frames", "How many frames before and after to use for the last mean, from 0 to 3. More clean more, and can blur. 1 by default.", &settings.final_frames);
    list.has(
        "final_difference",
        "The `most_difference` of that mean. 128 by default, for 256 in the original.",
        &settings.final_difference,
    );
}

fn remove_shimmer(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = QtgmcSettings::default();
    given.set("range", &mut settings.range)?;
    given.set("interpolation_window", &mut settings.interpolation.window)?;
    given.set("interpolation_neurons", &mut settings.interpolation.neurons)?;
    given.set(
        "interpolation_both_networks",
        &mut settings.interpolation.both_networks,
    )?;
    given.set(
        "interpolation_trained_for",
        &mut settings.interpolation.trained_for,
    )?;
    given.set(
        "interpolation_prescreen",
        &mut settings.interpolation.prescreen,
    )?;
    let mut has_noise = settings.noise.is_some() || given.has_any("noise_");
    given.set("noise", &mut has_noise)?;
    let mut noise = settings.noise.take().unwrap_or_default();
    given.set("noise_is_along_motion", &mut noise.is_along_motion)?;
    given.set("noise_cleans_source", &mut noise.cleans_source)?;
    given.set("noise_rows", &mut noise.rows)?;
    given.set("noise_is_steady", &mut noise.is_steady)?;
    given.set(
        "noise_part_before_last_mean",
        &mut noise.part_before_last_mean,
    )?;
    given.set("noise_part_at_the_end", &mut noise.part_at_the_end)?;
    settings.noise = has_noise.then_some(noise);
    given.set("smooth_frames", &mut settings.smooth_frames)?;
    given.set("smooth_difference", &mut settings.smooth_difference)?;
    given.set("source_match", &mut settings.source_match)?;
    given.set("lossless", &mut settings.lossless)?;
    given.set("sharpness", &mut settings.sharpness)?;
    given.set("sharpness_margin", &mut settings.sharpness_margin)?;
    given.set("thinning", &mut settings.thinning)?;
    given.set("back_blend", &mut settings.back_blend)?;
    given.set("limit", &mut settings.limit)?;
    given.set("limits_last", &mut settings.limits_last)?;
    given.set("limit_radius", &mut settings.limit_radius)?;
    given.set("limit_margin", &mut settings.limit_margin)?;
    given.set("final_frames", &mut settings.final_frames)?;
    given.set("final_difference", &mut settings.final_difference)?;
    clip.remove_shimmer(&settings)
        .map_err(|error| error.to_string())
}

fn describe_crossfade(list: &mut Description) {
    list.needs::<Clip>("next", "The clip that comes after it.");
    list.needs::<usize>("frames", "For how many frames both show.");
}

fn crossfade(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let next: Clip = given.need("next")?;
    let frames: usize = given.need("frames")?;
    clip.crossfade(next, frames)
        .map_err(|error| error.to_string())
}

fn describe_fix_edge_lines(list: &mut Description) {
    let settings = EdgeLinesSettings::default();
    list.has(
        "rows",
        "The rows to correct, up to 64. None by default.",
        &settings.rows,
    );
    list.has(
        "columns",
        "The columns to correct after that, up to 64. None by default.",
        &settings.columns,
    );
    list.has("protects_black_and_white", "Whether to leave black and white as they are, and what is close to them nearly so. On by default. It is not for U and V.", &settings.protects_black_and_white);
}

fn fix_edge_lines(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = EdgeLinesSettings::default();
    given.set("rows", &mut settings.rows)?;
    given.set("columns", &mut settings.columns)?;
    given.set(
        "protects_black_and_white",
        &mut settings.protects_black_and_white,
    )?;
    clip.fix_edge_lines(&settings)
        .map_err(|error| error.to_string())
}

fn describe_subtitle_mask(list: &mut Description) {
    list.needs::<Clip>("clean", "The same video without subtitles.");
    list.needs::<Option<usize>>("growth", "By how many samples to grow what was found.");
}

fn subtitle_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let clean: Clip = given.need("clean")?;
    let growth: Option<usize> = given.need("growth")?;
    clip.subtitle_mask(clean, growth)
        .map_err(|error| error.to_string())
}

fn describe_fading_subtitle_mask(list: &mut Description) {
    list.needs::<Clip>("clean", "The same video without subtitles.");
    list.needs::<f32>(
        "least",
        "The smallest difference that counts, in steps of 8-bit video.",
    );
    list.needs::<usize>("growth", "By how many samples to grow what was found.");
}

fn fading_subtitle_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let clean: Clip = given.need("clean")?;
    let least: f32 = given.need("least")?;
    let growth: usize = given.need("growth")?;
    clip.fading_subtitle_mask(clean, least, growth)
        .map_err(|error| error.to_string())
}

fn describe_descale_mask(list: &mut Description) {
    list.needs::<Clip>(
        "enlarged",
        "The clip after descaling and enlarging it again.",
    );
    list.needs::<usize>("width", "In pixels.");
    list.needs::<usize>("height", "In pixels.");
    list.needs::<f32>(
        "threshold",
        "Smaller differences do not count, in steps of 8-bit video.",
    );
}

fn descale_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let enlarged: Clip = given.need("enlarged")?;
    let width: usize = given.need("width")?;
    let height: usize = given.need("height")?;
    let threshold: f32 = given.need("threshold")?;
    clip.descale_mask(enlarged, width, height, threshold)
        .map_err(|error| error.to_string())
}

fn describe_dark_edge_mask(list: &mut Description) {
    list.needs::<f32>("blur", "How much to blur first, against noise.");
}

fn dark_edge_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let blur: f32 = given.need("blur")?;
    clip.dark_edge_mask(blur).map_err(|error| error.to_string())
}

fn describe_area_mask(list: &mut Description) {
    list.needs::<Range<usize>>(
        "columns",
        "From which column to which, such as `0..100`. The last one is not part of it.",
    );
    list.needs::<Range<usize>>(
        "rows",
        "From which row to which, such as `0..100`. The last one is not part of it.",
    );
    list.needs::<f32>("softness", "How wide the soft edge is, in pixels.");
}

fn area_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let columns: Range<usize> = given.need("columns")?;
    let rows: Range<usize> = given.need("rows")?;
    let softness: f32 = given.need("softness")?;
    clip.area_mask(columns, rows, softness)
        .map_err(|error| error.to_string())
}

fn describe_guided_filter(list: &mut Description) {
    let settings = GuidedFilterSettings::default();
    list.has(
        "guide",
        "The clip whose edges stay: `guidance`. The filtered clip itself by default.",
        &settings.guide,
    );
    list.has("radius", "How far to look, in samples of each plane, from 1 to 255. By default more for larger planes: 12 for 1280x720 and 16 for 1920x1080.", &settings.radius);
    list.has(
        "strength",
        "How much is smoothed, from 0 to 255: `thr`. A third by default.",
        &settings.strength,
    );
    list.has(
        "edge_method",
        "How edges are told from the rest: `mode`. `gradient` by default.",
        &settings.edge_method,
    );
}

fn guided_filter(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = GuidedFilterSettings::default();
    given.set("guide", &mut settings.guide)?;
    given.set("radius", &mut settings.radius)?;
    given.set("strength", &mut settings.strength)?;
    given.set("edge_method", &mut settings.edge_method)?;
    clip.guided_filter(&settings)
        .map_err(|error| error.to_string())
}

fn describe_remove_banding(list: &mut Description) {
    let settings = RemoveBandingSettings::default();
    list.has("method", "How the steps are found.", &settings.method);
    list.has("radius", "How far away to look, in luma samples, from 1 to 191. 16 by default. Wide bands need more. Where U and V have half the columns, 1 does nothing to them.", &settings.radius);
    list.has("threshold", "Differences below this are banding, in steps of 8-bit video, from 0 to 128: `thr`, which is 257 times this. In RGB it is for all planes. 0 leaves the plane alone, but for the rounding of floats. About 1.01 in `three_passes`, and 0.37 in `below_grain`.", &settings.threshold);
    list.has(
        "chroma_threshold",
        "The same for U and V.",
        &settings.chroma_threshold,
    );
    list.has("darker", "How much darker a sample may get, in steps of 8-bit video from 0 to 255: `dark_thr`. More is taken back. With `three_passes` that is measured from what the first pass made, which has changed by up to half the threshold already. 0.6 in `three_passes`, and 0.3 in `below_grain`.", &settings.darker);
    list.has(
        "brighter",
        "How much brighter a sample may get: `bright_thr`.",
        &settings.brighter,
    );
    list.has("softness", "How many times `darker` or `brighter` is taken back fully, from 1 to 65535: `elast`. 3 in `three_passes`, and 2.5 in `below_grain`.", &settings.softness);
    list.has(
        "seed",
        "Another number looks at other samples. 0 by default.",
        &settings.seed,
    );
}

fn remove_banding(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = RemoveBandingSettings::default();
    given.set("method", &mut settings.method)?;
    given.set("radius", &mut settings.radius)?;
    given.set("threshold", &mut settings.threshold)?;
    given.set("chroma_threshold", &mut settings.chroma_threshold)?;
    given.set("darker", &mut settings.darker)?;
    given.set("brighter", &mut settings.brighter)?;
    given.set("softness", &mut settings.softness)?;
    given.set("seed", &mut settings.seed)?;
    clip.remove_banding(&settings)
        .map_err(|error| error.to_string())
}

fn describe_detail_mask(list: &mut Description) {
    let settings = DetailMaskSettings::default();
    list.has("contrast", "Where the samples in a circle span this much or more, there is texture: `brz_mm`. In steps of 8-bit video from 0 to 255. 6.375 by default.", &settings.contrast);
    list.has(
        "radius",
        "How far that circle reaches, from 1 to 64 samples: `rady` of `minmax`. 3 by default.",
        &settings.radius,
    );
    list.has("edge_strength", "From this strength on there is an edge: `brz_ed`, times 255. 11.475 by default. See `edge_method` for how strong edges are: with the defaults, a step of 1 is one, so banding of 8-bit video is too.", &settings.edge_strength);
    list.has(
        "edge_method",
        "How edges are found. `kirsch` by default.",
        &settings.edge_method,
    );
    list.has("blur", "How much to blur before looking, so that noise is no detail: the standard deviation of the bell curve, from 0 to 64 samples. 0, which is not at all, by default.", &settings.blur);
}

fn detail_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DetailMaskSettings::default();
    given.set("contrast", &mut settings.contrast)?;
    given.set("radius", &mut settings.radius)?;
    given.set("edge_strength", &mut settings.edge_strength)?;
    given.set("edge_method", &mut settings.edge_method)?;
    given.set("blur", &mut settings.blur)?;
    clip.detail_mask(&settings)
        .map_err(|error| error.to_string())
}

fn describe_line_mask(list: &mut Description) {
    list.needs::<f32>(
        "threshold",
        "Smaller differences do not count, in steps of 8-bit video.",
    );
}

fn line_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let threshold: f32 = given.need("threshold")?;
    clip.line_mask(threshold).map_err(|error| error.to_string())
}

fn describe_ringing_mask(list: &mut Description) {
    let settings = RingingMaskSettings::default();
    list.has("radius", "How far from an edge the mask is, from 1 to 16 samples. 2 by default, which gives a band of about 4 samples beside an edge. More does not make it wider, but moves it away from the edge: with 8, only the samples 7 to 9 away are white.", &settings.radius);
    list.has("strong_edges", "How strong edges with ringing are: weaker ones than the start have none, and those from the end on have it fully. The start is from 0 to 255, and the end at least 1 more and up to 510. About `80.0..131.0` by default.", &settings.strong_edges);
    list.has("kept_edges", "From this strength on, edges stay black themselves, as far as `radius` is above 1, and so does what is between those that are close together. It is often detail. From 0 to 255, and about 66 by default.", &settings.kept_edges);
}

fn ringing_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = RingingMaskSettings::default();
    given.set("radius", &mut settings.radius)?;
    given.set("strong_edges", &mut settings.strong_edges)?;
    given.set("kept_edges", &mut settings.kept_edges)?;
    clip.ringing_mask(&settings)
        .map_err(|error| error.to_string())
}

fn describe_texture_mask(list: &mut Description) {
    let settings = TextureMaskSettings::default();
    list.has("radius", "How far the circle reaches in which samples are compared, from 1 to 16 samples. 2 by default.", &settings.radius);
    list.has("faintest", "How much the samples in the circle span where texture begins, in steps of 8-bit video, from 0 to 255: the mask is black up to the start, and white from the end on. `1.75..2.5` by default.", &settings.faintest);
    list.has("strongest", "The same where contrast gets too strong for texture: white up to the start, which is above the end of `faintest`, and black from the end on. `5.0..10.0` by default.", &settings.strongest);
    list.has("far_edge_strength", "From this strength on, an edge within 4 samples makes a place black. The operator of Prewitt counts an edge 3 times as much as it is high. Strong texture has such edges too: raise this along with `strongest`. From 0 to 1530, 40 by default.", &settings.far_edge_strength);
    list.has(
        "near_edge_strength",
        "The same for an edge within 2 samples. 20 by default.",
        &settings.near_edge_strength,
    );
    list.has(
        "blur",
        "How soft the mask is. It also spreads that far over edges. `mean:8` by default.",
        &settings.blur,
    );
}

fn texture_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = TextureMaskSettings::default();
    given.set("radius", &mut settings.radius)?;
    given.set("faintest", &mut settings.faintest)?;
    given.set("strongest", &mut settings.strongest)?;
    given.set("far_edge_strength", &mut settings.far_edge_strength)?;
    given.set("near_edge_strength", &mut settings.near_edge_strength)?;
    given.set("blur", &mut settings.blur)?;
    clip.texture_mask(&settings)
        .map_err(|error| error.to_string())
}

fn describe_bright_text_mask(list: &mut Description) {
    list.needs::<f32>(
        "threshold",
        "Smaller differences do not count, in steps of 8-bit video.",
    );
}

fn bright_text_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let threshold: f32 = given.need("threshold")?;
    clip.bright_text_mask(threshold)
        .map_err(|error| error.to_string())
}

fn describe_scene_starts(list: &mut Description) {
    list.needs::<f32>("threshold", "How different two frames of two scenes are.");
}

fn scene_starts(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let threshold: f32 = given.need("threshold")?;
    clip.scene_starts(threshold)
        .map_err(|error| error.to_string())
}

fn describe_combed_frames(list: &mut Description) {
    let settings = CombedFramesSettings::default();
    list.has("threshold", "By how much a sample has to stand out from those above and below, from 0 to 255 in steps of 8-bit video. 6 by default. 10 to 12 suit video with few combs.", &settings.threshold);
    list.has(
        "metric",
        "How to tell whether a sample is combed. `shape` by default.",
        &settings.metric,
    );
    list.has("block_width", "Columns of the blocks that combs are counted in, a power of two from 4 to 2048. Blocks overlap by half. 16 by default.", &settings.block_width);
    list.has(
        "block_height",
        "Rows of these blocks, a power of two from 4 to 2048. 16 by default.",
        &settings.block_height,
    );
    list.has("most_combed", "How many combed samples a block may have, without the frame counting as combed. Those count that are combed together with the samples above and below. 64 by default. It has to be less than the samples of a block.", &settings.most_combed);
}

fn combed_frames(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = CombedFramesSettings::default();
    given.set("threshold", &mut settings.threshold)?;
    given.set("metric", &mut settings.metric)?;
    given.set("block_width", &mut settings.block_width)?;
    given.set("block_height", &mut settings.block_height)?;
    given.set("most_combed", &mut settings.most_combed)?;
    clip.combed_frames(&settings)
        .map_err(|error| error.to_string())
}

fn describe_comb_mask(list: &mut Description) {
    let settings = CombMaskSettings::default();
    list.has(
        "threshold",
        "By how much a sample has to stand out from those above and below. 6 by default.",
        &settings.threshold,
    );
    list.has(
        "metric",
        "How to tell whether a sample is combed. `shape` by default.",
        &settings.metric,
    );
    list.has("white_from", "Samples that stand out by this or more are white, and those between `threshold` and this are grey. It has to be above `threshold`, and `metric` has to be `product`. `none` by default: then all that count are white.", &settings.white_from);
    list.has("motion", "Only what changed by more than this since the frame before counts, there or in the row above or below. The first frame is then black. 9 by default. With 0 it is whatever changed at all, and with `none` still pictures count too.", &settings.motion);
    list.has(
        "widens",
        "Whether the samples to the left and right of a combed one count as well. On by default.",
        &settings.widens,
    );
}

fn comb_mask(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = CombMaskSettings::default();
    given.set("threshold", &mut settings.threshold)?;
    given.set("metric", &mut settings.metric)?;
    given.set("white_from", &mut settings.white_from)?;
    given.set("motion", &mut settings.motion)?;
    given.set("widens", &mut settings.widens)?;
    clip.comb_mask(&settings).map_err(|error| error.to_string())
}

fn describe_remove_colour_noise(list: &mut Description) {
    let settings = ColourNoiseSettings::default();
    list.has("threshold", "How far apart two colours may be to be mixed, from 0 to 255. 4 by default, which suits very weak noise. About 7 times the standard deviation of the noise, in steps of 8-bit video, removes most of it: 15 for noise of 2 steps, 40 for 6.\nIt is not a difference in one plane. The squares of the differences in Y, U and V are added, the one in Y four times, and the sum has to be below a third of the square of this. So 25 allows 14 steps in U alone, and 7 in Y alone. In RGB all planes count once.", &settings.threshold);
    list.has(
        "places_near",
        "Four places about 6 samples away.",
        &settings.places.near,
    );
    list.has(
        "places_middle",
        "Eight places 8 to 11 samples away.",
        &settings.places.middle,
    );
    list.has(
        "places_far",
        "Twelve places 13 to 17 samples away.",
        &settings.places.far,
    );
    list.has("scale", "Moves the places apart, from 1 to 100. `none`, the default, takes the rows of the plane that is cleaned divided by 240, but at least 1.", &settings.scale);
    list.has("frames", "How many frames before and after to compare as well, 0 or 1. 0 by default. The place in all three frames is compared with the current sample, and the differences are averaged. Only samples of the current frame are mixed. That removes more noise where the picture stands still, but smears the edges of colours that move.", &settings.frames);
    list.has("guide", "A clip of the same format, size and length in which the colours are compared, such as one whose noise was removed by other means. That helps a lot, with a lower threshold. `none`, the default, is the clip itself. Samples of the clip that are no number spread to the ones around them if the guide has numbers there.", &settings.guide);
}

fn remove_colour_noise(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = ColourNoiseSettings::default();
    given.set("threshold", &mut settings.threshold)?;
    given.set("places_near", &mut settings.places.near)?;
    given.set("places_middle", &mut settings.places.middle)?;
    given.set("places_far", &mut settings.places.far)?;
    given.set("scale", &mut settings.scale)?;
    given.set("frames", &mut settings.frames)?;
    given.set("guide", &mut settings.guide)?;
    clip.remove_colour_noise(&settings)
        .map_err(|error| error.to_string())
}

fn describe_smooth_colours_over_time(list: &mut Description) {
    let settings = ColoursOverTimeSettings::default();
    list.has(
        "frames",
        "How many frames before and after to mix in, from 1 to 10. 2 by default.",
        &settings.frames,
    );
    list.has("brightness_most_difference", "The difference from which on it does not count, above 0 and up to 255, in steps of 8-bit video. It has to be well above the noise, but colours that move fade and leave traces if they differ by less from what is around them.", &settings.brightness.most_difference);
    list.has(
        "brightness_strength",
        "How much it counts without a difference, from 0 to 1.",
        &settings.brightness.strength,
    );
    list.has(
        "brightness_falloff",
        "What happens in between.",
        &settings.brightness.falloff,
    );
    list.has("brightness_power", "Above 1, differences in between count for more, which removes more noise, and below 1 for less, which leaves fewer traces. From 0.1 to 10.", &settings.brightness.power);
    list.has("u_most_difference", "The difference from which on it does not count, above 0 and up to 255, in steps of 8-bit video. It has to be well above the noise, but colours that move fade and leave traces if they differ by less from what is around them.", &settings.u.most_difference);
    list.has(
        "u_strength",
        "How much it counts without a difference, from 0 to 1.",
        &settings.u.strength,
    );
    list.has("u_falloff", "What happens in between.", &settings.u.falloff);
    list.has("u_power", "Above 1, differences in between count for more, which removes more noise, and below 1 for less, which leaves fewer traces. From 0.1 to 10.", &settings.u.power);
    list.has("v_most_difference", "The difference from which on it does not count, above 0 and up to 255, in steps of 8-bit video. It has to be well above the noise, but colours that move fade and leave traces if they differ by less from what is around them.", &settings.v.most_difference);
    list.has(
        "v_strength",
        "How much it counts without a difference, from 0 to 1.",
        &settings.v.strength,
    );
    list.has("v_falloff", "What happens in between.", &settings.v.falloff);
    list.has("v_power", "Above 1, differences in between count for more, which removes more noise, and below 1 for less, which leaves fewer traces. From 0.1 to 10.", &settings.v.power);
    list.has(
        "distance",
        "How much less frames count that are farther away. By default all count alike.",
        &settings.distance,
    );
    list.has("scene_threshold", "The change of brightness from one frame to the next that begins a scene, as for `scene_starts`. 25.5 by default. Frames of other scenes are left out. `none` takes the clip for one scene. The guide does not count here.", &settings.scene_threshold);
    list.has("guide", "A clip of the same format, size and length in which frames are compared, such as one whose noise was removed by other means, in the colours above all. That helps a lot. `none`, the default, is the clip itself.", &settings.guide);
}

fn smooth_colours_over_time(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = ColoursOverTimeSettings::default();
    given.set("frames", &mut settings.frames)?;
    given.set(
        "brightness_most_difference",
        &mut settings.brightness.most_difference,
    )?;
    given.set("brightness_strength", &mut settings.brightness.strength)?;
    given.set("brightness_falloff", &mut settings.brightness.falloff)?;
    given.set("brightness_power", &mut settings.brightness.power)?;
    given.set("u_most_difference", &mut settings.u.most_difference)?;
    given.set("u_strength", &mut settings.u.strength)?;
    given.set("u_falloff", &mut settings.u.falloff)?;
    given.set("u_power", &mut settings.u.power)?;
    given.set("v_most_difference", &mut settings.v.most_difference)?;
    given.set("v_strength", &mut settings.v.strength)?;
    given.set("v_falloff", &mut settings.v.falloff)?;
    given.set("v_power", &mut settings.v.power)?;
    given.set("distance", &mut settings.distance)?;
    given.set("scene_threshold", &mut settings.scene_threshold)?;
    given.set("guide", &mut settings.guide)?;
    clip.smooth_colours_over_time(&settings)
        .map_err(|error| error.to_string())
}

fn describe_replace_repeated(list: &mut Description) {
    let settings = ReplaceRepeatedSettings::default();
    list.has("threshold", "A frame that differs from the one before by at most this is a repetition. This is a mean over the brightness of all samples, in steps of 8-bit video, from 0 to 255. 0.13 by default.", &settings.threshold);
    list.has("most_frames", "How many repetitions in a row to replace at most, from 1 to 5, which is the default. If there are more, the picture is taken to stand still, and all of them stay.", &settings.most_frames);
}

fn replace_repeated(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = ReplaceRepeatedSettings::default();
    given.set("threshold", &mut settings.threshold)?;
    given.set("most_frames", &mut settings.most_frames)?;
    clip.replace_repeated(&settings)
        .map_err(|error| error.to_string())
}

fn describe_undo_decimation(list: &mut Description) {
    list.needs::<usize>("cycle", "Of how many frames one was left out.");
    list.needs::<usize>("offset", "Which of them that was, counted from 0.");
}

fn undo_decimation(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let cycle: usize = given.need("cycle")?;
    let offset: usize = given.need("offset")?;
    clip.undo_decimation(cycle, offset)
        .map_err(|error| error.to_string())
}

fn describe_contrasharpen(list: &mut Description) {
    list.needs::<Clip>(
        "original",
        "The clip from before the filter, or the one to compare with.",
    );
    list.needs::<usize>("radius", "How far to look, in samples.");
}

fn contrasharpen(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let original: Clip = given.need("original")?;
    let radius: usize = given.need("radius")?;
    clip.contrasharpen(original, radius)
        .map_err(|error| error.to_string())
}

fn describe_contrasharpen_dehaloed(list: &mut Description) {
    list.needs::<Clip>(
        "original",
        "The clip from before the filter, or the one to compare with.",
    );
    list.needs::<f32>("sharpness", "How much sharper.");
}

fn contrasharpen_dehaloed(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let original: Clip = given.need("original")?;
    let sharpness: f32 = given.need("sharpness")?;
    clip.contrasharpen_dehaloed(original, sharpness)
        .map_err(|error| error.to_string())
}

fn describe_deblock_qed(list: &mut Description) {
    let settings = DeblockQedSettings::default();
    list.has("borders_strength", "How strong to filter, from 0 to 60. Nothing happens if this and one of the offsets add up to less than 16.", &settings.borders.strength);
    list.has("borders_alpha_offset", "Added to the strength where it decides how large a step to filter, and how much. The sum is held to 0 to 60.", &settings.borders.alpha_offset);
    list.has(
        "borders_beta_offset",
        "Added to the strength where it decides how smooth both sides have to be.",
        &settings.borders.beta_offset,
    );
    list.has(
        "borders_filters_chroma",
        "Whether to filter U and V too.",
        &settings.borders.filters_chroma,
    );
    list.has("insides_strength", "How strong to filter, from 0 to 60. Nothing happens if this and one of the offsets add up to less than 16.", &settings.insides.strength);
    list.has("insides_alpha_offset", "Added to the strength where it decides how large a step to filter, and how much. The sum is held to 0 to 60.", &settings.insides.alpha_offset);
    list.has(
        "insides_beta_offset",
        "Added to the strength where it decides how smooth both sides have to be.",
        &settings.insides.beta_offset,
    );
    list.has(
        "insides_filters_chroma",
        "Whether to filter U and V too.",
        &settings.insides.filters_chroma,
    );
    list.has("colours", "What happens to U and V. This alone decides about them: `filters_chroma` of `borders` and `insides` has to stay on. `like_brightness` by default.", &settings.colours);
}

fn deblock_qed(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DeblockQedSettings::default();
    given.set("borders_strength", &mut settings.borders.strength)?;
    given.set("borders_alpha_offset", &mut settings.borders.alpha_offset)?;
    given.set("borders_beta_offset", &mut settings.borders.beta_offset)?;
    given.set(
        "borders_filters_chroma",
        &mut settings.borders.filters_chroma,
    )?;
    given.set("insides_strength", &mut settings.insides.strength)?;
    given.set("insides_alpha_offset", &mut settings.insides.alpha_offset)?;
    given.set("insides_beta_offset", &mut settings.insides.beta_offset)?;
    given.set(
        "insides_filters_chroma",
        &mut settings.insides.filters_chroma,
    )?;
    given.set("colours", &mut settings.colours)?;
    clip.deblock_qed(&settings)
        .map_err(|error| error.to_string())
}

fn describe_even_out_fades(list: &mut Description) {
    list.needs::<[f32; 3]>("colour", "The colour that the picture fades to or from: three numbers from 0 to 255, one for each plane. Black is `16,128,128` in most videos.");
    list.needs::<FadeStrength>("strength", "How to even it out.");
}

fn even_out_fades(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let colour: [f32; 3] = given.need("colour")?;
    let strength: FadeStrength = given.need("strength")?;
    clip.even_out_fades(colour, strength)
        .map_err(|error| error.to_string())
}

fn describe_remove_field_leftovers(list: &mut Description) {
    let settings = FieldLeftoversSettings::default();
    list.has("order", "Which field came first before the frames were put together again. It matters little, and not at all without `compares_frames`. `top_first` by default.", &settings.order);
    list.has("compares_frames", "Whether to compare with the frames before and after, so that rows that do not move are taken from there. On by default.", &settings.compares_frames);
    list.has("radius", "Every sample has to lie between the least and the most that the other field shows in this many columns and rows around it, from 1 to 3. More keep more detail, and more leftovers at edges. 2 by default.", &settings.radius);
    list.has("most_change_factor", "How much each of the two passes may change a sample, as a multiple of how much it, or one close to it in the same field, differs from the more similar one of the frames before and after. From 0 to 255, or `none` for any change. 2 by default, so what stands still stays, and so do the first frame and the last.", &settings.most_change_factor);
}

fn remove_field_leftovers(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = FieldLeftoversSettings::default();
    given.set("order", &mut settings.order)?;
    given.set("compares_frames", &mut settings.compares_frames)?;
    given.set("radius", &mut settings.radius)?;
    given.set("most_change_factor", &mut settings.most_change_factor)?;
    clip.remove_field_leftovers(&settings)
        .map_err(|error| error.to_string())
}

fn describe_vinverse(list: &mut Description) {
    let settings = VinverseSettings::default();
    list.has("sharpness", "How much of the detail that is lost with the combing is brought back, from 0 to 20. 2.7 by default.", &settings.sharpness);
    list.has("kept_if_unlike", "How much of a change is kept where the combing and the lost detail point to different sides, from 0 to 1. 0.25 by default.", &settings.kept_if_unlike);
    list.has("most_change", "No sample changes by more than this many steps of 8-bit video, up to 255, which is the default.", &settings.most_change);
}

fn vinverse(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = VinverseSettings::default();
    given.set("sharpness", &mut settings.sharpness)?;
    given.set("kept_if_unlike", &mut settings.kept_if_unlike)?;
    given.set("most_change", &mut settings.most_change)?;
    clip.vinverse(&settings).map_err(|error| error.to_string())
}

fn describe_fine_sharp(list: &mut Description) {
    let settings = FineSharpSettings::default();
    list.has(
        "strength",
        "How much sharper detail gets, from 0 to 255. 2 by default.",
        &settings.strength,
    );
    list.has("softening", "How much of what was added is taken back where it is not finer than its surroundings, from 0 to 1.5. This makes halos at edges weaker. `none`, the default, goes with `strength`: 0.6 for 1, 0.9 for 2 and 1.19 for 4.", &settings.softening);
    list.has("edge_sharpening", "How much of a last sharpening of edges to mix in, from 0 to 1. It cannot make halos, as it stays within the samples around. 0.19 by default.", &settings.edge_sharpening);
    list.has("neutral_detail", "Detail of this many steps gets just `strength` more, but for the damping. Finer detail gains more in proportion, stronger detail less. From 0.001 to 255, 1.49 by default.", &settings.neutral_detail);
    list.has("unevenness", "How uneven that is, from 1, where all detail gains in proportion, to 100. 1.272 by default.", &settings.unevenness);
    list.has("faint_damping", "Keeps the faintest detail, which mostly is noise, from gaining much: that whose square is below this. From 0 to 65025. `none`, the default, is 0.1 more than `strength`.", &settings.faint_damping);
    list.has(
        "mild_damping",
        "The same for detail below this many steps, but milder. From 0 to 255, 0.01 by default.",
        &settings.mild_damping,
    );
    list.has(
        "surroundings",
        "What the surroundings are. `blur_then_median` by default.",
        &settings.surroundings,
    );
}

fn fine_sharp(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = FineSharpSettings::default();
    given.set("strength", &mut settings.strength)?;
    given.set("softening", &mut settings.softening)?;
    given.set("edge_sharpening", &mut settings.edge_sharpening)?;
    given.set("neutral_detail", &mut settings.neutral_detail)?;
    given.set("unevenness", &mut settings.unevenness)?;
    given.set("faint_damping", &mut settings.faint_damping)?;
    given.set("mild_damping", &mut settings.mild_damping)?;
    given.set("surroundings", &mut settings.surroundings)?;
    clip.fine_sharp(&settings)
        .map_err(|error| error.to_string())
}

fn describe_soothe(list: &mut Description) {
    list.needs::<Clip>(
        "original",
        "The clip from before the filter, or the one to compare with.",
    );
    let settings = SootheSettings::default();
    list.has("over_time", "How much of the change goes that frames before and after do not have at the same place. 0.75 by default.", &settings.over_time);
    list.has(
        "frames",
        "How many frames before and after to look at, from 1 to 5. 1 by default.",
        &settings.frames,
    );
    list.has("scene_threshold", "The change of brightness from one frame to the next that begins a scene, as for `scene_starts`. 25.5 by default. For RGB, only red is looked at. Frames of other scenes do not count. `none` takes the clip for one scene.", &settings.scene_threshold);
    list.has("in_space", "How much of the change goes that samples around do not have. This comes first. 0 by default.", &settings.in_space);
    list.has(
        "radius",
        "How far around to look, from 1 to 10 samples. 1 by default.",
        &settings.radius,
    );
}

fn soothe(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let original: Clip = given.need("original")?;
    let mut settings = SootheSettings::default();
    given.set("over_time", &mut settings.over_time)?;
    given.set("frames", &mut settings.frames)?;
    given.set("scene_threshold", &mut settings.scene_threshold)?;
    given.set("in_space", &mut settings.in_space)?;
    given.set("radius", &mut settings.radius)?;
    clip.soothe(original, &settings)
        .map_err(|error| error.to_string())
}

fn describe_darken_lines(list: &mut Description) {
    let settings = DarkenLinesSettings::default();
    list.has("strength", "How much darker lines get, as a share of how much darker they are than what is around them. From 0 to 10, 0.375 by default.", &settings.strength);
    list.has("most_contrast", "The most that a line counts as darker than what is around it, from 0 to 255. Very dark lines gain no more than others this way. 42.5 by default.", &settings.most_contrast);
    list.has("brightest", "Surroundings count as no brighter than this, so that grey lines on white stay grey. From 0 to 255, which switches this off. 191 by default, which is for limited range. For full range and floats, that is 204.", &settings.brightest);
    list.has("threshold", "Lines that are at most this much darker than their surroundings stay as they are, from 0 to 255. 4 by default.", &settings.threshold);
    list.has("thinning", "How much thinner lines get, from 0 to 10. What is left of them gets darker, too. 0 by default, 1.5 is a good start.", &settings.thinning);
}

fn darken_lines(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = DarkenLinesSettings::default();
    given.set("strength", &mut settings.strength)?;
    given.set("most_contrast", &mut settings.most_contrast)?;
    given.set("brightest", &mut settings.brightest)?;
    given.set("threshold", &mut settings.threshold)?;
    given.set("thinning", &mut settings.thinning)?;
    clip.darken_lines(&settings)
        .map_err(|error| error.to_string())
}

fn describe_fine_dehalo2(list: &mut Description) {
    let settings = FineDehalo2Settings::default();
    list.has("radius", "How wide the second ring is, from 1 to 8 samples. The samples from `radius + 1` to `2 * radius` away count as the line that made it. 2 by default.", &settings.radius);
    list.has(
        "bright",
        "How much of bright rings to remove, from 0 to 1. 1 by default.",
        &settings.bright,
    );
    list.has(
        "dark",
        "How much of dark rings to remove, from 0 to 1. 1 by default.",
        &settings.dark,
    );
}

fn fine_dehalo2(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = FineDehalo2Settings::default();
    given.set("radius", &mut settings.radius)?;
    given.set("bright", &mut settings.bright)?;
    given.set("dark", &mut settings.dark)?;
    clip.fine_dehalo2(&settings)
        .map_err(|error| error.to_string())
}

fn describe_vine_dehalo(list: &mut Description) {
    let settings = VineDehaloSettings::default();
    list.has("strength", "How different samples may be and still be averaged, in steps of 8-bit video, from 0.1 to 128: at so much, one counts 37 % of an equal one. 16 by default.", &settings.strength);
    list.has("enlarged_part", "How much counts, from 0 to 1, what was cleaned at twice the size. That keeps a little more detail than cleaning at the size it has, which makes up the rest. 0.645 by default.", &settings.enlarged_part);
    list.has("blur", "What counts as detail, and so may change: what a blur with this standard deviation takes away, from 0.1 to 16 samples. 1 by default.", &settings.blur);
}

fn vine_dehalo(clip: Clip, given: &mut Given<'_>) -> Result<Clip, String> {
    let mut settings = VineDehaloSettings::default();
    given.set("strength", &mut settings.strength)?;
    given.set("enlarged_part", &mut settings.enlarged_part)?;
    given.set("blur", &mut settings.blur)?;
    clip.vine_dehalo(&settings)
        .map_err(|error| error.to_string())
}

impl Choose for BandingMethod {
    const CHOICES: &'static [Choice] = &[Choice {
        name: "three_passes",
        about: "Three times, from far to near. For clean pictures with much banding: `mdb_bilateral`.",
    }];
    const VALUES: &'static [Self] = &[Self::ThreePasses];

    fn place(&self) -> Option<usize> {
        match self {
            Self::ThreePasses => Some(0),
            _ => None,
        }
    }
}

impl Choose for CameraEdges {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "repeat",
            about: "Its last samples again.",
        },
        Choice {
            name: "current",
            about: "The current frame, in `steady_camera` as it was.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Repeat, Self::Current];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Repeat => Some(0),
            Self::Current => Some(1),
            _ => None,
        }
    }
}

impl Choose for CameraMoves {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "shift",
            about: "The whole picture shifts. This is surer for small shaking.",
        },
        Choice {
            name: "all",
            about: "The picture shifts, turns and gets larger or smaller.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Shift, Self::All];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Shift => Some(0),
            Self::All => Some(1),
            _ => None,
        }
    }
}

impl Choose for ChromaLocation {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "unspecified",
            about: "Not known.",
        },
        Choice {
            name: "left",
            about: "On the left column, halfway between rows.",
        },
        Choice {
            name: "center",
            about: "In the middle of the four luma samples.",
        },
        Choice {
            name: "top_left",
            about: "On the top left luma sample.",
        },
        Choice {
            name: "top",
            about: "On the top row, halfway between columns.",
        },
        Choice {
            name: "bottom_left",
            about: "On the bottom left luma sample.",
        },
        Choice {
            name: "bottom",
            about: "On the bottom row, halfway between columns.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Unspecified,
        Self::Left,
        Self::Center,
        Self::TopLeft,
        Self::Top,
        Self::BottomLeft,
        Self::Bottom,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Unspecified => Some(0),
            Self::Left => Some(1),
            Self::Center => Some(2),
            Self::TopLeft => Some(3),
            Self::Top => Some(4),
            Self::BottomLeft => Some(5),
            Self::Bottom => Some(6),
            _ => None,
        }
    }
}

impl Choose for ClenseFrames {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "around",
            about: "The one before and the one after: a median of three frames.",
        },
        Choice {
            name: "later",
            about: "The next two. A sample may go from the value in the further one to as far on the other side of the nearer one.",
        },
        Choice {
            name: "earlier",
            about: "The same with the previous two.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Around, Self::Later, Self::Earlier];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Around => Some(0),
            Self::Later => Some(1),
            Self::Earlier => Some(2),
            _ => None,
        }
    }
}

impl Choose for ColourDistanceWeight {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "equal",
            about: "All alike, which removes the most noise.",
        },
        Choice {
            name: "root",
            about: "The next one 71 %, falling to 0 beyond the last one like a square root.",
        },
        Choice {
            name: "fraction",
            about: "The next ones a half, a third, a quarter and so on.",
        },
        Choice {
            name: "sine",
            about: "The next one 84 % with 1 frame, 68 % with 2, and down to 52 % with 10, falling evenly to about 1 divided by the number of frames.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Equal, Self::Root, Self::Fraction, Self::Sine];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Equal => Some(0),
            Self::Root => Some(1),
            Self::Fraction => Some(2),
            Self::Sine => Some(3),
            _ => None,
        }
    }
}

impl Choose for ColourFalloff {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "even",
            about: "Half at half of `most_difference`.",
        },
        Choice {
            name: "late",
            about: "Still 85 % at half of it, which removes more noise.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Even, Self::Late];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Even => Some(0),
            Self::Late => Some(1),
            _ => None,
        }
    }
}

impl Choose for ColourPrimaries {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "unspecified",
            about: "Not known.",
        },
        Choice {
            name: "bt709",
            about: "BT.709, HD video and sRGB.",
        },
        Choice {
            name: "bt470_m",
            about: "BT.470 System M, old NTSC.",
        },
        Choice {
            name: "bt470_bg",
            about: "BT.470 System B/G, PAL and SECAM.",
        },
        Choice {
            name: "smpte170_m",
            about: "SMPTE 170M, NTSC.",
        },
        Choice {
            name: "smpte240_m",
            about: "SMPTE 240M, early HD.",
        },
        Choice {
            name: "film",
            about: "Generic film.",
        },
        Choice {
            name: "bt2020",
            about: "BT.2020 and BT.2100, UHD and HDR video.",
        },
        Choice {
            name: "smpte_st428",
            about: "SMPTE ST 428-1, CIE XYZ.",
        },
        Choice {
            name: "dci_p3",
            about: "SMPTE RP 431-2, cinema P3.",
        },
        Choice {
            name: "display_p3",
            about: "SMPTE EG 432-1, P3 with a D65 white.",
        },
        Choice {
            name: "ebu3213",
            about: "EBU Tech 3213-E.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Unspecified,
        Self::Bt709,
        Self::Bt470M,
        Self::Bt470Bg,
        Self::Smpte170M,
        Self::Smpte240M,
        Self::Film,
        Self::Bt2020,
        Self::SmpteSt428,
        Self::DciP3,
        Self::DisplayP3,
        Self::Ebu3213,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Unspecified => Some(0),
            Self::Bt709 => Some(1),
            Self::Bt470M => Some(2),
            Self::Bt470Bg => Some(3),
            Self::Smpte170M => Some(4),
            Self::Smpte240M => Some(5),
            Self::Film => Some(6),
            Self::Bt2020 => Some(7),
            Self::SmpteSt428 => Some(8),
            Self::DciP3 => Some(9),
            Self::DisplayP3 => Some(10),
            Self::Ebu3213 => Some(11),
            _ => None,
        }
    }
}

impl Choose for ColourRange {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "unspecified",
            about: "Not known.",
        },
        Choice {
            name: "limited",
            about: "Black is 16 and white is 235 in 8 bits. Usual for video.",
        },
        Choice {
            name: "full",
            about: "Every value is used, from 0 to the maximum.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Unspecified, Self::Limited, Self::Full];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Unspecified => Some(0),
            Self::Limited => Some(1),
            Self::Full => Some(2),
            _ => None,
        }
    }
}

impl Choose for CombCheck {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "never",
            about: "The choice stays as the comparison made it.",
        },
        Choice {
            name: "scene_changes",
            about: "Next to a complete change of the picture, where the comparison is often wrong.",
        },
        Choice {
            name: "always",
            about: "In every frame, which is slower.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Never, Self::SceneChanges, Self::Always];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Never => Some(0),
            Self::SceneChanges => Some(1),
            Self::Always => Some(2),
            _ => None,
        }
    }
}

impl Choose for CombMetric {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "shape",
            about: "It stands out from the rows above and below, and from the shape of the five rows around it.",
        },
        Choice {
            name: "product",
            about: "The product of the differences from the rows above and below is large. This finds more.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Shape, Self::Product];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Shape => Some(0),
            Self::Product => Some(1),
            _ => None,
        }
    }
}

impl Choose for DebandSamples {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "square",
            about: "The corners of a tilted square: mode 2 of f3kdb.",
        },
        Choice {
            name: "cross",
            about: "Above, below, left and right, each pair on its own: mode 4.",
        },
        Choice {
            name: "column",
            about: "Above and below: mode 1.",
        },
        Choice {
            name: "row",
            about: "Left and right: mode 3.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Square, Self::Cross, Self::Column, Self::Row];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Square => Some(0),
            Self::Cross => Some(1),
            Self::Column => Some(2),
            Self::Row => Some(3),
            _ => None,
        }
    }
}

impl Choose for DeblockedColours {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "like_brightness",
            about: "Like the brightness.",
        },
        Choice {
            name: "like_borders",
            about: "With `borders` alone, everywhere.",
        },
        Choice {
            name: "like_insides",
            about: "With `insides` alone, everywhere, which is stronger by default.",
        },
        Choice {
            name: "untouched",
            about: "They stay as they are.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::LikeBrightness,
        Self::LikeBorders,
        Self::LikeInsides,
        Self::Untouched,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::LikeBrightness => Some(0),
            Self::LikeBorders => Some(1),
            Self::LikeInsides => Some(2),
            Self::Untouched => Some(3),
            _ => None,
        }
    }
}

impl Choose for DescaleEdges {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "mirrored",
            about: "The picture in reverse, as most scalers do.",
        },
        Choice {
            name: "repeated",
            about: "The last sample again.",
        },
        Choice {
            name: "black",
            about: "Black, so that the enlargement gets darker there. Integer YUV and grey do not allow it, as 0 is not black there: convert them to floats first.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Mirrored, Self::Repeated, Self::Black];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Mirrored => Some(0),
            Self::Repeated => Some(1),
            Self::Black => Some(2),
            _ => None,
        }
    }
}

impl Choose for DetailEdges {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "kirsch",
            about: "The strongest of eight directions. An edge counts 15 times as much as it is high. The default.",
        },
        Choice {
            name: "prewitt",
            about: "The slope across and down. An edge counts 3 times as much as it is high.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Kirsch, Self::Prewitt];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Kirsch => Some(0),
            Self::Prewitt => Some(1),
            _ => None,
        }
    }
}

impl Choose for DfttestWindow {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "hann",
            about: "One period of a cosine.",
        },
        Choice {
            name: "hamming",
            about: "The same, but not down to 0 at the edges.",
        },
        Choice {
            name: "blackman",
            about: "Narrower, with two cosines.",
        },
        Choice {
            name: "blackman_harris",
            about: "Narrower still, with three cosines.",
        },
        Choice {
            name: "blackman_harris7",
            about: "With six cosines.",
        },
        Choice {
            name: "flat_top",
            about: "Measures how strong frequencies are most exactly.",
        },
        Choice {
            name: "rectangular",
            about: "All samples count the same.",
        },
        Choice {
            name: "bartlett",
            about: "A triangle.",
        },
        Choice {
            name: "bartlett_hann",
            about: "Between a triangle and a cosine.",
        },
        Choice {
            name: "nuttall",
            about: "Much like `blackman_harris`.",
        },
        Choice {
            name: "blackman_nuttall",
            about: "Between `blackman_harris` and `nuttall`.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Hann,
        Self::Hamming,
        Self::Blackman,
        Self::BlackmanHarris,
        Self::BlackmanHarris7,
        Self::FlatTop,
        Self::Rectangular,
        Self::Bartlett,
        Self::BartlettHann,
        Self::Nuttall,
        Self::BlackmanNuttall,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Hann => Some(0),
            Self::Hamming => Some(1),
            Self::Blackman => Some(2),
            Self::BlackmanHarris => Some(3),
            Self::BlackmanHarris7 => Some(4),
            Self::FlatTop => Some(5),
            Self::Rectangular => Some(6),
            Self::Bartlett => Some(7),
            Self::BartlettHann => Some(8),
            Self::Nuttall => Some(9),
            Self::BlackmanNuttall => Some(10),
            _ => None,
        }
    }
}

impl Choose for Dither {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "none",
            about: "To the nearest value. Smooth areas may show steps.",
        },
        Choice {
            name: "ordered",
            about: "Up or down in a fixed pattern of 8x8 samples, so that the average is right. Hides steps, and is the same in every frame.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::None, Self::Ordered];

    fn place(&self) -> Option<usize> {
        match self {
            Self::None => Some(0),
            Self::Ordered => Some(1),
            _ => None,
        }
    }
}

impl Choose for DpirTask {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "noise",
            about: "Noise, with `drunet_color.pth` or `drunet_gray.pth`.",
        },
        Choice {
            name: "blocks",
            about: "The edges of blocks and the other damage of strong compression, with `drunet_deblocking_color.pth` or `drunet_deblocking_grayscale.pth`.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Noise, Self::Blocks];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Noise => Some(0),
            Self::Blocks => Some(1),
            _ => None,
        }
    }
}

impl Choose for EdgeOperator {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "simple",
            about: "Only the four nearest: `op` 0 of TCanny.",
        },
        Choice {
            name: "prewitt",
            about: "All eight, equally: 1.",
        },
        Choice {
            name: "sobel",
            about: "More from the nearest: 2.",
        },
        Choice {
            name: "scharr",
            about: "Closer to equal in all directions: 3.",
        },
        Choice {
            name: "kroon",
            about: "The same with other numbers: 4.",
        },
        Choice {
            name: "kirsch",
            about: "The strongest of eight directions: 5.",
        },
        Choice {
            name: "fdog",
            about: "The first derivative of a Gaussian over 24 neighbours, for edges in noise: 6.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Simple,
        Self::Prewitt,
        Self::Sobel,
        Self::Scharr,
        Self::Kroon,
        Self::Kirsch,
        Self::Fdog,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Simple => Some(0),
            Self::Prewitt => Some(1),
            Self::Sobel => Some(2),
            Self::Scharr => Some(3),
            Self::Kroon => Some(4),
            Self::Kirsch => Some(5),
            Self::Fdog => Some(6),
            _ => None,
        }
    }
}

impl Choose for Eedi3Strictness {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "least",
            about: "The better one, so that most directions stay: 1 in the original.",
        },
        Choice {
            name: "mean",
            about: "The mean of both: 2.",
        },
        Choice {
            name: "most",
            about: "The worse one: 3.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Least, Self::Mean, Self::Most];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Least => Some(0),
            Self::Mean => Some(1),
            Self::Most => Some(2),
            _ => None,
        }
    }
}

impl Choose for EnlargeSides {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "both",
            about: "The width and the height.",
        },
        Choice {
            name: "width",
            about: "The width alone. Rows are not mixed.",
        },
        Choice {
            name: "height",
            about: "The height alone. Columns are not mixed.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Both, Self::Width, Self::Height];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Both => Some(0),
            Self::Width => Some(1),
            Self::Height => Some(2),
            _ => None,
        }
    }
}

impl Choose for FadeStrength {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "average",
            about: "The one in the middle. Where one field has almost reached the colour, this can turn its noise into bright dots.",
        },
        Choice {
            name: "nearer",
            about: "That of the field which is closer to the colour of the fade. This never makes noise stronger, but a fade to black gets darker.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Average, Self::Nearer];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Average => Some(0),
            Self::Nearer => Some(1),
            _ => None,
        }
    }
}

impl Choose for FieldOrder {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "unspecified",
            about: "Not known.",
        },
        Choice {
            name: "progressive",
            about: "One picture, not two fields.",
        },
        Choice {
            name: "top_first",
            about: "Interlaced: the field with the top row comes first.",
        },
        Choice {
            name: "bottom_first",
            about: "Interlaced: the field with the second row comes first.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Unspecified,
        Self::Progressive,
        Self::TopFirst,
        Self::BottomFirst,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Unspecified => Some(0),
            Self::Progressive => Some(1),
            Self::TopFirst => Some(2),
            Self::BottomFirst => Some(3),
            _ => None,
        }
    }
}

impl Choose for FineSharpSurroundings {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "blur_then_median",
            about: "The median of a blur. Weaker.",
        },
        Choice {
            name: "median_then_blur",
            about: "The blur of a median. Stronger.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::BlurThenMedian, Self::MedianThenBlur];

    fn place(&self) -> Option<usize> {
        match self {
            Self::BlurThenMedian => Some(0),
            Self::MedianThenBlur => Some(1),
            _ => None,
        }
    }
}

impl Choose for GuidedEdges {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "contrast",
            about: "By the contrast around a sample alone: the first guided filter. It leaves halos.",
        },
        Choice {
            name: "weighted",
            about: "It smooths less where the contrast is high for this picture, and more elsewhere.",
        },
        Choice {
            name: "gradient",
            about: "The same, and it keeps the slope of edges. The default.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Contrast, Self::Weighted, Self::Gradient];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Contrast => Some(0),
            Self::Weighted => Some(1),
            Self::Gradient => Some(2),
            _ => None,
        }
    }
}

impl Choose for HdrGamut {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "display_p3",
            about: "Those of digital cinema. Nearly all films and series keep to them.",
        },
        Choice {
            name: "bt2020",
            about: "All that BT.2020 has. Other colours get a little paler with it.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::DisplayP3, Self::Bt2020];

    fn place(&self) -> Option<usize> {
        match self {
            Self::DisplayP3 => Some(0),
            Self::Bt2020 => Some(1),
            _ => None,
        }
    }
}

impl Choose for HdrGamutMapping {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "perceptual",
            about: "Keeps pale colours, and moves strong ones closer together, so that they can still be told apart. The default (`perceptual`).",
        },
        Choice {
            name: "soft_clip",
            about: "Makes strong colours paler little by little, and shifts their hue to that of the same colour in ordinary video (`softclip`). The table for this takes a few seconds on a CPU, once at the start.",
        },
        Choice {
            name: "relative",
            about: "Keeps all colours that ordinary video has, and moves the others to its edge: paler, and strong ones also darker or brighter. Different strong colours can become one (`relative`).",
        },
        Choice {
            name: "desaturate",
            about: "The same, but only paler. Strong colours can lose much (`desaturate`).",
        },
        Choice {
            name: "darken",
            about: "Makes the whole picture darker, so that fewer colours have to move, and then does the same as `relative` (`darken`).",
        },
        Choice {
            name: "linear",
            about: "Makes all colours paler by the same factor, until nearly every one fits (`linear`).",
        },
        Choice {
            name: "saturation",
            about: "Takes the numbers of red, green and blue as they are, so the strongest colours become the strongest of ordinary video. All get paler and hues change (`saturation`).",
        },
        Choice {
            name: "clip",
            about: "Holds red, green and blue to what there is, each alone. This changes hues (`clip`).",
        },
        Choice {
            name: "highlight",
            about: "Shows which colours do not fit: brighter, and in the opposite hue (`highlight`).",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Perceptual,
        Self::SoftClip,
        Self::Relative,
        Self::Desaturate,
        Self::Darken,
        Self::Linear,
        Self::Saturation,
        Self::Clip,
        Self::Highlight,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Perceptual => Some(0),
            Self::SoftClip => Some(1),
            Self::Relative => Some(2),
            Self::Desaturate => Some(3),
            Self::Darken => Some(4),
            Self::Linear => Some(5),
            Self::Saturation => Some(6),
            Self::Clip => Some(7),
            Self::Highlight => Some(8),
            _ => None,
        }
    }
}

impl Choose for MaskShape {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "square",
            about: "As far to the corners as to the sides.",
        },
        Choice {
            name: "diamond",
            about: "With its corners at the sides.",
        },
        Choice {
            name: "round",
            about: "An octagon, which is nearly a circle.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Square, Self::Diamond, Self::Round];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Square => Some(0),
            Self::Diamond => Some(1),
            Self::Round => Some(2),
            _ => None,
        }
    }
}

impl Choose for MatrixCoefficients {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "unspecified",
            about: "Not known.",
        },
        Choice {
            name: "identity",
            about: "No conversion: the planes are red, green and blue.",
        },
        Choice {
            name: "bt709",
            about: "BT.709.",
        },
        Choice {
            name: "fcc",
            about: "The old FCC values.",
        },
        Choice {
            name: "bt470_bg",
            about: "BT.470 System B/G, the same values as SMPTE 170M.",
        },
        Choice {
            name: "smpte170_m",
            about: "SMPTE 170M, the same values as BT.601.",
        },
        Choice {
            name: "smpte240_m",
            about: "SMPTE 240M.",
        },
        Choice {
            name: "ycg_co",
            about: "YCgCo.",
        },
        Choice {
            name: "bt2020_non_constant",
            about: "BT.2020, non-constant luminance.",
        },
        Choice {
            name: "bt2020_constant",
            about: "BT.2020, constant luminance.",
        },
        Choice {
            name: "smpte_st2085",
            about: "SMPTE ST 2085.",
        },
        Choice {
            name: "chromaticity_non_constant",
            about: "Derived from the primaries, non-constant luminance.",
        },
        Choice {
            name: "chromaticity_constant",
            about: "Derived from the primaries, constant luminance.",
        },
        Choice {
            name: "ict_cp",
            about: "BT.2100 ICtCp.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Unspecified,
        Self::Identity,
        Self::Bt709,
        Self::Fcc,
        Self::Bt470Bg,
        Self::Smpte170M,
        Self::Smpte240M,
        Self::YCgCo,
        Self::Bt2020NonConstant,
        Self::Bt2020Constant,
        Self::SmpteSt2085,
        Self::ChromaticityNonConstant,
        Self::ChromaticityConstant,
        Self::ICtCp,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Unspecified => Some(0),
            Self::Identity => Some(1),
            Self::Bt709 => Some(2),
            Self::Fcc => Some(3),
            Self::Bt470Bg => Some(4),
            Self::Smpte170M => Some(5),
            Self::Smpte240M => Some(6),
            Self::YCgCo => Some(7),
            Self::Bt2020NonConstant => Some(8),
            Self::Bt2020Constant => Some(9),
            Self::SmpteSt2085 => Some(10),
            Self::ChromaticityNonConstant => Some(11),
            Self::ChromaticityConstant => Some(12),
            Self::ICtCp => Some(13),
            _ => None,
        }
    }
}

impl Choose for MotionPrecision {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "whole",
            about: "Whole samples. The fastest.",
        },
        Choice {
            name: "half",
            about: "Halves of a sample.",
        },
        Choice {
            name: "quarter",
            about: "Quarters of a sample.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Whole, Self::Half, Self::Quarter];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Whole => Some(0),
            Self::Half => Some(1),
            Self::Quarter => Some(2),
            _ => None,
        }
    }
}

impl Choose for NlMeansWeighting {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "compact",
            about: "Less and less up to the strength, and from there on not at all.",
        },
        Choice {
            name: "gaussian",
            about: "By a bell curve, as in the paper and by default in KNLMeansCL. At the strength it is 37 %, and beyond that it still counts a little. The same strength removes more noise than with `compact`, and more detail.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Compact, Self::Gaussian];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Compact => Some(0),
            Self::Gaussian => Some(1),
            _ => None,
        }
    }
}

impl Choose for Nnedi3Neurons {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "n16",
            about: "16 of each kind.",
        },
        Choice {
            name: "n32",
            about: "32 of each kind.",
        },
        Choice {
            name: "n64",
            about: "64 of each kind.",
        },
        Choice {
            name: "n128",
            about: "128 of each kind.",
        },
        Choice {
            name: "n256",
            about: "256 of each kind.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::N16, Self::N32, Self::N64, Self::N128, Self::N256];

    fn place(&self) -> Option<usize> {
        match self {
            Self::N16 => Some(0),
            Self::N32 => Some(1),
            Self::N64 => Some(2),
            Self::N128 => Some(3),
            Self::N256 => Some(4),
            _ => None,
        }
    }
}

impl Choose for Nnedi3Prescreen {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "off",
            about: "All of them. Slow.",
        },
        Choice {
            name: "older",
            about: "The older prescreener. It uses the network more often than the newer ones.",
        },
        Choice {
            name: "level0",
            about: "The newer prescreener where it uses the network least often. The fastest.",
        },
        Choice {
            name: "level1",
            about: "It uses the network more often.",
        },
        Choice {
            name: "level2",
            about: "It uses the network most often of these three.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Off,
        Self::Older,
        Self::Level0,
        Self::Level1,
        Self::Level2,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Off => Some(0),
            Self::Older => Some(1),
            Self::Level0 => Some(2),
            Self::Level1 => Some(3),
            Self::Level2 => Some(4),
            _ => None,
        }
    }
}

impl Choose for Nnedi3TrainedFor {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "absolute_error",
            about: "The mean difference to the true picture.",
        },
        Choice {
            name: "squared_error",
            about: "The mean of its square, which avoids large mistakes more than small ones.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::AbsoluteError, Self::SquaredError];

    fn place(&self) -> Option<usize> {
        match self {
            Self::AbsoluteError => Some(0),
            Self::SquaredError => Some(1),
            _ => None,
        }
    }
}

impl Choose for Nnedi3Window {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "w8_h6",
            about: "8 by 6 samples.",
        },
        Choice {
            name: "w16_h6",
            about: "16 by 6 samples.",
        },
        Choice {
            name: "w32_h6",
            about: "32 by 6 samples.",
        },
        Choice {
            name: "w48_h6",
            about: "48 by 6 samples.",
        },
        Choice {
            name: "w8_h4",
            about: "8 by 4 samples.",
        },
        Choice {
            name: "w16_h4",
            about: "16 by 4 samples.",
        },
        Choice {
            name: "w32_h4",
            about: "32 by 4 samples.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::W8H6,
        Self::W16H6,
        Self::W32H6,
        Self::W48H6,
        Self::W8H4,
        Self::W16H4,
        Self::W32H4,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::W8H6 => Some(0),
            Self::W16H6 => Some(1),
            Self::W32H6 => Some(2),
            Self::W48H6 => Some(3),
            Self::W8H4 => Some(4),
            Self::W16H4 => Some(5),
            Self::W32H4 => Some(6),
            _ => None,
        }
    }
}

impl Choose for PlaneLayout {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "grey",
            about: "One plane of brightness.",
        },
        Choice {
            name: "yuv420",
            about: "Y, U, V. Chroma has half the width and half the height.",
        },
        Choice {
            name: "yuv422",
            about: "Y, U, V. Chroma has half the width.",
        },
        Choice {
            name: "yuv444",
            about: "Y, U, V, all the same size.",
        },
        Choice {
            name: "rgb",
            about: "Red, green, blue, all the same size.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Grey,
        Self::Yuv420,
        Self::Yuv422,
        Self::Yuv444,
        Self::Rgb,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Grey => Some(0),
            Self::Yuv420 => Some(1),
            Self::Yuv422 => Some(2),
            Self::Yuv444 => Some(3),
            Self::Rgb => Some(4),
            _ => None,
        }
    }
}

impl Choose for QtgmcBackBlend {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "off",
            about: "Never.",
        },
        Choice {
            name: "before_limit",
            about: "Before the limit. The weakest.",
        },
        Choice {
            name: "after_limit",
            about: "After the limit. The strongest. The same as `before_limit` with `limits_last`, or without a limit.",
        },
        Choice {
            name: "both",
            about: "Both.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Off, Self::BeforeLimit, Self::AfterLimit, Self::Both];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Off => Some(0),
            Self::BeforeLimit => Some(1),
            Self::AfterLimit => Some(2),
            Self::Both => Some(3),
            _ => None,
        }
    }
}

impl Choose for QtgmcLossless {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "off",
            about: "Nowhere.",
        },
        Choice {
            name: "before_sharpening",
            about: "Before sharpening. The result is close to the source and has few faults. The same as `off` if `smooth_frames` is 0.",
        },
        Choice {
            name: "at_the_end",
            about: "At the end, so the result holds the source's rows as they are. With `noise_cleans_source`, they are those without noise, and what is given back comes on top. Combs can stay where the other rows do not fit them.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Off, Self::BeforeSharpening, Self::AtTheEnd];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Off => Some(0),
            Self::BeforeSharpening => Some(1),
            Self::AtTheEnd => Some(2),
            _ => None,
        }
    }
}

impl Choose for QtgmcNoiseRows {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "generated",
            about: "It is new, and about 70 % as strong as in the rows around.",
        },
        Choice {
            name: "from_next_field",
            about: "From the next field, which has these rows. So half of the noise is one frame early. The last frame has no next field, and gets it from the rows above and below.",
        },
        Choice {
            name: "interpolated",
            about: "From the rows above and below, on a cubic curve. That is coarse.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Generated, Self::FromNextField, Self::Interpolated];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Generated => Some(0),
            Self::FromNextField => Some(1),
            Self::Interpolated => Some(2),
            _ => None,
        }
    }
}

impl Choose for QtgmcSharpenLimit {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "off",
            about: "Nothing.",
        },
        Choice {
            name: "around",
            about: "The smallest and the largest sample around it.",
        },
        Choice {
            name: "over_time",
            about: "The smallest and the largest sample at its place in the frames around, moved along.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Off, Self::Around, Self::OverTime];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Off => Some(0),
            Self::Around => Some(1),
            Self::OverTime => Some(2),
            _ => None,
        }
    }
}

impl Choose for QtgmcSourceMatch {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "off",
            about: "Not at all.",
        },
        Choice {
            name: "once",
            about: "Once.",
        },
        Choice {
            name: "twice",
            about: "Once, and then what is still missing. Nearly all detail comes back, and some jagged edges.",
        },
        Choice {
            name: "three_times",
            about: "The same with one step more, for fewer jagged edges.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Off, Self::Once, Self::Twice, Self::ThreeTimes];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Off => Some(0),
            Self::Once => Some(1),
            Self::Twice => Some(2),
            Self::ThreeTimes => Some(3),
            _ => None,
        }
    }
}

impl Choose for RebuildReason {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "damaged",
            about: "Nothing of them can be used. They are never looked at. Their times come from the frames around them, and where those do not go together, the nearer one is shown.",
        },
        Choice {
            name: "repeated",
            about: "They only repeat the picture of the last frame that is not listed. The times they state are right, and where the frames around them do not go together, they stay as they are.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Damaged, Self::Repeated];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Damaged => Some(0),
            Self::Repeated => Some(1),
            _ => None,
        }
    }
}

impl Choose for StackDirection {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "across",
            about: "From left to right.",
        },
        Choice {
            name: "down",
            about: "From top to bottom.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Across, Self::Down];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Across => Some(0),
            Self::Down => Some(1),
            _ => None,
        }
    }
}

impl Choose for TdeintAgreement {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "never",
            about: "One of them is enough. This keeps the most details.",
        },
        Choice {
            name: "direction",
            about: "Only if the picture stands still with either the fields before or those after, but not across.",
        },
        Choice {
            name: "always",
            about: "Always. This makes the fewest mistakes.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Never, Self::Direction, Self::Always];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Never => Some(0),
            Self::Direction => Some(1),
            Self::Always => Some(2),
            _ => None,
        }
    }
}

impl Choose for TdeintContrast {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "compensated",
            about: "The largest difference from the samples around it, for the distance that they really have. Rows of a field are twice as far apart as columns, for example.",
        },
        Choice {
            name: "largest",
            about: "The largest difference from the samples around it.",
        },
        Choice {
            name: "range",
            about: "The difference between the darkest and the brightest of all of them.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Compensated, Self::Largest, Self::Range];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Compensated => Some(0),
            Self::Largest => Some(1),
            Self::Range => Some(2),
            _ => None,
        }
    }
}

impl Choose for TdeintNeighbours {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "four",
            about: "Above, below, left and right.",
        },
        Choice {
            name: "eight",
            about: "Also those diagonally beside it.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Four, Self::Eight];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Four => Some(0),
            Self::Eight => Some(1),
            _ => None,
        }
    }
}

impl Choose for TemporalRepairMode {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "largest_change",
            about: "Near the sample of the original: no farther away than any of the nine around it changes from the frame before, or to the one after. Brings back the least, and only what stands quite still, such as after deinterlacing.",
        },
        Choice {
            name: "smaller_change",
            about: "The same, but the frame before and the one after are looked at apart, and the smaller change counts. So it also brings back what stands still only before or only after.",
        },
        Choice {
            name: "area_range",
            about: "The range of the sample of the original in the three frames, wider where those around it change more.",
        },
        Choice {
            name: "range",
            about: "The range of the sample of the original in the three frames.",
        },
        Choice {
            name: "near",
            about: "A narrower range. Where the sample of the original is the darkest or the brightest of the three frames, it comes back as it is, with its noise. Brings back the most.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::LargestChange,
        Self::SmallerChange,
        Self::AreaRange,
        Self::Range,
        Self::Near,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::LargestChange => Some(0),
            Self::SmallerChange => Some(1),
            Self::AreaRange => Some(2),
            Self::Range => Some(3),
            Self::Near => Some(4),
            _ => None,
        }
    }
}

impl Choose for TransferFunction {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "unspecified",
            about: "Not known.",
        },
        Choice {
            name: "bt709",
            about: "BT.709.",
        },
        Choice {
            name: "gamma22",
            about: "A plain power of 2.2, BT.470 System M.",
        },
        Choice {
            name: "gamma28",
            about: "A plain power of 2.8, BT.470 System B/G.",
        },
        Choice {
            name: "smpte170_m",
            about: "SMPTE 170M, the same curve as BT.709.",
        },
        Choice {
            name: "smpte240_m",
            about: "SMPTE 240M.",
        },
        Choice {
            name: "linear",
            about: "Values proportional to light.",
        },
        Choice {
            name: "log100",
            about: "Logarithmic, 100:1.",
        },
        Choice {
            name: "log316",
            about: "Logarithmic, 100 times the square root of 10 to 1.",
        },
        Choice {
            name: "iec61966_2_4",
            about: "IEC 61966-2-4, xvYCC.",
        },
        Choice {
            name: "bt1361",
            about: "BT.1361 extended gamut.",
        },
        Choice {
            name: "srgb",
            about: "IEC 61966-2-1, sRGB.",
        },
        Choice {
            name: "bt2020_ten_bit",
            about: "BT.2020 for 10-bit video, the same curve as BT.709.",
        },
        Choice {
            name: "bt2020_twelve_bit",
            about: "BT.2020 for 12-bit video, the same curve as BT.709.",
        },
        Choice {
            name: "pq",
            about: "SMPTE ST 2084, the PQ curve of HDR10.",
        },
        Choice {
            name: "smpte_st428",
            about: "SMPTE ST 428-1.",
        },
        Choice {
            name: "hlg",
            about: "ARIB STD-B67, hybrid log-gamma.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::Unspecified,
        Self::Bt709,
        Self::Gamma22,
        Self::Gamma28,
        Self::Smpte170M,
        Self::Smpte240M,
        Self::Linear,
        Self::Log100,
        Self::Log316,
        Self::Iec61966_2_4,
        Self::Bt1361,
        Self::Srgb,
        Self::Bt2020TenBit,
        Self::Bt2020TwelveBit,
        Self::Pq,
        Self::SmpteSt428,
        Self::Hlg,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Unspecified => Some(0),
            Self::Bt709 => Some(1),
            Self::Gamma22 => Some(2),
            Self::Gamma28 => Some(3),
            Self::Smpte170M => Some(4),
            Self::Smpte240M => Some(5),
            Self::Linear => Some(6),
            Self::Log100 => Some(7),
            Self::Log316 => Some(8),
            Self::Iec61966_2_4 => Some(9),
            Self::Bt1361 => Some(10),
            Self::Srgb => Some(11),
            Self::Bt2020TenBit => Some(12),
            Self::Bt2020TwelveBit => Some(13),
            Self::Pq => Some(14),
            Self::SmpteSt428 => Some(15),
            Self::Hlg => Some(16),
            _ => None,
        }
    }
}

impl Choose for Turn {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "flip_across",
            about: "Left and right change places.",
        },
        Choice {
            name: "flip_down",
            about: "Top and bottom change places.",
        },
        Choice {
            name: "right",
            about: "By a quarter, clockwise.",
        },
        Choice {
            name: "left",
            about: "By a quarter, anticlockwise.",
        },
        Choice {
            name: "half",
            about: "Upside down, by turning.",
        },
        Choice {
            name: "transpose",
            about: "Rows become columns. The top left corner stays.",
        },
    ];
    const VALUES: &'static [Self] = &[
        Self::FlipAcross,
        Self::FlipDown,
        Self::Right,
        Self::Left,
        Self::Half,
        Self::Transpose,
    ];

    fn place(&self) -> Option<usize> {
        match self {
            Self::FlipAcross => Some(0),
            Self::FlipDown => Some(1),
            Self::Right => Some(2),
            Self::Left => Some(3),
            Self::Half => Some(4),
            Self::Transpose => Some(5),
            _ => None,
        }
    }
}

impl Choose for WarpBlur {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "wide",
            about: "Six samples to each side: type 0 of the original.",
        },
        Choice {
            name: "narrow",
            about: "Two samples to each side: type 1 of the original. It takes more passes, and looks better.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::Wide, Self::Narrow];

    fn place(&self) -> Option<usize> {
        match self {
            Self::Wide => Some(0),
            Self::Narrow => Some(1),
            _ => None,
        }
    }
}

impl Choose for WarpChroma {
    const CHOICES: &'static [Choice] = &[
        Choice {
            name: "luma_edges",
            about: "Those of luma.",
        },
        Choice {
            name: "own_edges",
            about: "Each its own, blurred half as often, rounded up.",
        },
    ];
    const VALUES: &'static [Self] = &[Self::LumaEdges, Self::OwnEdges];

    fn place(&self) -> Option<usize> {
        match self {
            Self::LumaEdges => Some(0),
            Self::OwnEdges => Some(1),
            _ => None,
        }
    }
}
