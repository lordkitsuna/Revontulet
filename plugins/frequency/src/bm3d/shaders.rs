//! Filtering groups of blocks on the GPU.
//!
//! A shader can only write its own sample, so nothing can add a block to the places it came
//! from. Instead each sample looks which blocks near it have such a place.
//!
//! Blocks that begin fewer than 8 rows or columns apart would need several times the size
//! of the plane. So they are filtered in rounds, each with blocks 8 or more apart.

use std::sync::Arc;

use revontulet_api::GpuPass;
use revontulet_api::GpuPicture;
use revontulet_api::GpuShader;
use revontulet_api::GpuWork;
use revontulet_api::PlaneSize;

use super::cosines::Waves;
use super::group;
use super::grouping::Grouping;
use super::grouping::Removal;
use super::low_rank;
use super::low_rank_shaders::LowRankScratch;
use super::low_rank_shaders::LowRankShaders;
use super::low_rank_shaders::Numbers;
use super::matching::MAX_DIFFERENCE;
use super::matching::Search;
use super::plane;
use super::plane::LEVELS;
use super::plane::MAX_LEVEL;
use super::settings::Bm3dSettings;
use super::settings::SIZE;

pub(crate) struct Shaders {
    step: usize,
    /// How many rounds there are in each direction.
    rounds: usize,
    /// How many frames to look at.
    frames: usize,
    /// Whether the basic clip is transformed too.
    has_basic: bool,
    /// Turns samples into whole levels, to compare blocks with.
    levels: GpuShader,
    near: Window,
    followed: Window,
    /// Puts the best blocks of all frames together.
    merge: GpuShader,
    /// Reads the rows of all blocks of the groups and transforms them.
    rows: GpuShader,
    columns: GpuShader,
    /// How much each group counts.
    weights: GpuShader,
    /// Transforms from block to block, filters, and transforms that back.
    filter: GpuShader,
    columns_back: GpuShader,
    rows_back: GpuShader,
    /// What takes the place of all transforms and `filter`, if anything does.
    low_rank: Option<LowRankShaders>,
    /// Adds blocks to their places. The second one also adds to what is there.
    first_sum: GpuShader,
    sum: GpuShader,
    /// Writes the sums and the sums of the factors below each other.
    split: GpuShader,
    clear: GpuShader,
    /// The waves of the transform, one after the other.
    waves: Arc<[f32]>,
}

/// A plane to filter with the places that were found.
pub(crate) struct Filtered {
    pub noisy: Vec<GpuPicture>,
    pub basic: Option<Vec<GpuPicture>>,
    pub sigma: f32,
    /// What a sample without any signal is, in steps of 8-bit video.
    pub middle: f32,
    pub output: GpuPicture,
}

/// Which places a window looks around.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// The group's own.
    Near,
    /// The best ones of another frame.
    Followed,
    /// The same, but each block is looked at only once.
    FollowedOnce,
}

/// Looking for alike blocks around some places.
struct Window {
    /// Around how many places.
    places: usize,
    range: usize,
    /// How much each block there differs.
    differences: GpuShader,
    best: GpuShader,
}

impl Window {
    fn new(step: usize, places: usize, range: usize, kind: Kind) -> Self {
        let is_followed = kind != Kind::Near;
        Self {
            places,
            range,
            differences: differences(step, places, range, is_followed),
            best: best(places, range, kind),
        }
    }

    /// Samples in a row that hold the differences of a row of places: four each.
    fn width(range: usize) -> usize {
        (2 * range + 1).div_ceil(4)
    }

    /// Samples that hold the differences of a block.
    fn differences_per_block(&self) -> usize {
        self.places * (2 * self.range + 1) * Self::width(self.range)
    }

    /// `blocks` is how many blocks a round has in a row and a column.
    fn scratch(&self, work: &mut GpuWork, blocks: [usize; 2]) -> GpuPicture {
        work.vector_scratch(
            blocks[0] * Self::width(self.range),
            blocks[1] * self.places * (2 * self.range + 1),
        )
    }
}

