//! The trait that adds the filters to clips.

use std::ops::Range;

use revontulet_api::Clip;
use revontulet_api::ColourDescription;
use revontulet_api::FieldOrder;
use revontulet_api::Result;
use revontulet_motion::Motion;

use crate::BasedAaSettings;
use crate::BlendedSource;
use crate::ColourNoiseSettings;
use crate::ColoursOverTimeSettings;
use crate::CombMaskSettings;
use crate::CombedFramesSettings;
use crate::DarkenLinesSettings;
use crate::DeblendSettings;
use crate::DeblockQedSettings;
use crate::DehaloAlphaSettings;
use crate::DeringSettings;
use crate::DetailMaskSettings;
use crate::EdgeCleanerSettings;
use crate::EdgeLinesSettings;
use crate::FadeStrength;
use crate::FieldLeftoversSettings;
use crate::FineDehalo2Settings;
use crate::FineDehaloSettings;
use crate::FineSharpSettings;
use crate::GoodResizeSettings;
use crate::GuidedFilterSettings;
use crate::LinearLightSettings;
use crate::OverlaySettings;
use crate::QtgmcSettings;
use crate::RemoveBandingSettings;
use crate::RepairDeinterlacedSettings;
use crate::ReplaceRepeatedSettings;
use crate::RingingMaskSettings;
use crate::SootheSettings;
use crate::TextureMaskSettings;
use crate::VineDehaloSettings;
use crate::VinverseSettings;
use crate::YahrSettings;
use crate::along_motion;
use crate::based_aa;
use crate::colour_noise;
use crate::colours_over_time;
use crate::comb_mask;
use crate::combed_frames;
use crate::contrasharpen;
use crate::crossfade;
use crate::darken_lines;
use crate::deblend;
use crate::deblock_qed;
use crate::dehalo;
use crate::edge_lines;
use crate::fades;
use crate::field_leftovers;
use crate::fine_sharp;
use crate::guided_filter;
use crate::linear_light;
use crate::masks;
use crate::missing_frames;
use crate::overlay;
use crate::qtgmc;
use crate::remove_banding;
use crate::scene_starts;
use crate::sealed::Sealed;
use crate::soothe;
use crate::vinverse;

/// Adds filters that are put together from others to [`Clip`].
pub trait ScriptsExt: Sealed + Sized {
    /// Removes halos around edges, the bright lines that too much sharpening leaves. It works
    /// on the brightness only, and on everything: detail suffers. See
    /// [`fine_dehalo`](Self::fine_dehalo).
    ///
    /// # Errors
    /// If the clip is RGB or a setting is out of range. When rendering, if a frame is
    /// interlaced.
    fn dehalo_alpha(self, settings: &DehaloAlphaSettings) -> Result<Clip>;

    /// The same, but only next to strong edges, such as the lines of animation.
    ///
    /// # Errors
    /// The same as for [`dehalo_alpha`](Self::dehalo_alpha).
    fn fine_dehalo(self, settings: &FineDehaloSettings) -> Result<Clip>;

    /// Smooths next to edges, where strong compression and some scalers leave ringing. Edges stay
    /// as they are. It works on the brightness only. Known as HQDering.
    ///
    /// # Errors
    /// The same as for [`dehalo_alpha`](Self::dehalo_alpha), and if `smoothed` has another size,
    /// length or format.
    fn dering(self, settings: &DeringSettings) -> Result<Clip>;

    /// Makes the noise next to edges thinner by moving samples towards the edge. It works on the
    /// brightness only.
    ///
    /// # Errors
    /// The same as for [`dehalo_alpha`](Self::dehalo_alpha).
    fn edge_cleaner(self, settings: &EdgeCleanerSettings) -> Result<Clip>;

    /// "Yet another halo remover": takes away what is left of halos when edges are moved closer
    /// together. For thin halos, and it hardly harms lines. It works on the brightness only.
    ///
    /// # Errors
    /// The same as for [`dehalo_alpha`](Self::dehalo_alpha).
    fn yahr(self, settings: &YahrSettings) -> Result<Clip>;

    /// Smooths jagged edges, such as lines of animation that were drawn or enlarged badly. It
    /// enlarges the picture, makes each field new from the other one along edges, and shrinks it
    /// again. Only strong edges change, and only the brightness. Slow.
    ///
    /// # Errors
    /// The same as for [`dehalo_alpha`](Self::dehalo_alpha), and if `directions` has a `fallback`.
    /// With an `enlargement` of 1 also if the width or height is odd. With [`Doubler::ArtCnn`] and a larger one also as for
    /// [`artcnn`](revontulet_networks::NetworksExt::artcnn), such as for clips that are not in
    /// floats.
    ///
    /// [`Doubler::ArtCnn`]: crate::Doubler::ArtCnn
    fn based_aa(self, settings: &BasedAaSettings) -> Result<Clip>;

