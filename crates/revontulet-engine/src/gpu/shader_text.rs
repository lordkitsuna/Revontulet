//! Completes a filter's shader: adds the functions that read its sources,
//! numbers and tables, and the entry point that calls `pixel`.

use std::fmt::Write;
use std::sync::Arc;

use revontulet_api::Result;
use revontulet_api::internals::Declared;

use crate::gpu::failure::wrong;
use crate::gpu::picture::BLOCK_GROUP;
use crate::gpu::picture::GROUP;
use crate::gpu::picture::Picture;
use crate::gpu::picture::SampleKind;

/// Parameters come in this order: width, height and stride of the target, the
/// same for each source, all numbers, start and length of each table, and what
/// the tables hold.
const PER_PICTURE: usize = 3;
const PER_TABLE: usize = 2;

/// How many samples of a picture a matrix has, each of them a column.
pub(crate) const MATRIX_COLUMNS: usize = 4;

const WRITING: &str = "a String takes everything";

/// How many columns and rows one workgroup makes. Those of whole numbers make more columns, but are
/// counted in words.
pub(crate) fn group_samples(declared: &Declared) -> [usize; 2] {
    match declared.block {
        Some([width, height]) => [BLOCK_GROUP[0] * width, BLOCK_GROUP[1] * height],
        None => GROUP,
    }
}

/// The whole WGSL text. The filter's own comes first, so that line numbers in
/// errors are right.
pub(crate) fn complete(declared: &Declared, target: SampleKind, sources: &[SampleKind]) -> String {
    let mut text = declared.text.clone();
    let last_binding = sources.len() + 1;
    let element = |kind: SampleKind| match kind {
        SampleKind::Vector => "vec4<f32>",
        _ => "u32",
    };
    write!(
        text,
        "
@group(0) @binding(0) var<storage, read_write> revontulet_target: array<{}>;
@group(0) @binding({last_binding}) var<storage, read> revontulet_parameters: array<u32>;
fn revontulet_integer(place: i32) -> i32 {{ return i32(revontulet_parameters[place]); }}
fn revontulet_integer_sample(value: f32, largest: u32) -> u32 {{
    // What is not a number becomes 0, as on the CPU.
    if (bitcast<u32>(value) & 0x7fffffffu) > 0x7f800000u {{
        return 0u;
    }}
    return min(u32(clamp(floor(value + 0.5), 0.0, f32(largest))), largest);
}}
fn target_size() -> vec2<i32> {{
    return vec2<i32>(revontulet_integer(0), revontulet_integer(1));
}}
",
        element(target)
    )
    .expect(WRITING);
    for (number, (source, &kind)) in declared.sources.iter().zip(sources).enumerate() {
        let name = &source.name;
        let binding = number + 1;
        let place = PER_PICTURE * binding;
        let (result, read) = match kind {
            SampleKind::Byte => (
                "f32",
                format!(
                    "let word = revontulet_source_{name}[row + (x >> 2u)];
    return f32((word >> ((x & 3u) * 8u)) & 255u);"
                ),
            ),
            SampleKind::Short { .. } => (
                "f32",
                format!(
                    "let word = revontulet_source_{name}[row + (x >> 1u)];
    return f32((word >> ((x & 1u) * 16u)) & 65535u);"
                ),
            ),
            SampleKind::Float => (
                "f32",
                format!("return bitcast<f32>(revontulet_source_{name}[row + x]);"),
            ),
            SampleKind::Vector => (
                "vec4<f32>",
                format!("return revontulet_source_{name}[row + x];"),
            ),
        };
        if source.is_matrix {
            text.push_str(&matrix_source(name, binding));
            continue;
        }
        write!(
            text,
            "@group(0) @binding({binding}) var<storage, read> revontulet_source_{name}: array<{}>;
fn {name}_size() -> vec2<i32> {{
    return vec2<i32>(revontulet_integer({place}), revontulet_integer({}));
}}
fn {name}(at: vec2<i32>) -> {result} {{
    let inside = clamp(at, vec2<i32>(0), {name}_size() - 1);
    let x = u32(inside.x);
    let row = u32(inside.y) * revontulet_parameters[{}];
    {read}
}}
",
            element(kind),
            place + 1,
            place + 2,
        )
        .expect(WRITING);
    }
    let numbers = first_row_place(sources.len()) + 1;
    for (number, name) in declared.numbers.iter().enumerate() {
        let place = numbers + number;
        writeln!(
            text,
            "fn {name}() -> f32 {{ return bitcast<f32>(revontulet_parameters[{place}]); }}"
        )
        .expect(WRITING);
    }
    let tables = numbers + declared.numbers.len();
    for (number, name) in declared.tables.iter().enumerate() {
        let place = tables + PER_TABLE * number;
        write!(
            text,
            "fn {name}_length() -> i32 {{ return revontulet_integer({}); }}
fn {name}(index: i32) -> f32 {{
    let place = revontulet_integer({place}) + clamp(index, 0, {name}_length() - 1);
    return bitcast<f32>(revontulet_parameters[place]);
}}
",
            place + 1
        )
        .expect(WRITING);
    }
    text.push_str(&entry_point(
        declared.block,
        target,
        first_row_place(sources.len()),
    ));
    text
}

