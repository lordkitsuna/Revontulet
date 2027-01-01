//! A formula for one plane, and running it on the CPU.

use revontulet_api::ClipInfo;
use revontulet_api::Frame;
use revontulet_api::GpuShader;
use revontulet_api::Sample;
use revontulet_api::SampleFormat;

use super::calculated::Kind;
use super::formula::Formula;
use super::operation::Operation;
use super::program::Numbers;
use super::program::Place;
use super::program::Program;
use super::program::RUN;
use super::read::FARTHEST;
use super::read::SampleRead;
use super::read::Source;
use super::scale::Scale;
use super::shader;

/// As many as a shader can have.
const MAX_SOURCES: usize = 14;

/// A formula for one plane.
pub(super) struct PlaneProgram {
    program: Program,
    /// The planes it reads, each once.
    pub sources: Vec<PlaneSource>,
    /// Of the plane that is made.
    scale: Scale,
    pub shader: GpuShader,
}

/// A plane that a formula reads.
pub(super) struct PlaneSource {
    pub source: Source,
    pub scale: Scale,
    /// Whether its samples come together with those of another field.
    pub mixes_rows: bool,
}

/// The samples of a plane.
pub(super) struct Samples<'frame> {
    scale: Scale,
    rows: Rows<'frame>,
}