/// The pictures to filter planes of one size with.
pub(crate) struct Scratch {
    size: PlaneSize,
    /// The levels of each frame.
    levels: Vec<GpuPicture>,
    near: GpuPicture,
    followed: GpuPicture,
    best: Vec<GpuPicture>,
    /// The places of the groups of each round.
    places: Vec<GpuPicture>,
    noisy: [GpuPicture; 2],
    basic: [GpuPicture; 2],
    weights: GpuPicture,
    low_rank: Option<LowRankScratch>,
    sums: [GpuPicture; 2],
}

/// The blocks of a round. All numbers are for columns and rows.
struct Round {
    first: [usize; 2],
    /// The place of the last block of the plane, and its number.
    end: [usize; 2],
    last: [usize; 2],
}

impl Round {
    fn add_to(&self, pass: GpuPass) -> GpuPass {
        let numbers = [self.first, self.end, self.last];
        let numbers = numbers.as_flattened().iter();
        numbers.fold(pass, |pass, &number| pass.number(number as f32))
    }
}

/// Declares what [`Round::add_to`] adds.
fn placed(shader: GpuShader) -> GpuShader {
    let names = ["first_x", "first_y", "end_x", "end_y", "last_x", "last_y"];
    names.into_iter().fold(shader, GpuShader::number)
}

/// WGSL for places in a group. Each is packed in one number: its distance from the group's
/// own block, which is less than 64, and its frame.
const PACKED: &str = "
const NOTHING = 3e38;
const OWN = 64 * 128 + 64;
const FRAME = 128 * 128;
fn unpacked(code: f32) -> vec2<i32> {
    let whole = i32(code);
    return vec2(whole % 128, whole / 128 % 128) - 64;
}
fn packed(distance: vec2<i32>) -> f32 {
    return f32((distance.y + 64) * 128 + distance.x + 64);
}
";

/// WGSL that keeps the best 8 places, as `Best` does on the CPU.
const BEST: &str = "
var<private> worst: array<f32, 8>;
var<private> codes: array<f32, 8>;
fn clear(code: f32) {
    for (var i = 0; i < 8; i++) {
        worst[i] = NOTHING;
        codes[i] = code;
    }
}
fn insert(difference: f32, code: f32) {
    if !(difference < worst[7]) { return; }
    var at = 7;
    for (; at > 0; at--) {
        if !(difference < worst[at - 1]) { break; }
        worst[at] = worst[at - 1];
        codes[at] = codes[at - 1];
    }
    worst[at] = difference;
    codes[at] = code;
}
";

/// WGSL for where a block of the round begins.
fn begin(step: usize) -> String {
    format!(
        "
const STEP = {step};
const APART = {};
fn begin(block: vec2<i32>) -> vec2<i32> {{
    let number = block * APART + vec2(i32(first_x()), i32(first_y()));
    return min(number * STEP, vec2(i32(end_x()), i32(end_y())));
}}
",
        SIZE.div_ceil(step)
    )
}