    /// Turns the fields of interlaced video into full frames, one for each field, and removes the
    /// shimmer that is left by simpler ways. It fills in the missing rows with nnedi3, takes the
    /// mean with other frames along the motion, and sharpens the result again.
    ///
    /// Slow, and the best deinterlacer here for most video. It takes some noise away too. For as
    /// many frames as there were, take every second one with `select_every`.
    ///
    /// `order` says which field comes first, whatever the frames state.
    ///
    /// # Errors
    /// If `order` is neither `TopFirst` nor `BottomFirst`, the clip is RGB, its height does not
    /// fit two fields, or a setting is out of range.
    fn qtgmc(self, order: FieldOrder, settings: &QtgmcSettings) -> Result<Clip>;

    /// Repairs video that was deinterlaced badly, with a frame for each field. Every frame is
    /// taken to show one field, the first one that of `order`, and the next one the other. The
    /// rows of the other field are filled in anew where the frame differs from the next one, and
    /// then the steps are those of [`qtgmc`](Self::qtgmc). There are as many frames as before.
    ///
    /// With the wrong `order` it throws away the good rows. Try both.
    ///
    /// # Errors
    /// The same as for [`qtgmc`](Self::qtgmc), or if the noise has other `rows` than by default.
    fn repair_deinterlaced(
        self,
        order: FieldOrder,
        settings: &RepairDeinterlacedSettings,
    ) -> Result<Clip>;

    /// Removes shimmer from full frames: thin horizontal lines and edges that flicker, as bad
    /// deinterlacing or shrinking leaves them. The steps are those of [`qtgmc`](Self::qtgmc)
    /// without filling in rows, so `interpolation` does nothing.
    ///
    /// # Errors
    /// If the clip is RGB, a setting is out of range, or the settings name rows that are not there:
    /// with `lossless`, or other `rows` of the noise than by default. When rendering, if a frame is
    /// interlaced.
    fn remove_shimmer(self, settings: &QtgmcSettings) -> Result<Clip>;

    /// Fades into `next` over the last `frames` frames of this clip and the first of `next`,
    /// which then play at the same time. 0 plays one after the other.
    ///
    /// # Errors
    /// If a clip has fewer frames than that, or they differ in size or format.
    fn crossfade(self, next: Clip, frames: usize) -> Result<Clip>;

    /// Lays `over` on this clip, such as a logo. For other ways to mix the two, make `over` with
    /// `calculate` first.
    ///
    /// # Errors
    /// If `over` has another format or length, the mask another size or length, a position cuts
    /// through samples of U and V, a size does, or the opacity is out of range. When rendering, if
    /// a frame of `over` or its mask is interlaced and would have to be moved by an odd number of
    /// rows, or scaled down for U and V in 4:2:0.
    fn overlay(self, over: Clip, settings: &OverlaySettings) -> Result<Clip>;

    /// Makes single rows and columns brighter or darker, as those at the edges of a picture are
    /// often wrong. U and V can be corrected too, which makes them more or less colourful. Whole
    /// numbers are taken for full range in RGB and for limited range otherwise.
    ///
    /// # Errors
    /// If a line does not exist, is there twice, has a number out of range or is for no plane of the
    /// clip.
    fn fix_edge_lines(self, settings: &EdgeLinesSettings) -> Result<Clip>;

    /// White on subtitles that are part of the picture, from a clip without them. They have to
    /// be nearly white with a nearly black border, or the other way round. With it, `merge` takes
    /// only these places from the other clip. It grows by `growth` samples in the end, at most
    /// 64, and by default by one for each 200 columns. Whole numbers are taken for limited range.
    ///
    /// # Errors
    /// If a clip is RGB, both differ in size, length or sample format, or `growth` is too large.
    /// When rendering, if a frame is interlaced.
    fn subtitle_mask(self, clean: Clip, growth: Option<usize>) -> Result<Clip>;

    /// The same for subtitles of any colour, also while they fade. It finds edges that are
    /// stronger than those in `clean` by `least` steps of 8-bit video, where 20 is a good start.
    /// Then it grows by `growth` samples, at most 64. 8 is usual. It finds more wrong places too.
    ///
    /// # Errors
    /// The same as for [`subtitle_mask`](Self::subtitle_mask), or if `least` is not above 0
    /// and at most 255.
    fn fading_subtitle_mask(self, clean: Clip, least: f32, growth: usize) -> Result<Clip>;

    /// White on what was not enlarged with the rest of the picture, such as credits. `enlarged`
    /// is this clip after `descale`, enlarged again the same way. The mask has the size of the
    /// descaled clip, `width` and `height`. `threshold` says from which difference on, in steps of
    /// 8-bit video, where 13 is usual.
    ///
    /// # Errors
    /// If a clip is RGB, both differ in size, length or sample format, or a number is out of
    /// range. When rendering, if a frame is interlaced and its height would change.
    fn descale_mask(
        self,
        enlarged: Clip,
        width: usize,
        height: usize,
        threshold: f32,
    ) -> Result<Clip>;

    /// Edges, found in dark scenes too, as those are made brighter with `retinex` first. `blur`
    /// is that of [`EdgeMaskSettings`](revontulet_edges::EdgeMaskSettings), and 1 is usual.
    ///
    /// # Errors
    /// If the clip is RGB or `blur` is out of range. When rendering, if a frame of whole numbers
    /// does not state its colour range, or is interlaced.
    fn dark_edge_mask(self, blur: f32) -> Result<Clip>;