enum Rows<'frame> {
    U8(Vec<&'frame [u8]>),
    U16(Vec<&'frame [u16]>),
    F32(Vec<&'frame [f32]>),
}

impl PlaneProgram {
    /// Fails with a reason.
    pub(super) fn new(
        formula: &Formula,
        clips: &[&ClipInfo],
        output: &ClipInfo,
        plane: usize,
        kind: Kind,
    ) -> Result<Self, String> {
        let program = Program::new(formula, plane)?;
        let mut sources: Vec<PlaneSource> = Vec::new();
        for (source, down) in program.reads() {
            let mixes_rows = match kind {
                // Steps of two stay in the same field, but not where the edge repeats.
                Kind::Calculates => down != Some(0),
                Kind::Moves => down.is_none_or(|down| down % 2 != 0),
            };
            if let Some(known) = sources.iter_mut().find(|known| known.source == source) {
                known.mixes_rows |= mixes_rows;
                continue;
            }
            sources.push(PlaneSource {
                source,
                scale: scale(source, clips, output, plane, kind)?,
                mixes_rows,
            });
        }
        if sources.len() > MAX_SOURCES {
            return Err(format!(
                "it reads {} different planes and frames, and {MAX_SOURCES} are the most",
                sources.len()
            ));
        }
        let scale = match kind {
            Kind::Calculates => Scale::new(output, plane),
            Kind::Moves => Scale::STORED,
        };
        Ok(Self {
            shader: shader::shader(&program, &sources, scale),
            program,
            sources,
            scale,
        })
    }

    /// Makes a plane on the CPU. `samples` are those of its sources.
    pub(super) fn make<T: Sample>(
        &self,
        samples: &[Samples<'_>],
        mut place: Place,
        rows: &mut dyn Iterator<Item = &mut [T]>,
        to_sample: impl Fn(f32) -> T,
    ) {
        let of_source = |read: SampleRead| {
            let mut sources = self.sources.iter();
            let source = sources.position(|known| known.source == read.source);
            &samples[source.expect("it is one of them")]
        };
        let mut made: Vec<Numbers> = vec![[0.0; RUN]; self.program.steps.len()];
        for (row, to) in rows.enumerate() {
            place.row = row;
            for (index, to) in to.chunks_mut(RUN).enumerate() {
                place.column = index * RUN;
                for (step, made) in self.program.steps.iter().zip(&mut made) {
                    if let Operation::Read(read) = step.operation {
                        of_source(read).copy(place, read, made);
                    }
                }
                self.program.run(place, &mut made, |read, places, made| {
                    of_source(read).pick(places, read, made);
                });
                let last = made.last().expect("a formula has a step");
                for (to, made) in to.iter_mut().zip(last) {
                    *to = to_sample(self.scale.to_sample(*made));
                }
            }
        }
    }
}

/// The scale of what a formula reads for `plane`. Fails with a reason if it is not there.
fn scale(
    source: Source,
    clips: &[&ClipInfo],
    output: &ClipInfo,
    plane: usize,
    kind: Kind,
) -> Result<Scale, String> {
    let clip = source.clip;
    let Some(info) = clips.get(clip) else {
        let count = clips.len();
        return Err(format!(
            "it reads clip {clip}, but there are {count}, counted from 0"
        ));
    };
    let from = source.plane.unwrap_or(plane);
    let Some(size) = info.plane_size(from) else {
        return Err(format!("clip {clip} has no plane {from}"));
    };
    let target = output.plane_size(plane).expect("the plane exists");
    if kind == Kind::Calculates && size != target {
        return Err(format!(
            "plane {from} of clip {clip} has {} by {} samples, and not {} by {}",
            size.width, size.height, target.width, target.height
        ));
    }
    Ok(match kind {
        Kind::Calculates => Scale::new(info, from),
        Kind::Moves => Scale::STORED,
    })
}

impl<'frame> Samples<'frame> {
    pub(super) fn new(
        frame: &'frame Frame,
        plane: usize,
        scale: Scale,
    ) -> revontulet_api::Result<Self> {
        let rows = match frame.shape().sample {
            SampleFormat::U8 => Rows::U8(frame.rows(plane)?.collect()),
            SampleFormat::F32 => Rows::F32(frame.rows(plane)?.collect()),
            _ => Rows::U16(frame.rows(plane)?.collect()),
        };
        Ok(Self { scale, rows })
    }

    /// Those that a step reads for the samples from `place` on, as numbers.
    fn copy(&self, place: Place, read: SampleRead, to: &mut Numbers) {
        match &self.rows {
            Rows::U8(rows) => copy(rows, place, read, to, |at| {
                self.scale.to_number(f32::from(at))
            }),
            Rows::U16(rows) => copy(rows, place, read, to, |at| {
                self.scale.to_number(f32::from(at))
            }),
            Rows::F32(rows) => copy(rows, place, read, to, |at| self.scale.to_number(at)),
        }
    }

    /// Those in some columns and rows, as numbers.
    fn pick(&self, [columns, rows]: [&Numbers; 2], read: SampleRead, to: &mut Numbers) {
        for ((to, column), row) in to.iter_mut().zip(columns).zip(rows) {
            let (column, row) = (whole(*column, read.right), whole(*row, read.down));
            let sample = match &self.rows {
                Rows::U8(rows) => f32::from(nearest(rows, column, row)),
                Rows::U16(rows) => f32::from(nearest(rows, column, row)),
                Rows::F32(rows) => nearest(rows, column, row),
            };
            *to = self.scale.to_number(sample);
        }
    }
}

/// The place that is so far from the one nearest to `at`, or 0 if it is before that.
fn whole(at: f32, moved: i32) -> usize {
    // `as` makes 0 of what is no number.
    let at = at.round_ties_even() as i32;
    let at = at.clamp(-FARTHEST, FARTHEST) + moved;
    usize::try_from(at).unwrap_or(0)
}

fn nearest<T: Sample>(rows: &[&[T]], column: usize, row: usize) -> T {
    let row = rows[row.min(rows.len() - 1)];
    row[column.min(row.len() - 1)]
}

fn copy<T: Sample>(
    rows: &[&[T]],
    place: Place,
    read: SampleRead,
    to: &mut Numbers,
    to_number: impl Fn(T) -> f32,
) {
    let within = |at: usize, moved: i32, size: usize| {
        let at = at.saturating_add_signed(moved as isize);
        at.min(size - 1)
    };
    let row = rows[within(place.row, read.down, rows.len())];
    let start = place.column.checked_add_signed(read.right as isize);
    if let Some(from) = start.and_then(|start| row.get(start..start.checked_add(RUN)?)) {
        for (to, from) in to.iter_mut().zip(from) {
            *to = to_number(*from);
        }
        return;
    }
    for (index, to) in to.iter_mut().enumerate() {
        *to = to_number(row[within(place.column + index, read.right, row.len())]);
    }
}