impl Shaders {
    pub(crate) fn new(grouping: &Grouping, waves: &Waves) -> Self {
        let settings = &grouping.settings;
        let search = Search::new(grouping);
        let followed = if search.repeats {
            Kind::Followed
        } else {
            Kind::FollowedOnce
        };
        let low_rank = match grouping.removal {
            Removal::Frequencies => None,
            Removal::LowRank(low_rank) => Some(low_rank),
        };
        let step = settings.block_step;
        let frames = 2 * settings.frames + 1;
        let has_basic = grouping.weakens_by_basic();
        Self {
            step,
            rounds: SIZE.div_ceil(step),
            frames,
            has_basic,
            levels: GpuShader::new(format!(
                "
fn pixel(at: vec2<i32>) -> f32 {{
    let level = floor(plane(at) * scale() * {LEVELS:?} + 0.5);
    return clamp(level, -{MAX_LEVEL:?}, {MAX_LEVEL:?});
}}
"
            ))
            .source("plane")
            .number("scale"),
            near: Window::new(step, 1, settings.radius, Kind::Near),
            followed: Window::new(step, settings.followed, settings.followed_radius, followed),
            merge: merge(frames, search.joining),
            rows: rows(step, frames, low_rank.is_none()),
            columns: lines("y", false),
            weights: weights(waves, has_basic),
            filter: filter(waves, has_basic),
            columns_back: lines("y", true),
            rows_back: lines("x", true),
            low_rank: low_rank.map(LowRankShaders::new),
            first_sum: sum(settings, false),
            sum: sum(settings, true),
            split: GpuShader::new(
                "
fn pixel(at: vec2<i32>) -> f32 {
    let height = i32(height());
    let both = sums(vec2(at.x, at.y / (2 * height) * height + at.y % height));
    return select(both.y, both.x, at.y % (2 * height) < height);
}
",
            )
            .vector_source("sums")
            .number("height"),
            clear: GpuShader::new("fn pixel(at: vec2<i32>) -> f32 { return 0.0; }"),
            waves: waves.as_flattened().iter().copied().collect(),
        }
    }

    pub(crate) fn clear(&self, work: &mut GpuWork, output: &GpuPicture) {
        work.run(GpuPass::new(&self.clear, output));
    }

    fn scratch(&self, work: &mut GpuWork, size: PlaneSize) -> Scratch {
        let count = |length| plane::block_count(length, self.step).div_ceil(self.rounds);
        let blocks = [count(size.width), count(size.height)];
        let numbers = |work: &mut GpuWork| {
            [0, 1].map(|_| work.vector_scratch(blocks[0] * SIZE, blocks[1] * 2 * SIZE))
        };
        let noisy = numbers(work);
        Scratch {
            size,
            levels: (0..self.frames)
                .map(|_| work.scratch(size.width, size.height))
                .collect(),
            near: self.near.scratch(work, blocks),
            followed: if self.frames > 1 {
                self.followed.scratch(work, blocks)
            } else {
                noisy[0].clone()
            },
            best: (0..self.frames)
                .map(|_| work.vector_scratch(blocks[0] * 4, blocks[1]))
                .collect(),
            places: (0..self.rounds * self.rounds)
                .map(|_| work.vector_scratch(blocks[0] * 2, blocks[1]))
                .collect(),
            basic: if self.has_basic {
                numbers(work)
            } else {
                noisy.clone()
            },
            noisy,
            weights: work.scratch(blocks[0], blocks[1]),
            low_rank: self
                .low_rank
                .is_some()
                .then(|| LowRankScratch::new(work, blocks)),
            sums: [0, 1].map(|_| work.vector_scratch(size.width, size.height * self.frames)),
        }
    }

    /// Finds groups in the planes `matched` of all frames, and filters all planes in
    /// `filtered` with them. `scale` turns samples into steps of 8-bit video. `scratch` has
    /// the pictures of the planes before. They are used again if the size is the same.
    pub(crate) fn filter(
        &self,
        work: &mut GpuWork,
        matched: &[GpuPicture],
        filtered: &[Filtered],
        size: PlaneSize,
        scale: f32,
        scratch: &mut Option<Scratch>,
    ) {
        let usable = scratch.take().filter(|scratch| scratch.size == size);
        let scratch = scratch.insert(match usable {
            Some(usable) => usable,
            None => self.scratch(work, size),
        });
        let lengths = [size.width, size.height];
        let last = lengths.map(|length| plane::block_count(length, self.step) - 1);
        let mut rounds = Vec::with_capacity(self.rounds * self.rounds);
        for y in 0..self.rounds {
            for x in 0..self.rounds {
                // A small plane has no blocks for the last rounds.
                if x <= last[0] && y <= last[1] {
                    rounds.push(Round {
                        first: [x, y],
                        end: lengths.map(|length| length - SIZE),
                        last,
                    });
                }
            }
        }
        for (plane, levels) in matched.iter().zip(&scratch.levels) {
            work.run(GpuPass::new(&self.levels, levels).read(plane).number(scale));
        }
        for (round, places) in rounds.iter().zip(&scratch.places) {
            self.find(work, round, scratch, places);
        }
        for filtered in filtered {
            for (number, round) in rounds.iter().enumerate() {
                self.add_round(work, number, round, filtered, scale, scratch);
            }
            let pass = GpuPass::new(&self.split, &filtered.output);
            let sums = &scratch.sums[(rounds.len() - 1) % 2];
            work.run(pass.read(sums).number(size.height as f32));
        }
    }