/// The functions for a picture that is read by the matrix. `place` is that of its parameters.
fn matrix_source(name: &str, binding: usize) -> String {
    let place = PER_PICTURE * binding;
    format!(
        "@group(0) @binding({binding}) var<storage, read> revontulet_source_{name}: array<mat4x4<f32>>;
fn {name}_size() -> vec2<i32> {{
    return vec2<i32>(revontulet_integer({place}) / {MATRIX_COLUMNS}, revontulet_integer({}));
}}
fn {name}(at: vec2<i32>) -> mat4x4<f32> {{
    let inside = clamp(at, vec2<i32>(0), {name}_size() - 1);
    let row = inside.y * (revontulet_integer({}) / {MATRIX_COLUMNS});
    return revontulet_source_{name}[row + inside.x];
}}
",
        place + 1,
        place + 2,
    )
}

fn entry_point(block: Option<[usize; 2]>, target: SampleKind, first_row_place: usize) -> String {
    if let Some(block) = block {
        return block_entry_point(block, target, first_row_place);
    }
    let store = match target {
        SampleKind::Byte => packed(target.per_invocation(), 8, u16::from(u8::MAX)),
        SampleKind::Short { max } => packed(target.per_invocation(), 16, max),
        SampleKind::Float => {
            "revontulet_target[place] = bitcast<u32>(pixel(vec2<i32>(at)));".to_owned()
        }
        SampleKind::Vector => "revontulet_target[place] = pixel(vec2<i32>(at));".to_owned(),
    };
    format!(
        "@compute @workgroup_size({}, {})
fn revontulet_main(@builtin(global_invocation_id) id: vec3<u32>) {{
    let stride = revontulet_parameters[2];
    let at = vec2(id.x, id.y + revontulet_parameters[{first_row_place}]);
    if at.x >= stride || at.y >= revontulet_parameters[1] {{
        return;
    }}
    let place = at.y * stride + at.x;
    {store}
}}
",
        GROUP[0], GROUP[1],
    )
}

/// Every invocation makes a block. Those of floats alone can be told apart from their neighbours
/// in memory, so the target has no others.
fn block_entry_point(
    [width, height]: [usize; 2],
    target: SampleKind,
    first_row_place: usize,
) -> String {
    let count = width * height;
    let [across, down] = BLOCK_GROUP;
    let (kind, store) = match target {
        SampleKind::Vector => ("vec4<f32>", "sample"),
        _ => ("f32", "bitcast<u32>(sample)"),
    };
    let mut text = format!(
        "fn revontulet_store(x: u32, y: u32, sample: {kind}) {{
    let stride = revontulet_parameters[2];
    if x < stride && y < revontulet_parameters[1] {{
        revontulet_target[y * stride + x] = {store};
    }}
}}
@compute @workgroup_size({across}, {down})
fn revontulet_main(@builtin(global_invocation_id) id: vec3<u32>) {{
    let first_row = revontulet_parameters[{first_row_place}];
    let at = vec2(id.x * {width}u, id.y * {height}u + first_row);
    if at.x >= revontulet_parameters[2] || at.y >= revontulet_parameters[1] {{
        return;
    }}
    let made: array<{kind}, {count}> = pixels(vec2<i32>(at));
"
    );
    for number in 0..count {
        let (x, y) = (number % width, number / width);
        writeln!(
            text,
            "    revontulet_store(at.x + {x}u, at.y + {y}u, made[{number}]);"
        )
        .expect(WRITING);
    }
    text + "}\n"
}

/// Makes the samples of one word.
fn packed(count: usize, bits: usize, max: u16) -> String {
    let mut text = "var word = 0u;\n".to_owned();
    for number in 0..count {
        writeln!(
            text,
            "    word |= revontulet_integer_sample(pixel(vec2<i32>(i32(at.x) * {count} + {number}, \
             i32(at.y))), {max}u) << {}u;",
            number * bits
        )
        .expect(WRITING);
    }
    text.push_str("    revontulet_target[place] = word;");
    text
}

/// The place of the first row to make. It follows what the pictures take.
fn first_row_place(source_count: usize) -> usize {
    PER_PICTURE * (source_count + 1)
}

/// The values for the last binding of a shader made by [`complete`], which makes the rows from
/// `first_row` on.
pub(crate) fn parameters(
    target: &Picture,
    sources: &[Picture],
    numbers: &[f32],
    tables: &[Arc<[f32]>],
    first_row: usize,
) -> Result<Vec<u32>> {
    // Shaders count in `i32`.
    let word = |value: usize| {
        i32::try_from(value)
            .map(i32::cast_unsigned)
            .map_err(|_| wrong("a picture or table is too large"))
    };
    let mut words = Vec::new();
    for picture in std::iter::once(target).chain(sources) {
        for value in [picture.width, picture.height, picture.stride] {
            words.push(word(value)?);
        }
    }
    words.push(word(first_row)?);
    words.extend(numbers.iter().map(|number| number.to_bits()));
    let mut start = words.len() + PER_TABLE * tables.len();
    for table in tables {
        if table.is_empty() {
            return Err(wrong("a table is empty"));
        }
        words.extend([word(start)?, word(table.len())?]);
        start += table.len();
    }
    for table in tables {
        words.extend(table.iter().map(|value| value.to_bits()));
    }
    Ok(words)
}
