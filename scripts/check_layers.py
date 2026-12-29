#!/usr/bin/env python3
"""Checks that crates depend only on the layers below them.

Every crate except revontulet-vulkan must also forbid unsafe code itself,
because the workspace lint is only "deny" (docs/decisions/0002). Needs Python
3.11 or newer. Exit code 1 means a problem.
"""
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
UNSAFE_CRATE = "revontulet-vulkan"

# Crate: the internal crates it may depend on. Tests may use the testkit too.
ALLOWED = {
    "revontulet-api": set(),
    "revontulet-engine": {"revontulet-api"},
    "revontulet-demux": set(),
    "revontulet-vulkan": set(),
    "revontulet-source": {"revontulet-api", "revontulet-demux", "revontulet-vulkan"},
    "revontulet-filters": {"revontulet-api"},
    "revontulet": {
        "revontulet-api", "revontulet-engine", "revontulet-demux",
        "revontulet-vulkan", "revontulet-source", "revontulet-filters",
    },
    "revontulet-testkit": {"revontulet-api", "revontulet-engine"},
}


def internal(table):
    """Names of the internal crates in one dependency table."""
    names = set()
    for key, spec in table.items():
        name = spec.get("package", key) if isinstance(spec, dict) else key
        if name.startswith("revontulet"):
            names.add(name)
    return names


def check(manifest, library):
    name = manifest["package"]["name"]
    if name not in ALLOWED:
        return [f"{name}: not in the layer table"]
    problems = []
    tables = [manifest, *manifest.get("target", {}).values()]
    for table in tables:
        for kind, extra in (
            ("dependencies", set()),
            ("build-dependencies", set()),
            ("dev-dependencies", {"revontulet-testkit"}),
        ):
            for found in sorted(internal(table.get(kind, {})) - ALLOWED[name] - extra):
                problems.append(f"{name}: may not depend on {found} ({kind})")
    if name != UNSAFE_CRATE and "#![forbid(unsafe_code)]" not in library.splitlines():
        problems.append(f"{name}: lib.rs lacks #![forbid(unsafe_code)]")
    return problems


def main():
    manifests = sorted((ROOT / "crates").glob("*/Cargo.toml"))
    problems = []
    for path in manifests:
        library = (path.parent / "src/lib.rs").read_text(encoding="utf-8")
        problems += check(tomllib.loads(path.read_text(encoding="utf-8")), library)
    for problem in problems:
        print(f"  - {problem}")
    print(f"layers: {f'{len(problems)} problem(s)' if problems else 'OK'} ({len(manifests)} crates)")
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