    /// Finds the groups of a round.
    fn find(&self, work: &mut GpuWork, round: &Round, scratch: &Scratch, places: &GpuPicture) {
        let own = self.frames / 2;
        let mut search =
            |window: &Window, target: &GpuPicture, frame: usize, last: Option<usize>| {
                let mut pass = GpuPass::new(&window.differences, target)
                    .read(&scratch.levels[own])
                    .read(&scratch.levels[frame]);
                if let Some(last) = last {
                    pass = pass.read(&scratch.best[last]);
                }
                work.run(round.add_to(pass));
                let mut pass = GpuPass::new(&window.best, &scratch.best[frame])
                    .read(target)
                    .reads_per_sample(window.differences_per_block());
                if let Some(last) = last {
                    pass = pass.read(&scratch.best[last]);
                }
                work.run(pass);
            };
        search(&self.near, &scratch.near, own, None);
        for frame in (0..own).rev() {
            search(&self.followed, &scratch.followed, frame, Some(frame + 1));
        }
        for frame in own + 1..self.frames {
            search(&self.followed, &scratch.followed, frame, Some(frame - 1));
        }
        let pass = GpuPass::new(&self.merge, places);
        work.run(scratch.best.iter().fold(pass, GpuPass::read));
    }

    /// Filters the groups of a round and adds them up.
    fn add_round(
        &self,
        work: &mut GpuWork,
        number: usize,
        round: &Round,
        filtered: &Filtered,
        scale: f32,
        scratch: &Scratch,
    ) {
        let places = &scratch.places[number];
        if let (Some(shaders), Some(low_rank)) = (&self.low_rank, &scratch.low_rank) {
            let [cleaned, numbers] = &scratch.noisy;
            let pass = GpuPass::new(&self.rows, numbers).read(places);
            let pass = filtered.noisy.iter().fold(pass, GpuPass::read);
            work.run(round.add_to(pass).number(scale).number(filtered.middle));
            let limit = low_rank::limit(filtered.sigma);
            let numbers = Numbers {
                blocks: numbers,
                middle: filtered.middle,
            };
            shaders.run(work, low_rank, numbers, limit, [cleaned, &scratch.weights]);
        } else {
            self.weaken(work, round, filtered, scale, scratch, places);
        }
        let one = &scratch.noisy[0];
        let shader = if number == 0 {
            &self.first_sum
        } else {
            &self.sum
        };
        let mut pass = GpuPass::new(shader, &scratch.sums[number % 2])
            .read(places)
            .read(one)
            .read(&scratch.weights);
        if number > 0 {
            pass = pass.read(&scratch.sums[(number + 1) % 2]);
        }
        work.run(round.add_to(pass).number((round.end[1] + SIZE) as f32));
    }