    /// A grey picture that is white in a rectangle and black elsewhere, to filter a part of the
    /// picture only. Around the rectangle it gets darker over `softness` samples, from 0 to 1000, so
    /// no line shows there.
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::Result;
    /// use revontulet_filters::FiltersExt;
    /// use revontulet_scripts::ScriptsExt;
    ///
    /// fn left_half_only(clip: Clip, filtered: Clip) -> Result<Clip> {
    ///     let (columns, rows) = (clip.info().width / 2, clip.info().height);
    ///     let mask = clip.clone().area_mask(0..columns, 0..rows, 8.0)?;
    ///     clip.merge(filtered, mask)
    /// }
    /// ```
    ///
    /// # Errors
    /// If the rectangle is empty or goes past the picture, or `softness` is out of range.
    fn area_mask(self, columns: Range<usize>, rows: Range<usize>, softness: f32) -> Result<Clip>;

    /// Smooths noise and banding but keeps edges, in every plane. Unlike a bilateral filter, it
    /// does not turn soft edges into steps. A guide lends its edges to the result.
    ///
    /// # Errors
    /// If a setting is out of range, or the guide has another layout, size or length. When
    /// rendering, if a frame is interlaced.
    fn guided_filter(self, settings: &GuidedFilterSettings) -> Result<Clip>;

    /// Turns the steps of badly stored gradients into gradients, where
    /// [`deband`](revontulet_grain::GrainExt::deband) alone is not enough, and leaves lines alone.
    /// 8 bits cannot hold what it makes: `convert` the clip to 16 bits or floats first.
    ///
    /// # Errors
    /// If a setting is out of range. When rendering, if a frame is interlaced.
    fn remove_banding(self, settings: &RemoveBandingSettings) -> Result<Clip>;

    /// White where there is texture or an edge, and black where it is flat, in grey. For keeping
    /// detail while noise is removed: `merge` the clip before that over the result with this mask.
    ///
    /// The defaults also find the steps of banding in 8-bit video, and would bring them back. Before
    /// [`remove_banding`](Self::remove_banding), use [`DetailEdges::Prewitt`](crate::DetailEdges::Prewitt) or an `edge_strength`
    /// above 15, or [`line_mask`](Self::line_mask).
    ///
    /// # Errors
    /// If the clip is RGB or a setting is out of range. When rendering, if a frame is interlaced.
    fn detail_mask(self, settings: &DetailMaskSettings) -> Result<Clip>;

    /// White on lines and next to them, but not on faint texture, in grey. `threshold`
    /// goes from 0 to 255, and 3.825 is usual. Lines have to be about 8 times as high, in steps of
    /// 8-bit video. Above 31.5, only black beside white is found.
    ///
    /// # Errors
    /// The same as for [`detail_mask`](Self::detail_mask).
    fn line_mask(self, threshold: f32) -> Result<Clip>;

    /// White next to strong edges, where ringing and halos are, and black between edges that are
    /// close together, in grey. The edges themselves are grey by default, and darker the larger the
    /// radius is. `merge` a smoothed clip over the original with it.
    ///
    /// # Errors
    /// The same as for [`detail_mask`](Self::detail_mask).
    fn ringing_mask(self, settings: &RingingMaskSettings) -> Result<Clip>;

    /// White where samples near each other differ a little, as in faint texture and grain, and black
    /// where it is flat or there are clear edges, in grey. For keeping texture while noise is
    /// removed. The mask is soft, so next to texture an edge is grey too. Smooth but steep gradients
    /// count as texture, and by default so do steps of banding from 2 on in part.
    ///
    /// # Errors
    /// The same as for [`detail_mask`](Self::detail_mask).
    fn texture_mask(self, settings: &TextureMaskSettings) -> Result<Clip>;

    /// Finds bright text such as credits, by edges brighter than `threshold`, in grey. For keeping
    /// the text of the original while the picture behind it is changed. `threshold` goes
    /// from 0 to 255 in steps of 8-bit video. 213 is usual in limited range, and 229.5 in full range and floats.
    /// The mask is as bright as the text where that stands out clearly, and reaches about 6 samples
    /// further. In letters with wide strokes the middle can stay black, and strokes of a single
    /// sample are not found.
    ///
    /// # Errors
    /// The same as for [`detail_mask`](Self::detail_mask).
    fn bright_text_mask(self, threshold: f32) -> Result<Clip>;

    /// Frames that are white in every plane where a scene begins, and black in every plane
    /// elsewhere, for `merge` and formulas: `SCDetect`. A scene begins where the brightness differs
    /// from the frame before by more than `threshold` on average, in steps of 8-bit video from 0 to
    /// 255. 25.5 is usual. The first frame is black.
    ///
    /// Flashes and fast movement can count too.
    /// [`MotionMaskKind::OtherScene`](revontulet_motion::MotionMaskKind::OtherScene) follows what moves.
    ///
    /// # Errors
    /// If the clip is RGB or the threshold is out of range.
    fn scene_starts(self, threshold: f32) -> Result<Clip>;

