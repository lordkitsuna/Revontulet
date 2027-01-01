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
    ("plugins/colour/src/colour_ext.rs", "colour"),
    ("crates/revontulet-scripts/src/scripts_ext.rs", "ready-made"),
]

# Written by hand, because a file says them in another way.
BY_HAND = {
    "trim", "crop", "resize", "convert", "set_colour", "splice", "set_pixel_aspect", "set_frame_rate",
    "add_borders",
}

# Choices whose default carries numbers, which a name cannot say.
NOT_BY_NAME = {"Blur", "DfttestRule", "HdrToneCurve"}

# Choices in by_hand.rs, as their variants with numbers have names there.
CHOICES_BY_HAND = {"DescaleKernel", "ResizeKernel"}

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
}

# What comments say for programmers, and what it is for users of files.
REWORDED = {
    "As in `calculate`, numbers go": "Numbers go",
    "`select_every(2, &[0])` keeps": "`select_every 2 0` keeps",
    " For other ways to mix the two, make `over` with `calculate` first.": "",
    "mix the result with the clip, for example with `calculate` of `revontulet-filters`.":
        "mix the result with the clip, for example with `merge`.",
    "`blur` is that of `edge_mask_settings`, and 1 is usual.": "A `blur` of 1 is usual.",
    "The deinterlacer in the example needs to know": "A deinterlacer needs to know",
    "Black is `[16.0, 128.0, 128.0]` for whole numbers in limited range, `[0.0, 128.0, 128.0]` for those "
    "in full range and for floats, and `[0.0; 3]` for RGB.":
        "Black is `16,128,128` for whole numbers in limited range, `0,128,128` for those in full range "
        "and for floats, and `0,0,0` for RGB.",
}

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


def value_name(name):
    return snake(name) if re.fullmatch(r"(?:[A-Z][a-z0-9]*)+", name) else name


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
    structs = {name: fields for name, fields in structs.items() if name in with_default}
    return structs, enums, crates, with_numbers


def main():
    structs, enums, crates, with_numbers = read_sources()
    used_enums, used_types, left_out = set(), {"Clip"}, []
    traits, functions, entries = set(), [], []

    def can_read(kind):
        kind = kind.strip()
        if kind in SIMPLE:
            return True
        if kind in NOT_BY_NAME:
            return False
        if kind in CHOICES_BY_HAND:
            return True
        if kind in enums and kind in crates and enums[kind]:
            used_enums.add(kind)
            return True
        for pattern in (r"Option<(.+)>", r"Vec<(.+)>", r"Range<(.+)>", r"\[(.+); \d+\]"):
            if found := re.fullmatch(pattern, kind):
                return can_read(found[1])
        return False

    for path, group in TRAITS:
        text = (ROOT / path).read_text(encoding="utf-8")
        trait = re.search(r"^pub trait (\w+).*?\{\n(.*?)^\}", text, re.S | re.M)
        methods = re.findall(
            r"((?:^    ///[^\n]*\n)*)^    fn (\w+)\(\s*self,?\s*(.*?)\)\s*-> ([^;{]+);", trait[2], re.S | re.M
        )
        if len(methods) != len(re.findall(r"^    fn ", trait[2], re.M)):
            raise SystemExit(f"not all methods of {trait[1]} can be read")
        for comment, name, arguments, result in methods:
            if name in BY_HAND:
                continue
            describe, apply, call, problems, unexplained = [], [], [], [], []
            for argument in filter(None, (part.strip() for part in re.split(r",\s*(?![^<\[(]*[>\])])", arguments))):
                setting, kind = (part.strip() for part in argument.split(":", 1))
                bare = kind.removeprefix("&")
                if setting == "settings" and bare in structs and bare in crates:
                    used_types.add(bare)
                    describe.append(f"let settings = {bare}::default();")
                    apply.append(f"let mut settings = {bare}::default();")
                    for field, field_kind, field_about in structs[bare]:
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
    ])
    code = "\n".join([
        "//! The steps that follow from the filters. `scripts/gen-workflow-steps.py` writes this",
        "//! file: change that or the filters' comments, not this.", "",
        "use std::ops::Range;", "", *outside, "", *inside, "",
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