    /// Removes the noise of the groups at `places` by their frequencies. The cleaned blocks are in
    /// the first of the scratch pictures.
    fn weaken(
        &self,
        work: &mut GpuWork,
        round: &Round,
        filtered: &Filtered,
        scale: f32,
        scratch: &Scratch,
        places: &GpuPicture,
    ) {
        let mut forward = |planes: &[GpuPicture], numbers: &[GpuPicture; 2]| {
            let pass = GpuPass::new(&self.rows, &numbers[0]).read(places);
            let pass = planes.iter().fold(pass, GpuPass::read);
            work.run(round.add_to(pass).number(scale).table(&self.waves));
            let pass = GpuPass::new(&self.columns, &numbers[1]).read(&numbers[0]);
            work.run(pass.table(&self.waves));
        };
        let [one, other] = &scratch.noisy;
        forward(&filtered.noisy, &scratch.noisy);
        let strength = if let Some(basic) = &filtered.basic {
            forward(basic, &scratch.basic);
            group::noise_power(filtered.sigma)
        } else {
            group::limit(filtered.sigma)
        };
        // Without a basic clip these are the same.
        let basic = &scratch.basic[1];
        let pass = GpuPass::new(&self.weights, &scratch.weights);
        work.run(pass.read(basic).number(strength));
        let mut pass = GpuPass::new(&self.filter, one).read(other);
        if self.has_basic {
            pass = pass.read(basic);
        }
        work.run(pass.number(strength));
        let pass = GpuPass::new(&self.columns_back, other).read(one);
        work.run(pass.table(&self.waves));
        let pass = GpuPass::new(&self.rows_back, one).read(other);
        work.run(pass.table(&self.waves));
    }
}

/// Compares each block with those around it, or around the best ones of another frame. A
/// sample has the sums of squares of four places next to each other.
fn differences(step: usize, places: usize, range: usize, is_followed: bool) -> GpuShader {
    let middle = if is_followed {
        "own + unpacked(last(vec2(block.x * 4 + window / 2, block.y))[window % 2 * 2])"
    } else {
        "own"
    };
    let text = format!(
        "{PACKED}{}
const RANGE = {range};
const SIDE = 2 * RANGE + 1;
const CELL = vec2({}, {places} * SIDE);
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let block = at / CELL;
    let cell = at % CELL;
    let window = cell.y / SIDE;
    let own = begin(block);
    let middle = {middle};
    let other = middle + vec2(cell.x * 4, cell.y % SIDE) - RANGE;
    if other.y < 0 || other.y > i32(end_y()) {{ return vec4(NOTHING); }}
    var sum = vec4<f32>(0.0);
    for (var y = 0; y < {SIZE}; y++) {{
        var there = vec4(
            nearby(other + vec2(0, y)),
            nearby(other + vec2(1, y)),
            nearby(other + vec2(2, y)),
            nearby(other + vec2(3, y))
        );
        for (var x = 0; x < {SIZE}; x++) {{
            let level = plane(own + vec2(x, y));
            let difference = min(abs(level - there), vec4({MAX_DIFFERENCE}.0));
            sum += difference * difference;
            there = vec4(there.yzw, nearby(other + vec2(x + 4, y)));
        }}
    }}
    let x = other.x + vec4(0, 1, 2, 3);
    let is_inside = (x >= vec4(0)) & (x <= vec4(min(i32(end_x()), middle.x + RANGE)));
    return select(vec4(NOTHING), sum, is_inside);
}}
",
        begin(step),
        Window::width(range),
    );
    let mut shader = GpuShader::new(text).source("plane").source("nearby");
    if is_followed {
        shader = shader.vector_source("last");
    }
    placed(shader)
}