    /// Frames that are white in every plane where the rows belong to two moments and something
    /// moved between them, and black in every plane elsewhere. For video in which only some frames
    /// need deinterlacing. Only the brightness counts. Fine horizontal lines can pass for combs.
    /// What the frames state about their fields does not matter here.
    ///
    /// The deinterlacer in the example needs to know which field comes first. Where only some frames
    /// are combed that is often stated wrongly or not at all, so this says it for all of them.
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::FieldOrder;
    /// use revontulet_api::Result;
    /// use revontulet_fields::BwdifSettings;
    /// use revontulet_fields::FieldsExt;
    /// use revontulet_filters::FiltersExt;
    /// use revontulet_filters::Formula;
    /// use revontulet_filters::PlaneFormulas;
    /// use revontulet_scripts::CombedFramesSettings;
    /// use revontulet_scripts::ScriptsExt;
    ///
    /// /// Deinterlaces the frames that need it. The upper field has to be the first one.
    /// fn without_combs(clip: Clip) -> Result<Clip> {
    ///     let clip = clip.set_field_order(FieldOrder::TopFirst);
    ///     let mut settings = BwdifSettings::default();
    ///     settings.both_fields = false;
    ///     let whole = clip.clone().bwdif(&settings)?;
    ///     let brightness = clip.clone().plane(0)?;
    ///     let combed = brightness.combed_frames(&CombedFramesSettings::default())?;
    ///     let combed = combed.set_field_order(FieldOrder::Progressive);
    ///     let choice = combed.crop(0..1, 0..1)?;
    ///     let choice = choice.calculate([], &PlaneFormulas::all(Formula::clip(0) / 255.0))?;
    ///     let made = clip.pick_by([whole], choice)?;
    ///     Ok(made.set_field_order(FieldOrder::Progressive))
    /// }
    /// ```
    ///
    /// # Errors
    /// If the clip is RGB or a setting is out of its range.
    fn combed_frames(self, settings: &CombedFramesSettings) -> Result<Clip>;

    /// White where the rows belong to two moments, and black elsewhere, in each plane on its own.
    /// With it, [`merge`](revontulet_filters::FiltersExt::merge) can take only the combed parts from
    /// a deinterlaced clip. Fine horizontal lines can pass for combs. What the frames state about
    /// their fields does not matter here, and is kept.
    ///
    /// # Errors
    /// If a setting is out of its range.
    fn comb_mask(self, settings: &CombMaskSettings) -> Result<Clip>;

    /// Removes noise from the colours alone, as old tapes and cameras have it: each colour becomes
    /// the mean of the ones like it at up to 24 places around it. The brightness of YUV stays, and
    /// helps to tell what is alike. RGB is changed in all three planes.
    ///
    /// Deinterlace first, as video from tapes often needs. The default threshold is for very weak noise.
    ///
    /// # Errors
    /// If the clip has no colours, the guide does not fit the clip, or a setting is out of its range.
    /// When rendering, if a frame is interlaced.
    fn remove_colour_noise(self, settings: &ColourNoiseSettings) -> Result<Clip>;

    /// Removes noise from the colours alone by mixing in those of the frames before and after, where
    /// they and the brightness are alike. The brightness stays.
    ///
    /// Where the picture stands still, the defaults take away about half of the noise of up to 6 steps
    /// of 8-bit video. Of 15 steps they leave most, unless a guide shows cleaner colours. Weak colours
    /// that move fade and leave traces: a small thing 15 steps from what is around it can lose half
    /// of that.
    ///
    /// # Errors
    /// If the clip is grey or RGB, the guide does not fit the clip, or a setting is out of its range.
    /// When rendering, if a frame of the guide, or of the clip without one, is interlaced and its colours
    /// have fewer rows than the brightness.
    fn smooth_colours_over_time(self, settings: &ColoursOverTimeSettings) -> Result<Clip>;

    /// Makes frames anew that only repeat the one before, from those around them, with everything
    /// moved to where it is at that time. A clip that stutters runs smoothly then. Repetitions
    /// stay at the end of the clip, where there are too many in a row, and where the search for
    /// motion finds that another scene follows. Frames keep their times. The search is a part of this.
    ///
    /// Animation often shows each drawing for two or three frames on purpose. This would replace
    /// those too.
    ///
    /// # Errors
    /// If the clip is RGB or a setting is out of range. When rendering, if a frame that is looked
    /// at for motion is interlaced.
    fn replace_repeated(self, settings: &ReplaceRepeatedSettings) -> Result<Clip>;

    /// Makes the frames that are missing after one of every `cycle` was removed by mistake, from
    /// those around them. The frame rate grows by as much. The first one goes before frame
    /// `offset` of the clip, counted from 0, and the others before every `cycle - 1`th after it.
    /// With 0 there is none before the first frame. The search for motion is a part of this.
    ///
    /// # Errors
    /// If the clip is RGB or has no constant frame rate, `cycle` is not from 2 to 1000, or `offset`
    /// is not below `cycle - 1`.
    /// When rendering, if frames are interlaced.
    fn undo_decimation(self, cycle: usize, offset: usize) -> Result<Clip>;

