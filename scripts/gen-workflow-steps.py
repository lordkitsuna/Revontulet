#!/usr/bin/env python3
"""Writes the steps of workflow files from the code and comments of the filters.

It reads the public traits with filters, and the settings and choices that they
take. What it does not understand it leaves out, and says so; those steps are
written by hand in crates/revontulet-workflow/src/steps/. Run it after a change
to a filter's settings, then `cargo fmt`. With --check it changes nothing, and
exit code 1 means that the file is out of date.
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "crates/revontulet-workflow/src/steps/generated.rs"

# Where the traits are, and what help calls the filters there.
TRAITS = [
    ("crates/revontulet-filters/src/filters_ext.rs", "basics"),
    ("plugins/nl-means/src/nl_means.rs", "noise"),
    ("plugins/smooth/src/smooth_ext.rs", "noise"),
    ("plugins/frequency/src/frequency_ext.rs", "noise"),
    ("plugins/grain/src/grain_ext.rs", "grain and banding"),
    ("plugins/sharpen/src/sharpen_ext.rs", "sharpness"),
    ("plugins/edges/src/edges_ext.rs", "edges and blocks"),
    ("plugins/fields/src/fields_ext.rs", "interlacing"),
    ("plugins/doubling/src/doubling_ext.rs", "size"),
    ("plugins/descale/src/descale_ext.rs", "size"),
    ("plugins/networks/src/networks_ext.rs", "neural networks"),
    ("plugins/motion/src/motion_ext.rs", "motion"),
    ("plugins/colour/src/colour_ext.rs", "colour"),
    ("crates/revontulet-scripts/src/scripts_ext.rs", "ready-made"),
]

# Written by hand, because a file says them in another way.
BY_HAND = {
    "trim", "crop", "resize", "convert", "set_colour", "splice", "set_pixel_aspect", "set_frame_rate",
    "add_borders", "good_resize", "overlay",
}

# What a step refuses, whatever it is.
NOT_USED = {"based_aa directions_fallback"}

# What steps do by themselves before those that follow motion.
DONE_BEFORE = {"find_motion", "refine_motion", "find_camera"}

# How many frames around each one a step needs the motion to.
FRAMES_AROUND = {
    "degrain": "settings.frames", "degrain_from": "settings.frames", "interpolate": "1", "motion_blur": "1",
    "rebuild_frames": "motion::in_a_row(&settings.numbers, clip.info().frame_count)", "steady_camera": "1",
    "compensate": "motion::as_far_as(settings.offset)", "motion_mask": "motion::as_far_as(settings.offset)",
    "compensate_camera": "motion::as_far_as(settings.offset)",
}

# What by_hand.rs and the files with phrases read, as it has numbers of its own.
CHOICES_BY_HAND = {"BlockCodec", "Blur", "DebandSlopes", "DescaleArea", "DescaleKernel", "DfttestRule",
                   "DfttestSigma", "Doubler", "EdgeLine", "Enlarger", "FilledRows", "HdrBrightness",
                   "HdrToneCurve", "InterpolateRate", "MotionMaskKind", "ResizeKernel",
                   "RifeRate", "ToneCurve"}

# What a setting is that has to be there: of one step, or else of all.
NEEDED = {
    "plane": "0 for the brightness or red, 1 for U or green, 2 for V or blue.",
    "join_planes others": "The two clips whose first planes become the second and the third.",
    "layout": "What the three planes are.",
    "merge other": "What to show where the mask is white.",
    "mask": "A clip that is white, black or grey where the two are to show.",
    "radius": "How far to look, in samples.",
    "shape": "Which samples around it count.",
    "others": "The names of the other clips, with commas between them.",
    "choice": "A clip whose first sample says which one to show.",
    "select_every cycle": "How many frames belong together.",
    "offsets": "Which of them to keep, counted from 0, such as `0` or `0,2`.",
    "order": "Which field was filmed first. Most DVDs and broadcasts have the top one first.",
    "turn": "Which way.",
    "stack direction": "Beside or below each other.",
    "modes": "The number of the mode, or one for each plane, such as `2,0`. 0 leaves a plane alone.",
    "original": "The clip from before the filter, or the one to compare with.",
    "clense frames": "Which two other frames.",
    "temporal_median frames": "How many frames before and after.",
    "weights": "How much each frame counts, from the first to the last. The middle one is this frame.",
    "mode": "How to do it.",
    "luma_scaling": "How much less there is of it in bright places. 10 is usual.",
    "sharpness": "How much sharper, from 0 to 1.",
    "width": "In pixels.",
    "height": "In pixels.",
    "next": "The clip that comes after it.",
    "crossfade frames": "For how many frames both show.",
    "over": "The clip to lay on this one.",
    "clean": "The same video without subtitles.",
    "growth": "By how many samples to grow what was found.",
    "least": "The smallest difference that counts, in steps of 8-bit video.",
    "enlarged": "The clip after descaling and enlarging it again.",
    "threshold": "Smaller differences do not count, in steps of 8-bit video.",
    "scene_starts threshold": "How different two frames of two scenes are.",
    "blur": "How much to blur first, against noise.",
    "columns": "From which column to which, such as `0..100`. The last one is not part of it.",
    "rows": "From which row to which, such as `0..100`. The last one is not part of it.",
    "softness": "How wide the soft edge is, in pixels.",
    "undo_decimation cycle": "Of how many frames one was left out.",
    "undo_decimation offset": "Which of them that was, counted from 0.",
    "contrasharpen_dehaloed sharpness": "How much sharper.",
    "colour": "The colour that the picture fades to or from: three numbers from 0 to 255, one for each "
              "plane. Black is `16,128,128` in most videos.",
    "strength": "How to even it out.",
    "sangnom rows": "Which rows to make.",
    "nnedi3 rows": "Which rows to make.",
    "eedi2 rows": "Which rows to make.",
    "eedi3 rows": "Which rows to make.",
    "across": "How much from left to right.",
    "down": "How much from top to bottom.",
    "curve": "Which curve to squeeze light with, and up to which light. 1 is the white of ordinary video, and "
             "HDR made for 1000 candela per square metre has its peak at 4.9.",
    "exposure": "What to multiply all light by first. 1 leaves it.",
    "around": "The clip to take the frames around from.",
}

# What comments say for programmers, and what it is for users of files.
REWORDED = {
    "see `rebuild_reason`.\nFor frames in a row, search for motion with `frames` set to one more than there are. "
    "That can be up to 6, so up to 5 in a row can be made. For one alone, set it to 2.":
        "see `reason`. Up to 5 in a row can be made.",
    "`camera` needs the motion to the next frame only, so that of one frame around is enough. With `shift` turns":
        "With `moves=shift`, turns",
    " `find_camera` finds that movement.": "",
    "How much a block counts depends on `motion` alone, so on the clip that was searched.":
        "How much a block counts depends on the clip that is searched for motion, not on `around`.",
    "the brightness with `plane(0)`": "the brightness with `plane 0`",
    "`at_the_end` takes it out of the source's rows again.":
        "`lossless=at_the_end` takes it out of the source's rows again.",
    "Without that, `at_the_end` leaves": "Without that, `lossless=at_the_end` leaves",
    "With `cleans_source`, they are those": "With `noise_cleans_source`, they are those",
    ", and need larger memory budgets: see `docs/filters.md`.": ", and need more memory.",
    "`Length(100.0)` by default.": "What makes the mask bright. `length:100` by default.",
    "0 by default, as that often thins lines.": "That often thins lines.",
    " See `colours_over_time_settings` for the defaults.": "",
    "`[4.0 / 6.0, 1.0 / 6.0, 0.0, 0.0, 0.0, 0.0]`": "`0.667,0.167,0,0,0,0`",
    "`none`, the default, leaves it at that.": "Without this, it stays at that.",
    "`Blur::Mean(8)`": "`mean:8`",
    "As in `calculate`, numbers go": "Numbers go",
    "`select_every(2, &[0])` keeps": "`select_every 2 0` keeps",
    "see `dfttest_rule`": "see `rule`",
    " The original takes `art_cnn` with the weights `R8F64`, for which the clip has to be in floats.": "",
    "mix the result with the clip, for example with `calculate` of `revontulet-filters`.":
        "mix the result with the clip, for example with `merge`.",
    "`blur` is that of `edge_mask_settings`, and 1 is usual.": "A `blur` of 1 is usual.",
    "The deinterlacer in the example needs to know": "A deinterlacer needs to know",
    "Black is `[16.0, 128.0, 128.0]` for whole numbers in limited range, `[0.0, 128.0, 128.0]` for those "
    "in full range and for floats, and `[0.0; 3]` for RGB.":
        "Black is `16,128,128` for whole numbers in limited range, `0,128,128` for those in full range "
        "and for floats, and `0,0,0` for RGB.",
}

# What a setting is that no filter has under this name.
# The types of files with networks: how a step opens one, and what it is.
NETWORK_FILES = {
    "NetworkWeights": ("weights", "The file with what the network has learned, which you have to get yourself."),
    "NetworkModel": ("model", "The file of the network, in the format ONNX, which you have to get yourself."),
}
SEARCH_IN = "A clip in which to look for motion instead of this one, such as one with less noise."

SIMPLE = {
    "f32", "f64", "u8", "u16", "u32", "usize", "i8", "isize", "bool", "Clip",
}


def snake(name):
    return re.sub(r"(?<=[a-z0-9])(?=[A-Z])", "_", name).lower()


def about(comment):
    """The text of a doc comment, without its links and without what is about code."""
    lines = [line.strip().removeprefix("///").strip() for line in comment.strip().splitlines()]
    text = "\n".join(lines).split("\n# ")[0]
    text = re.sub(r"```.*?```", "", text, flags=re.S)
    text = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", text)
    text = re.sub(r"\[(`[^\]]+`)\]", r"\1", text)
    text = re.sub(r"`(?:\w+::)*([A-Za-z]\w*)(?:\(\))?`", lambda found: f"`{value_name(found[1])}`", text)
    parts = []
    for part in text.split("\n\n"):
        if part.strip().startswith("|"):
            rows = [[cell.strip() for cell in row.strip().strip("|").split("|")] for row in part.strip().splitlines()]
            parts += [f"{row[0]}: {'; '.join(row[1:])}." for row in rows[2:]]
        else:
            parts.append(" ".join(part.split()))
    text = "\n".join(part for part in parts if part)
    for before, after in REWORDED.items():
        if before in text:
            reworded.add(before)
            text = text.replace(before, after)
    return text


# Which of `REWORDED` were found, as comments change.
reworded = set()


# Settings that are as their type has them by default, so what its comments say of that holds.
own_defaults = set()

# Texts inside of steps that speak of a default which may not be that of the step.
unsure = []


def without_default(text, where):
    """The text without what it says about the default, which is another one within this step."""
    text = re.sub(r",? and [^ ,]+ by default(?=[.:])", "", text)
    text = re.sub(r"(?:^|(?<=[.:] ))[^.:,]{1,40}(?:\.\d+)? by default\.(?: |$)", "", text).strip()
    if "default" in text:
        unsure.append(f"{where}: {text}")
    return text


def value_name(name):
    # Not names such as `C4F16`, which are those of files.
    is_type = re.fullmatch(r"(?:[A-Z][a-z0-9]*)+", name) and re.search("[a-z]", name)
    return snake(name) if is_type else name


def literal(text):
    return '"' + text.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n") + '"'


def read_sources():
    """All public structs with fields, all public enums, and the crate that offers each type."""
    structs, enums, crates, with_default = {}, {}, {}, set()
    with_numbers = {}
    folders = [ROOT / "crates/revontulet", *sorted((ROOT / "plugins").iterdir()),
               ROOT / "crates/revontulet-scripts", ROOT / "crates/revontulet-api",
               ROOT / "crates/revontulet-filters"]
    for folder in folders:
        if not (folder / "src/lib.rs").exists():
            continue
        crate = re.search(r'^name = "(.+)"', (folder / "Cargo.toml").read_text(), re.M)[1].replace("-", "_")
        for name in re.findall(r"^pub use [\w:]+::(\w+);", (folder / "src/lib.rs").read_text(), re.M):
            crates.setdefault(name, crate)
        for path in sorted((folder / "src").rglob("*.rs")):
            text = path.read_text(encoding="utf-8")
            with_default.update(re.findall(r"^impl Default for (\w+)", text, re.M))
            for found in re.finditer(r"^impl Default for \w+ \{\n(.*?)^\}", text, re.S | re.M):
                own_defaults.update(re.findall(r"^ +(\w+): (\w+)::default\(\),$", found[1], re.M))
            with_default.update(re.findall(r"^#\[derive\([^)]*\bDefault\b[^)]*\)\]\n(?:#.*\n)*pub struct (\w+)", text, re.M))
            for found in re.finditer(r"^pub struct (\w+) \{\n(.*?)^\}", text, re.S | re.M):
                fields = re.findall(r"((?:^    ///.*\n)*)^    pub (\w+): (.+),$", found[2], re.M)
                if len(fields) != len(re.findall(r"^    pub ", found[2], re.M)):
                    raise SystemExit(f"not all fields of {found[1]} can be read")
                structs[found[1]] = [(name, kind, about(comment)) for comment, name, kind in fields]
            for found in re.finditer(r"^pub enum (\w+) \{\n(.*?)^\}", text, re.S | re.M):
                variants = re.findall(r"((?:^    ///.*\n)*)(?:^    #\[.*\n)*^    ([A-Z]\w*)(.*)$", found[2], re.M)
                enums[found[1]] = [
                    (name, about(comment)) for comment, name, rest in variants if rest == ","
                ]
                with_numbers[found[1]] = [name for _, name, rest in variants if rest != ","]
    every_struct = structs
    structs = {name: fields for name, fields in structs.items() if name in with_default}
    return structs, enums, crates, with_numbers, every_struct


def main():
    structs, enums, crates, with_numbers, every_struct = read_sources()
    used_enums, used_types, left_out = set(), {"Clip"}, []
    traits, functions, entries, used_files = set(), [], [], set()

    def can_read(kind):
        kind = kind.strip()
        if kind in SIMPLE:
            return True
        if kind in CHOICES_BY_HAND:
            return True
        if kind in enums and kind in crates and enums[kind]:
            used_enums.add(kind)
            return True
        for pattern in (r"Option<(.+)>", r"Vec<(.+)>", r"Range<(.+)>", r"\[(.+); \d+\]"):
            if found := re.fullmatch(pattern, kind):
                return can_read(found[1])
        return False

    def nested_struct(kind):
        """The struct that a setting is, if its own settings can have names here."""
        found = re.fullmatch(r"Option<(\w+)>", kind)
        if found:
            return found[1] if found[1] in structs and found[1] in crates else None
        return kind if kind in every_struct and kind in crates else None

    def explain_nested(step, field, kind, field_about, nested, describe, apply):
        """Settings of a setting: `noise_rows` is `rows` of `noise`."""
        place = f"settings.{field}"
        if kind.startswith("Option<"):
            place = field
            field_about = re.sub(r" ?`none` by default\.", "", field_about)
            describe.append(f"list.has({literal(field)}, {literal(field_about)}, &settings.{field}.is_some());")
            describe.append(f"let {field} = settings.{field}.unwrap_or_default();")
            apply.append(f"let mut has_{field} = settings.{field}.is_some() || given.has_any({literal(field + '_')});")
            apply.append(f"given.set({literal(field)}, &mut has_{field})?;")
            apply.append(f"let mut {field} = settings.{field}.take().unwrap_or_default();")
        siblings = "|".join(inner for inner, _, _ in every_struct[nested])
        for inner, inner_kind, inner_about in every_struct[nested]:
            inner_about = re.sub(rf"`({siblings})`", rf"`{field}_\1`", inner_about)
            if f"{step} {field}_{inner}" in NOT_USED:
                continue
            if not can_read(inner_kind):
                left_out.append(f"{step}: {field}_{inner} ({inner_kind})")
                continue
            name = literal(f"{field}_{inner}")
            if not kind.startswith("Option<") and (field, kind) not in own_defaults:
                inner_about = without_default(inner_about, f"{step} {field}_{inner}")
            describe.append(f"list.has({name}, {literal(inner_about)}, &{place}.{inner});")
            apply.append(f"given.set({name}, &mut {place}.{inner})?;")
        if kind.startswith("Option<"):
            apply.append(f"settings.{field} = has_{field}.then_some({field});")

    def explain_search(step, follows, describe, apply):
        """The settings of the search for motion, which the step does first."""
        start = "motion::search()" if follows == "Motion" else "motion::search_for_camera()"
        describe.append(f"let search = {start};")
        describe.append(f'list.has("search_in", {literal(SEARCH_IN)}, &None::<Clip>);')
        apply.append(f"let mut search = {start};")
        apply.append(f"search.frames = {FRAMES_AROUND[step]};")
        apply.append('let mut search_in = None::<Clip>;\ngiven.set("search_in", &mut search_in)?;')
        for field, kind, text in structs["MotionSearchSettings"]:
            if field == "frames":
                continue
            if not can_read(kind):
                raise SystemExit(f"files cannot say {field} of the search for motion")
            if follows == "Camera":
                text = text.replace(" 8 by default.", "").replace("An even number, 4 by default.", "An even number.")
            describe.append(f"list.has({literal(field)}, {literal(text)}, &search.{field});")
            apply.append(f"given.set({literal(field)}, &mut search.{field})?;")
        apply.append("let motion = motion::find(search_in.as_ref().unwrap_or(&clip), &search)?;")
        if follows == "Camera":
            used_types.add("CameraSettings")
            describe.append("let camera = CameraSettings::default();")
            apply.append("let mut camera = CameraSettings::default();")
            for field, kind, text in structs["CameraSettings"]:
                if not can_read(kind):
                    raise SystemExit(f"files cannot say {field} of the camera")
                describe.append(f"list.has({literal(field)}, {literal(text)}, &camera.{field});")
                apply.append(f"given.set({literal(field)}, &mut camera.{field})?;")
            apply.append("let camera = motion::find_camera(&clip, &motion, &camera)?;")

    for path, group in TRAITS:
        text = (ROOT / path).read_text(encoding="utf-8")
        trait = re.search(r"^pub trait (\w+).*?\{\n(.*?)^\}", text, re.S | re.M)
        methods = re.findall(
            r"((?:^    ///[^\n]*\n)*)^    fn (\w+)\(\s*self,?\s*(.*?)\)\s*-> ([^;{]+);", trait[2], re.S | re.M
        )
        if len(methods) != len(re.findall(r"^    fn ", trait[2], re.M)):
            raise SystemExit(f"not all methods of {trait[1]} can be read")
        for comment, name, arguments, result in methods:
            if name in BY_HAND | DONE_BEFORE:
                continue
            describe, apply, call, problems, unexplained, follows = [], [], [], [], [], None
            for argument in filter(None, (part.strip() for part in re.split(r",\s*(?![^<\[(]*[>\])])", arguments))):
                setting, kind = (part.strip() for part in argument.split(":", 1))
                bare = kind.removeprefix("&")
                if bare in ("Motion", "Camera"):
                    follows = bare
                    call.append(f"&{setting}")
                    continue
                if bare in NETWORK_FILES:
                    used_files.add("PathBuf")
                    method, explained = NETWORK_FILES[bare]
                    describe.append(f"list.needs::<PathBuf>({literal(setting)}, {literal(explained)});")
                    apply.append(f"let {setting} = given.{method}({literal(setting)})?;")
                    call.append(f"&{setting}")
                    continue
                if setting == "settings" and bare in structs and bare in crates:
                    used_types.add(bare)
                    describe.append(f"let settings = {bare}::default();")
                    apply.append(f"let mut settings = {bare}::default();")
                    for field, field_kind, field_about in structs[bare]:
                        if nested := nested_struct(field_kind):
                            explain_nested(name, field, field_kind, field_about, nested, describe, apply)
                            continue
                        if not can_read(field_kind):
                            left_out.append(f"{name}: {field} ({field_kind})")
                            continue
                        describe.append(f"list.has({literal(field)}, {literal(field_about)}, &settings.{field});")
                        apply.append(f"given.set({literal(field)}, &mut settings.{field})?;")
                    call.append("&settings")
                    continue
                if slice_of := re.fullmatch(r"&\[(\w+)\]", kind):
                    owned = f"Vec<{slice_of[1]}>"
                elif re.fullmatch(r"impl IntoIterator<Item = Clip>", kind):
                    owned = "Vec<Clip>"
                else:
                    owned = kind
                if not can_read(owned):
                    problems.append(kind)
                    break
                if owned in enums:
                    used_types.add(owned)
                needed = NEEDED.get(f"{name} {setting}") or NEEDED.get(setting)
                if not needed:
                    unexplained.append(setting)
                    continue
                describe.append(f"list.needs::<{owned}>({literal(setting)}, {literal(needed)});")
                apply.append(f"let {setting}: {owned} = given.need({literal(setting)})?;")
                call.append(f"&{setting}" if slice_of else setting)
            if problems or not result.strip().endswith("Clip") and result.strip() != "Result<Clip>":
                left_out.append(f"{name}: the whole step ({', '.join(problems) or result.strip()})")
                continue
            if unexplained:
                raise SystemExit(f"NEEDED does not explain {unexplained} of {name}")
            if follows:
                explain_search(name, follows, describe, apply)
            traits.add(trait[1])
            value = f"clip.{name}({', '.join(call)})"
            value = f"Ok({value})" if result.strip() == "Clip" else f"{value}.map_err(|error| error.to_string())"
            given = "given" if apply else "_given"
            listing = "list" if describe else "_list"
            functions.append(
                f"fn describe_{name}({listing}: &mut Description) {{\n" + "\n".join(describe) + "\n}\n\n"
                f"fn {name}(clip: Clip, {given}: &mut Given<'_>) -> Result<Clip, String> {{\n"
                + "\n".join([*apply, value]) + "\n}\n"
            )
            entries.append(
                f"StepInfo {{ name: {literal(name)}, group: {literal(group)}, about: {literal(about(comment))},"
                f" describe: describe_{name}, apply: Apply::Filter({name}) }},"
            )

    for name in {"ChromaLocation", "ColourPrimaries", "ColourRange", "Dither", "MatrixCoefficients",
                 "PlaneLayout", "TransferFunction"}:
        used_enums.add(name)
    if unsure:
        raise SystemExit("reword what these say of a default:\n" + "\n".join(unsure))
    if missing := REWORDED.keys() - reworded:
        raise SystemExit("no comment says any more: " + "; ".join(missing))
    choices = []
    for name in sorted(used_enums):
        variants = enums[name]
        left_out += [f"the choice {variant} of {name}" for variant in with_numbers[name]]
        rows = "".join(f"Choice {{ name: {literal(snake(variant))}, about: {literal(text)} }}," for variant, text in variants)
        values = ", ".join(f"Self::{variant}" for variant, _ in variants)
        arms = "".join(f"Self::{variant} => Some({place})," for place, (variant, _) in enumerate(variants))
        choices.append(
            f"impl Choose for {name} {{\nconst CHOICES: &'static [Choice] = &[{rows}];\n"
            f"const VALUES: &'static [Self] = &[{values}];\n\n"
            f"fn place(&self) -> Option<usize> {{ match self {{ {arms} _ => None, }} }} }}\n"
        )
    outside = sorted(f"use {crates.get(name) or trait_crate(name)}::{name};" for name in used_enums | used_types | traits)
    inside = sorted([
        "use crate::given::Description;", "use crate::given::Given;", "use crate::setting::Choose;",
        "use crate::setting_info::Choice;", "use crate::step_info::Apply;", "use crate::step_info::StepInfo;",
        "use crate::steps::motion;",
    ])
    code = "\n".join([
        "//! The steps that follow from the filters. `scripts/gen-workflow-steps.py` writes this",
        "//! file: change that or the filters' comments, not this.", "",
        "use std::ops::Range;", *(f"use std::path::{name};" for name in sorted(used_files)), "", *outside, "", *inside, "",
        "pub(crate) const STEPS: &[StepInfo] = &[", *entries, "];", "", *functions, *choices,
    ])
    code = subprocess.run(["rustfmt", "--edition", "2024", "--config-path", str(ROOT)], input=code, text=True,
                          capture_output=True, check=True).stdout
    if "--check" in sys.argv:
        if not OUT.exists() or OUT.read_text(encoding="utf-8") != code:
            print("the steps of workflow files are out of date: run scripts/gen-workflow-steps.py")
            sys.exit(1)
        print("workflow steps: OK")
        return
    OUT.write_text(code, encoding="utf-8")
    print(f"{len(entries)} steps. Left out:", *left_out, sep="\n  ")


def trait_crate(name):
    raise SystemExit(f"no crate offers {name}")


if __name__ == "__main__":
    main()