/// Sorts the best 8 of all places that were compared. A sample has two of them, each as its
/// place and how much it differs.
fn best(places: usize, range: usize, kind: Kind) -> GpuShader {
    let is_followed = kind != Kind::Near;
    let middle = if is_followed {
        "unpacked(last(vec2(at.x / 4 * 4 + window / 2, at.y))[window % 2 * 2])"
    } else {
        "vec2(0, 0)"
    };
    let known = if kind == Kind::FollowedOnce {
        "
    for (var i = 0; i < window; i++) {
        let far = abs(place - middle(at, i));
        if max(far.x, far.y) <= RANGE { return true; }
    }"
    } else {
        ""
    };
    let text = format!(
        "{PACKED}{BEST}
const RANGE = {range};
const SIDE = 2 * RANGE + 1;
const WIDTH = {};
fn middle(at: vec2<i32>, window: i32) -> vec2<i32> {{
    return {middle};
}}
fn is_known(place: vec2<i32>, at: vec2<i32>, window: i32) -> bool {{{known}
    return false;
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    clear(f32(OWN));
    for (var window = 0; window < {places}; window++) {{
        let first = middle(at, window) - RANGE;
        let corner = vec2(at.x / 4 * WIDTH, (at.y * {places} + window) * SIDE);
        for (var y = 0; y < SIDE; y++) {{
            for (var x = 0; x < WIDTH; x++) {{
                let four = differences(corner + vec2(x, y));
                if !any(four < vec4(worst[7])) {{ continue; }}
                for (var i = 0; i < 4; i++) {{
                    let place = first + vec2(x * 4 + i, y);
                    if !is_known(place, at, window) {{ insert(four[i], packed(place)); }}
                }}
            }}
        }}
    }}
    let number = at.x % 4 * 2;
    return vec4(codes[number], worst[number], codes[number + 1], worst[number + 1]);
}}
",
        Window::width(range),
    );
    let mut shader = GpuShader::new(text).vector_source("differences");
    if is_followed {
        shader = shader.vector_source("last");
    }
    shader
}

/// Puts the best 8 of the own frame and the best `joining` of each other one together. A sample
/// has the places of four.
fn merge(frames: usize, joining: usize) -> GpuShader {
    use std::fmt::Write;

    let own = frames / 2;
    let mut inserts = String::new();
    let order = std::iter::once(own)
        .chain((0..own).rev())
        .chain(own + 1..frames);
    for frame in order {
        let count = if frame == own { 8 } else { joining };
        write!(
            inserts,
            "
    for (var i = 0; i < {count}; i++) {{
        let two = best{frame}(vec2(at.x / 2 * 4 + i / 2, at.y));
        insert(two[i % 2 * 2 + 1], two[i % 2 * 2] + f32({frame} * FRAME));
    }}"
        )
        .expect("a string takes all text");
    }
    let text = format!(
        "{PACKED}{BEST}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let own = f32(OWN + {own} * FRAME);
    clear(own);{inserts}
    var has_own = false;
    for (var i = 0; i < 8; i++) {{ has_own = has_own || codes[i] == own; }}
    if !has_own {{
        for (var i = 7; i > 0; i--) {{ codes[i] = codes[i - 1]; }}
        codes[0] = own;
    }}
    let number = at.x % 2 * 4;
    return vec4(codes[number], codes[number + 1], codes[number + 2], codes[number + 3]);
}}
"
    );
    (0..frames).fold(GpuShader::new(text), |shader, frame| {
        shader.vector_source(&format!("best{frame}"))
    })
}

/// Reads a row of four blocks of a group. It is transformed, or `middle` is taken from it. The
/// first four blocks of a group are above the others.
fn rows(step: usize, frames: usize, is_transformed: bool) -> GpuShader {
    use std::fmt::Write;

    let mut cases = String::new();
    for frame in 0..frames {
        write!(
            cases,
            "\n        case {frame}: {{ return plane{frame}(at); }}"
        )
        .expect("a string takes all text");
    }
    let (columns, wave, middle) = if is_transformed {
        let wave = format!("waves(cell.x * {SIZE} + x) * ");
        (format!("0; x < {SIZE}"), wave, "")
    } else {
        (
            "cell.x; x <= cell.x".to_owned(),
            String::new(),
            " - middle()",
        )
    };
    let text = format!(
        "{PACKED}{}
fn plane(frame: i32, at: vec2<i32>) -> f32 {{
    switch frame {{{cases}
        default: {{ return 0.0; }}
    }}
}}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let block = at / vec2({SIZE}, {});
    let cell = at % vec2({SIZE}, {});
    let codes = places(vec2(block.x * 2 + cell.y / {SIZE}, block.y));
    let own = begin(block) + vec2(0, cell.y % {SIZE});
    var spots: array<vec2<i32>, 4>;
    for (var i = 0; i < 4; i++) {{ spots[i] = own + unpacked(codes[i]); }}
    let frames = vec4<i32>(codes) / FRAME;
    var sum = vec4<f32>(0.0);
    for (var x = {columns}; x++) {{
        sum += {wave}vec4(
            plane(frames.x, spots[0] + vec2(x, 0)),
            plane(frames.y, spots[1] + vec2(x, 0)),
            plane(frames.z, spots[2] + vec2(x, 0)),
            plane(frames.w, spots[3] + vec2(x, 0))
        );
    }}
    return sum * scale(){middle};
}}
",
        begin(step),
        2 * SIZE,
        2 * SIZE,
    );
    let shader = GpuShader::new(text).vector_source("places");
    let shader = (0..frames).fold(shader, |shader, frame| {
        shader.source(&format!("plane{frame}"))
    });
    let shader = placed(shader).number("scale");
    if is_transformed {
        shader.table("waves")
    } else {
        shader.number("middle")
    }
}