    /// Uses a filter that looks at frames in a row, such as a noise filter, along the motion of
    /// the picture. For each frame, `filter` gets the frames around it with everything moved to
    /// where it is in this one, and only the one in the middle is kept. Most filters
    /// without an own search for motion remove more noise like this, and blur less.
    ///
    /// `filter` gets a clip with `2 * frames + 1` frames for each one. All its steps
    /// together may look at `frames` frames before and after each. Nothing refuses a filter that
    /// looks at more, but it would mix in other moments: `temporal_median(1)` used twice needs 2.
    ///
    /// At the ends of the clip and next to another scene, copies of the frame itself stand in for
    /// those that are missing. Filters that compare or average frames remove less noise there.
    ///
    /// Only samples are taken from what `filter` makes. Whatever it states about them, such as
    /// other colours, is lost, so convert before or after this instead.
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::Result;
    /// use revontulet_motion::MotionExt;
    /// use revontulet_motion::MotionSearchSettings;
    /// use revontulet_scripts::ScriptsExt;
    /// use revontulet_smooth::FluxSmoothSettings;
    /// use revontulet_smooth::SmoothExt;
    ///
    /// fn cleaned(clip: Clip) -> Result<Clip> {
    ///     let motion = clip.clone().find_motion(&MotionSearchSettings::default())?;
    ///     clip.filter_along_motion(&motion, 1, |row| row.flux_smooth(&FluxSmoothSettings::default()))
    /// }
    /// ```
    ///
    /// # Errors
    /// If `frames` is 0 or more than `motion` is known for, or `motion` is of a clip with another
    /// size or length. If `filter` fails, or changes the format, the size or the number of frames.
    /// When rendering, if a frame is interlaced and `filter` looks at those around it.
    fn filter_along_motion(
        self,
        motion: &Motion,
        frames: usize,
        filter: impl FnOnce(Clip) -> Result<Clip>,
    ) -> Result<Clip>;

    /// Sharpens what a noise filter has made soft: give the filtered clip here, and the one before
    /// it as `original`. Nothing changes by more than the filter changed the samples around it, so
    /// noise does not come back. `radius` is how far the sharpening looks, from 1 to 3. 1 is
    /// usual. Only the brightness changes, or all of RGB. Samples are taken as they are, even if the
    /// clips state different colours.
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::Result;
    /// use revontulet_scripts::ScriptsExt;
    /// use revontulet_smooth::FluxSmoothSettings;
    /// use revontulet_smooth::SmoothExt;
    ///
    /// fn cleaned(clip: Clip) -> Result<Clip> {
    ///     clip.clone().flux_smooth(&FluxSmoothSettings::default())?.contrasharpen(clip, 1)
    /// }
    /// ```
    ///
    /// # Errors
    /// If `radius` is something else, or the clips differ in format, size or length.
    /// When rendering, if a frame is interlaced.
    fn contrasharpen(self, original: Clip, radius: usize) -> Result<Clip>;

    /// The same for a clip that lost its halos, with the clip before that as `original`. Samples
    /// stay between both clips. `sharpness` is from 0 to 10, and 1.4 is usual.
    ///
    /// # Errors
    /// If `sharpness` is something else, or the clips differ in format, size or length.
    /// When rendering, if a frame of this clip is interlaced.
    fn contrasharpen_dehaloed(self, original: Clip, sharpness: f32) -> Result<Clip>;

    /// Takes blended frames apart, for video in which 2 of 5 frames stay blends of two pictures after
    /// matching its fields, as in some conversions between TV standards. Use it on the clip with
    /// matched fields, and remove one of 5 frames after it.
    ///
    /// The first sample of `combed` is white for blended frames and 0 for others. Where a blended frame
    /// is followed by another, the picture that both share is calculated from them and the frames
    /// around. Where a clean frame follows, that is shown. All others stay.
    ///
    /// `combed_frames` finds the blends whose two fields differ, as those have combs. Where both fields
    /// are blended alike, it finds none, and `combed` has to come from elsewhere.
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::Result;
    /// use revontulet_fields::DecimateSettings;
    /// use revontulet_fields::FieldMatchSettings;
    /// use revontulet_fields::FieldsExt;
    /// use revontulet_scripts::BlendedSource;
    /// use revontulet_scripts::CombedFramesSettings;
    /// use revontulet_scripts::DeblendSettings;
    /// use revontulet_scripts::ScriptsExt;
    ///
    /// fn restored(clip: Clip) -> Result<Clip> {
    ///     let matched = clip.clone().match_fields(&FieldMatchSettings::default())?;
    ///     let combed = matched.clone().combed_frames(&CombedFramesSettings::default())?;
    ///     let source = BlendedSource::Frames(clip);
    ///     let clean = matched.deblend(source, combed, &DeblendSettings::default())?;
    ///     clean.decimate(&DecimateSettings::default())
    /// }
    /// ```
    ///
    /// # Errors
    /// If a clip has another length, `source` another size or format, or a setting is out of its range.
    /// When rendering, if a frame is interlaced and `vinverse` is not `None`.
    fn deblend(
        self,
        source: BlendedSource,
        combed: Clip,
        settings: &DeblendSettings,
    ) -> Result<Clip>;