/// Transforms blocks in one direction, `x` or `y`.
fn lines(direction: &str, is_back: bool) -> GpuShader {
    let wave = if is_back {
        format!("i * {SIZE} + number")
    } else {
        format!("number * {SIZE} + i")
    };
    let text = format!(
        "
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let number = at.{direction} % {SIZE};
    var place = at;
    var sum = vec4<f32>(0.0);
    for (var i = 0; i < {SIZE}; i++) {{
        place.{direction} = at.{direction} - number + i;
        sum += waves({wave}) * numbers(place);
    }}
    return sum;
}}
"
    );
    GpuShader::new(text).vector_source("numbers").table("waves")
}

/// WGSL that transforms from block to block, for the first four and the last four blocks.
fn between_blocks(waves: &Waves) -> String {
    use std::fmt::Write;

    let mut text = String::new();
    for (name, frequencies, blocks) in [
        ("LOW_FIRST", 0, 0),
        ("LOW_LAST", 0, 4),
        ("HIGH_FIRST", 4, 0),
        ("HIGH_LAST", 4, 4),
    ] {
        // Column by column, which is block by block.
        let mut numbers = Vec::with_capacity(16);
        for block in blocks..blocks + 4 {
            for wave in &waves[frequencies..frequencies + 4] {
                numbers.push(format!("{:?}", wave[block]));
            }
        }
        writeln!(text, "const {name} = mat4x4<f32>({});", numbers.join(", "))
            .expect("a string takes all text");
    }
    text + "
struct Halves { one: vec4<f32>, other: vec4<f32> }
fn forward(first: vec4<f32>, last: vec4<f32>) -> Halves {
    return Halves(
        LOW_FIRST * first + LOW_LAST * last,
        HIGH_FIRST * first + HIGH_LAST * last
    );
}
fn back(low: vec4<f32>, high: vec4<f32>) -> Halves {
    return Halves(
        low * LOW_FIRST + high * HIGH_FIRST,
        low * LOW_LAST + high * HIGH_LAST
    );
}
"
}

/// WGSL for the factors of four frequencies: `basic` tells what is noise. The mean of a
/// group, which is the first of all, always has the factor 1.
fn factors(has_basic: bool) -> String {
    let factors = if has_basic {
        "basic * basic / (basic * basic + strength())"
    } else {
        "select(vec4(0.0), vec4(1.0), abs(basic) >= vec4(strength()))"
    };
    format!(
        "
fn factors(basic: vec4<f32>, has_mean: bool) -> vec4<f32> {{
    let factors = {factors};
    return select(factors, vec4(1.0, factors.yzw), has_mean);
}}
"
    )
}

/// How much each group counts: the more it keeps, the more noise is left in it.
fn weights(waves: &Waves, has_basic: bool) -> GpuShader {
    let text = format!(
        "{}{}
fn pixel(at: vec2<i32>) -> f32 {{
    var sum = 0.0;
    for (var y = 0; y < {SIZE}; y++) {{
        for (var x = 0; x < {SIZE}; x++) {{
            let place = at * vec2({SIZE}, {}) + vec2(x, y);
            let both = forward(basic(place), basic(place + vec2(0, {SIZE})));
            let low = factors(both.one, x == 0 && y == 0);
            let high = factors(both.other, false);
            sum += dot(low, low) + dot(high, high);
        }}
    }}
    return 1.0 / sum;
}}
",
        between_blocks(waves),
        factors(has_basic),
        2 * SIZE,
    );
    GpuShader::new(text)
        .vector_source("basic")
        .number("strength")
}