    /// Removes the edges between blocks of 8x8 samples, as MPEG-2 and other old video has them, and
    /// carries that on softly inside the blocks. Detail there stays, other than with a strong
    /// `deblock`. Crop only by multiples of 8 before this, or 16 where U and V have half the size.
    ///
    /// # Errors
    /// If a setting is out of its range, or `borders` or `insides` leave U and V out. When rendering,
    /// if a frame is interlaced: separate its fields first.
    fn deblock_qed(self, settings: &DeblockQedSettings) -> Result<Clip>;

    /// Repairs fades to or from one colour that were made after telecine, so that every second row of
    /// a frame is brighter. Use it after putting the frames together again, and only on the frames
    /// of a fade: it can damage others. `colour` is a number from 0 to 255 for each plane, whatever
    /// the format. Black is `[16.0, 128.0, 128.0]` for whole numbers in limited range,
    /// `[0.0, 128.0, 128.0]` for those in full range and for floats, and `[0.0; 3]` for RGB.
    ///
    /// The steps from frame to frame stay uneven. Close to the end of a fade, where little is left of
    /// the picture, some combing can stay, most of all in 8 bits, and noise can become bright dots.
    /// [`FadeStrength::Nearer`] avoids the dots.
    ///
    /// What the frames state about their fields does not matter here, and is kept.
    ///
    /// # Errors
    /// If a part of `colour` is not from 0 to 255.
    fn even_out_fades(self, colour: [f32; 3], strength: FadeStrength) -> Result<Clip>;

    /// Removes combs that compression made: where video was telecined before it was compressed, as on
    /// many DVDs, coarse steps of one field show in the other, even after the frames are put
    /// together again. Each field is held to what the other one shows. Known as mpeg2stinx. It takes
    /// a while, as it runs `nnedi3` twice.
    ///
    /// # Errors
    /// If a setting is out of its range, or the height is odd, or no multiple of 4 in 4:2:0. When
    /// rendering, if a frame is interlaced: undo the telecine first.
    fn remove_field_leftovers(self, settings: &FieldLeftoversSettings) -> Result<Clip>;

    /// Removes what is left of combing after deinterlacing or putting frames together again, and
    /// brings back some of the detail that this costs. All of the picture gets softer from row to row,
    /// so use it only where there is combing.
    ///
    /// # Errors
    /// If a setting is out of its range. When rendering, if a frame is interlaced.
    fn vinverse(self, settings: &VinverseSettings) -> Result<Clip>;

    /// Sharpens fine detail more than strong edges, and then takes back a part, so that halos stay
    /// weaker. Hard edges still get some. For clean pictures: noise gets sharper too. Only the brightness changes, or all of RGB.
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::Result;
    /// use revontulet_scripts::FineSharpSettings;
    /// use revontulet_scripts::ScriptsExt;
    /// use revontulet_scripts::SootheSettings;
    ///
    /// fn sharper(clip: Clip) -> Result<Clip> {
    ///     let sharp = clip.clone().fine_sharp(&FineSharpSettings::default())?;
    ///     sharp.soothe(clip, &SootheSettings::default())
    /// }
    /// ```
    ///
    /// # Errors
    /// If a setting is out of its range. When rendering, if a frame is interlaced.
    fn fine_sharp(self, settings: &FineSharpSettings) -> Result<Clip>;

    /// Makes a sharpened clip calmer, with the clip before that as `original`: where the frames before
    /// and after did not get sharper in the same way, some of the sharpening is taken back. Only the
    /// brightness changes, or all of RGB.
    ///
    /// # Errors
    /// If a setting is out of its range, or the clips differ in format, size or length. When
    /// rendering, if a frame is interlaced and `in_space` is above 0.
    fn soothe(self, original: Clip, settings: &SootheSettings) -> Result<Clip>;

    /// Makes thin dark lines darker, and thinner if you like. For drawings. Only the brightness changes.
    ///
    /// # Errors
    /// If a setting is out of its range, or the clip is in RGB. When rendering, if a frame is
    /// interlaced.
    fn darken_lines(self, settings: &DarkenLinesSettings) -> Result<Clip>;

    /// Uses a filter on values that are proportional to light, as floats, and stores the result as
    /// before. Resizing like this keeps the brightness of fine detail. `filter` gets RGB for a clip
    /// in 4:4:4.
    ///
    /// `colour` is how to store the result: always the transfer function, the range too if samples
    /// are whole numbers, and the matrix for 4:4:4. How the clip itself is stored comes from its
    /// frames.
    ///
    /// ```
    /// use revontulet_api::Clip;
    /// use revontulet_api::ColourDescription;
    /// use revontulet_api::ColourRange;
    /// use revontulet_api::Result;
    /// use revontulet_api::TransferFunction;
    /// use revontulet_filters::FiltersExt;
    /// use revontulet_filters::ResizeKernel;
    /// use revontulet_scripts::LinearLightSettings;
    /// use revontulet_scripts::ScriptsExt;
    ///
    /// fn halved(grey: Clip) -> Result<Clip> {
    ///     let mut colour = ColourDescription::default();
    ///     colour.transfer = TransferFunction::Bt709;
    ///     colour.range = ColourRange::Limited;
    ///     let (width, height) = (grey.info().width / 2, grey.info().height / 2);
    ///     let settings = LinearLightSettings::default();
    ///     grey.in_linear_light(colour, &settings, |light| {
    ///         light.resize(width, height, ResizeKernel::Spline36)
    ///     })
    /// }
    /// ```
    ///
    /// # Errors
    /// If the clip is in 4:2:0 or 4:2:2, `colour` leaves out something, a setting is out of range,
    /// or `filter` fails. When rendering, if frames do not state their transfer function, range or
    /// matrix, or are in HDR.
    fn in_linear_light(
        self,
        colour: ColourDescription,
        settings: &LinearLightSettings,
        filter: impl FnOnce(Clip) -> Result<Clip>,
    ) -> Result<Clip>;

    /// Resizes with methods that suit each part: `nnedi3` for each side that gets longer, then a
    /// soft kernel along bent light for the brightness, or all of RGB, and Spline36 for the
    /// colours. Brightness below black and above white is cut off.
    ///
    /// With the network ArtCNN in place of `nnedi3`, both sides are doubled if one gets longer.
    ///
    /// # Errors
    /// If the size cannot be made, or the settings have no transfer function, or no range for whole
    /// numbers. If a side has to grow with ArtCNN, also if the clip is RGB, if `transfer` is linear,
    /// if the weights are not those of such a network, or if the doubled frames are too large.
    ///
    /// When rendering, if frames do not state their transfer function or range, are in HDR, or are
    /// interlaced and rows would be mixed.
    fn good_resize(
        self,
        width: usize,
        height: usize,
        settings: &GoodResizeSettings,
    ) -> Result<Clip>;

    /// Removes the second ring of halos, which is dark around dark lines and bright around bright
    /// ones, a few samples from the line. For the first ring, use
    /// [`fine_dehalo`](Self::fine_dehalo) or another halo remover. Only the brightness changes.
    ///
    /// It takes such a ring for granted: beside clean lines it draws a faint one the other way.
    ///
    /// # Errors
    /// If a setting is out of range, or the clip is in RGB. When rendering, if a frame is
    /// interlaced.
    fn fine_dehalo2(self, settings: &FineDehalo2Settings) -> Result<Clip>;

    /// Averages samples that look alike, which removes noise and a little of weak halos and ringing.
    /// What this took away comes back where it repeats, so textures and lines stay. Only the
    /// brightness changes. For clear halos, use [`dehalo_alpha`](Self::dehalo_alpha) or
    /// [`fine_dehalo`](Self::fine_dehalo).
    ///
    /// # Errors
    /// If a setting is out of range, or the clip is in RGB. When rendering, if a frame is
    /// interlaced.
    fn vine_dehalo(self, settings: &VineDehaloSettings) -> Result<Clip>;
}

impl ScriptsExt for Clip {
    fn dehalo_alpha(self, settings: &DehaloAlphaSettings) -> Result<Clip> {
        dehalo::dehalo_alpha(self, settings)
    }

    fn fine_dehalo(self, settings: &FineDehaloSettings) -> Result<Clip> {
        dehalo::fine_dehalo(self, settings)
    }

    fn dering(self, settings: &DeringSettings) -> Result<Clip> {
        dehalo::dering(self, settings)
    }

    fn edge_cleaner(self, settings: &EdgeCleanerSettings) -> Result<Clip> {
        dehalo::edge_cleaner(self, settings)
    }

    fn yahr(self, settings: &YahrSettings) -> Result<Clip> {
        dehalo::yahr(self, settings)
    }

    fn based_aa(self, settings: &BasedAaSettings) -> Result<Clip> {
        based_aa::based_aa(self, settings)
    }

    fn qtgmc(self, order: FieldOrder, settings: &QtgmcSettings) -> Result<Clip> {
        qtgmc::qtgmc(self, order, settings)
    }

    fn repair_deinterlaced(
        self,
        order: FieldOrder,
        settings: &RepairDeinterlacedSettings,
    ) -> Result<Clip> {
        qtgmc::repair_deinterlaced(self, order, settings)
    }

    fn remove_shimmer(self, settings: &QtgmcSettings) -> Result<Clip> {
        qtgmc::remove_shimmer(self, settings)
    }

    fn crossfade(self, next: Clip, frames: usize) -> Result<Clip> {
        crossfade::crossfade(self, next, frames)
    }

    fn overlay(self, over: Clip, settings: &OverlaySettings) -> Result<Clip> {
        overlay::overlay(self, over, settings)
    }

    fn fix_edge_lines(self, settings: &EdgeLinesSettings) -> Result<Clip> {
        edge_lines::fix_edge_lines(self, settings)
    }

    fn subtitle_mask(self, clean: Clip, growth: Option<usize>) -> Result<Clip> {
        masks::subtitle_mask(self, clean, growth)
    }

    fn fading_subtitle_mask(self, clean: Clip, least: f32, growth: usize) -> Result<Clip> {
        masks::fading_subtitle_mask(self, clean, least, growth)
    }

    fn descale_mask(
        self,
        enlarged: Clip,
        width: usize,
        height: usize,
        threshold: f32,
    ) -> Result<Clip> {
        masks::descale_mask(self, enlarged, width, height, threshold)
    }