fn filter(waves: &Waves, has_basic: bool) -> GpuShader {
    let basic = if has_basic {
        "forward(basic(first), basic(last))"
    } else {
        "both"
    };
    let text = format!(
        "{}{}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let row = at.y % {};
    let first = at - vec2(0, row / {SIZE} * {SIZE});
    let last = first + vec2(0, {SIZE});
    let both = forward(numbers(first), numbers(last));
    let known = {basic};
    let has_mean = at.x % {SIZE} == 0 && row % {SIZE} == 0;
    let made = back(
        both.one * factors(known.one, has_mean),
        both.other * factors(known.other, false)
    );
    if row < {SIZE} {{ return made.one; }}
    return made.other;
}}
",
        between_blocks(waves),
        factors(has_basic),
        2 * SIZE,
    );
    let mut shader = GpuShader::new(text).vector_source("numbers");
    if has_basic {
        shader = shader.vector_source("basic");
    }
    shader.number("strength")
}

/// Adds up all blocks at each sample: their numbers times how much their groups count, and
/// that alone. The frames are below each other.
fn sum(settings: &Bm3dSettings, has_before: bool) -> GpuShader {
    let before = if has_before {
        "before(at)"
    } else {
        "vec4<f32>(0.0)"
    };
    let text = format!(
        "{PACKED}{}
fn pixel(at: vec2<i32>) -> vec4<f32> {{
    let height = i32(height());
    let frame = at.y / height;
    let place = vec2(at.x, at.y % height);
    // How far from its group's own block a place in this frame can be.
    let reach = {} + abs(frame - {}) * {};
    let last = vec2(i32(last_x()), i32(last_y()));
    let end = vec2(i32(end_x()), i32(end_y()));
    let round = vec2(i32(first_x()), i32(first_y()));
    // The numbers of the blocks near enough. The last one can be closer to the others.
    let low = (max(place - {SIZE} + 1 - reach, vec2(0, 0)) + STEP - 1) / STEP;
    let high = select(min((place + reach) / STEP, last), last, place + reach >= end);
    let first = (low - round + APART - 1) / APART;
    var sum = {before};
    for (var y = first.y; y * APART + round.y <= high.y; y++) {{
        for (var x = first.x; x * APART + round.x <= high.x; x++) {{
            let block = vec2(x, y);
            let own = begin(block) - 64;
            for (var half = 0; half < 2; half++) {{
                let codes = vec4<i32>(places(vec2(x * 2 + half, y)));
                let across = place.x - own.x - codes % 128;
                let down = place.y - own.y - codes / 128 % 128;
                let is_here = (codes / FRAME == vec4(frame))
                    & (across >= vec4(0)) & (across < vec4({SIZE}))
                    & (down >= vec4(0)) & (down < vec4({SIZE}));
                if !any(is_here) {{ continue; }}
                let weight = weights(block);
                for (var i = 0; i < 4; i++) {{
                    if !is_here[i] {{ continue; }}
                    let cell = vec2(across[i], down[i] + half * {SIZE});
                    let number = numbers(block * vec2({SIZE}, {}) + cell)[i];
                    sum += vec4(number * weight, weight, 0.0, 0.0);
                }}
            }}
        }}
    }}
    return sum;
}}
",
        begin(settings.block_step),
        settings.radius,
        settings.frames,
        settings.followed_radius,
        2 * SIZE,
    );
    let mut shader = GpuShader::new(text)
        .vector_source("places")
        .vector_source("numbers")
        .source("weights");
    if has_before {
        shader = shader.vector_source("before");
    }
    placed(shader).number("height")
}