    fn dark_edge_mask(self, blur: f32) -> Result<Clip> {
        masks::dark_edge_mask(self, blur)
    }

    fn area_mask(self, columns: Range<usize>, rows: Range<usize>, softness: f32) -> Result<Clip> {
        masks::area_mask(self, &columns, &rows, softness)
    }

    fn guided_filter(self, settings: &GuidedFilterSettings) -> Result<Clip> {
        guided_filter::guided_filter(self, settings)
    }

    fn remove_banding(self, settings: &RemoveBandingSettings) -> Result<Clip> {
        remove_banding::remove_banding(self, settings)
    }

    fn detail_mask(self, settings: &DetailMaskSettings) -> Result<Clip> {
        masks::detail_mask(self, settings)
    }

    fn line_mask(self, threshold: f32) -> Result<Clip> {
        masks::line_mask(self, threshold)
    }

    fn ringing_mask(self, settings: &RingingMaskSettings) -> Result<Clip> {
        masks::ringing_mask(self, settings)
    }

    fn texture_mask(self, settings: &TextureMaskSettings) -> Result<Clip> {
        masks::texture_mask(self, settings)
    }

    fn bright_text_mask(self, threshold: f32) -> Result<Clip> {
        masks::bright_text_mask(self, threshold)
    }

    fn scene_starts(self, threshold: f32) -> Result<Clip> {
        scene_starts::scene_starts(self, threshold)
    }

    fn combed_frames(self, settings: &CombedFramesSettings) -> Result<Clip> {
        combed_frames::combed_frames(self, settings)
    }

    fn comb_mask(self, settings: &CombMaskSettings) -> Result<Clip> {
        comb_mask::comb_mask(self, settings)
    }

    fn remove_colour_noise(self, settings: &ColourNoiseSettings) -> Result<Clip> {
        colour_noise::remove_colour_noise(self, settings)
    }

    fn smooth_colours_over_time(self, settings: &ColoursOverTimeSettings) -> Result<Clip> {
        colours_over_time::smooth_colours_over_time(self, settings)
    }

    fn replace_repeated(self, settings: &ReplaceRepeatedSettings) -> Result<Clip> {
        missing_frames::replace_repeated(self, settings)
    }

    fn undo_decimation(self, cycle: usize, offset: usize) -> Result<Clip> {
        missing_frames::undo_decimation(self, cycle, offset)
    }

    fn filter_along_motion(
        self,
        motion: &Motion,
        frames: usize,
        filter: impl FnOnce(Clip) -> Result<Clip>,
    ) -> Result<Clip> {
        along_motion::filter_along_motion(self, motion, frames, filter)
    }

    fn contrasharpen(self, original: Clip, radius: usize) -> Result<Clip> {
        contrasharpen::contrasharpen(self, original, radius)
    }

    fn contrasharpen_dehaloed(self, original: Clip, sharpness: f32) -> Result<Clip> {
        contrasharpen::contrasharpen_dehaloed(self, original, sharpness)
    }

    fn deblend(
        self,
        source: BlendedSource,
        combed: Clip,
        settings: &DeblendSettings,
    ) -> Result<Clip> {
        deblend::deblend(self, source, combed, settings)
    }

    fn deblock_qed(self, settings: &DeblockQedSettings) -> Result<Clip> {
        deblock_qed::deblock_qed(self, settings)
    }

    fn even_out_fades(self, colour: [f32; 3], strength: FadeStrength) -> Result<Clip> {
        fades::even_out_fades(self, colour, strength)
    }

    fn remove_field_leftovers(self, settings: &FieldLeftoversSettings) -> Result<Clip> {
        field_leftovers::remove_field_leftovers(self, settings)
    }

    fn vinverse(self, settings: &VinverseSettings) -> Result<Clip> {
        vinverse::vinverse(self, settings)
    }

    fn fine_sharp(self, settings: &FineSharpSettings) -> Result<Clip> {
        fine_sharp::fine_sharp(self, settings)
    }

    fn soothe(self, original: Clip, settings: &SootheSettings) -> Result<Clip> {
        soothe::soothe(self, original, settings)
    }

    fn darken_lines(self, settings: &DarkenLinesSettings) -> Result<Clip> {
        darken_lines::darken_lines(self, settings)
    }

    fn in_linear_light(
        self,
        colour: ColourDescription,
        settings: &LinearLightSettings,
        filter: impl FnOnce(Clip) -> Result<Clip>,
    ) -> Result<Clip> {
        linear_light::in_linear_light(self, colour, settings, filter)
    }

    fn good_resize(
        self,
        width: usize,
        height: usize,
        settings: &GoodResizeSettings,
    ) -> Result<Clip> {
        linear_light::good_resize(self, width, height, settings)
    }

    fn fine_dehalo2(self, settings: &FineDehalo2Settings) -> Result<Clip> {
        dehalo::fine_dehalo2(self, settings)
    }

    fn vine_dehalo(self, settings: &VineDehaloSettings) -> Result<Clip> {
        dehalo::vine_dehalo(self, settings)
    }
}
