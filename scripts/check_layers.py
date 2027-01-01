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

# What the crates in plugins/ may depend on.
PLUGIN_ALLOWED = {"revontulet-api"}

# Stands for all crates in plugins/ in the table below.
PLUGINS = "plugins/*"

# Crate: the internal crates it may depend on. Tests may use the testkit too.
ALLOWED = {
    "revontulet-api": set(),
    "revontulet-engine": {"revontulet-api", "revontulet-vulkan"},
    "revontulet-demux": set(),
    "revontulet-vulkan": set(),
    "revontulet-source": {"revontulet-api", "revontulet-demux", "revontulet-vulkan"},
    "revontulet-filters": {"revontulet-api"},
    "revontulet": {
        "revontulet-api", "revontulet-engine", "revontulet-demux",
        "revontulet-vulkan", "revontulet-source", "revontulet-filters",
    },
    "revontulet-scripts": {"revontulet-api", "revontulet-filters", PLUGINS},
    "revontulet-workflow": {"revontulet", "revontulet-scripts", PLUGINS},
    "revontulet-web": {"revontulet-workflow"},
    "revontulet-testkit": {"revontulet-api", "revontulet-engine"},
}


def internal(table, workspace):
    """Names of the internal crates in one dependency table. `workspace` is that of the root."""
    names = set()
    for key, spec in table.items():
        if isinstance(spec, dict) and spec.get("workspace"):
            spec = workspace.get(key, spec)
        name = spec.get("package", key) if isinstance(spec, dict) else key
        if name.startswith("revontulet"):
            names.add(name)
    return names


def check(manifest, library, is_plugin, plugins, workspace):
    name = manifest["package"]["name"]
    if not is_plugin and name not in ALLOWED:
        return [f"{name}: not in the layer table"]
    allowed = PLUGIN_ALLOWED if is_plugin else ALLOWED[name]
    if PLUGINS in allowed:
        allowed = allowed | plugins
    problems = []
    tables = [manifest, *manifest.get("target", {}).values()]
    for table in tables:
        for kind, extra in (
            ("dependencies", set()),
            ("build-dependencies", set()),
            ("dev-dependencies", {"revontulet-testkit"}),
        ):
            for found in sorted(internal(table.get(kind, {}), workspace) - allowed - extra):
                problems.append(f"{name}: may not depend on {found} ({kind})")
    if name != UNSAFE_CRATE and "#![forbid(unsafe_code)]" not in library.splitlines():
        problems.append(f"{name}: lib.rs lacks #![forbid(unsafe_code)]")
    return problems


def main():
    manifests = sorted(ROOT.glob("crates/*/Cargo.toml")) + sorted(ROOT.glob("plugins/*/Cargo.toml"))
    parsed = {path: tomllib.loads(path.read_text(encoding="utf-8")) for path in manifests}
    in_plugins = {path for path in manifests if path.parent.parent.name == "plugins"}
    plugins = {parsed[path]["package"]["name"] for path in in_plugins}
    root = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    workspace = root["workspace"]["dependencies"]
    problems = []
    for path in manifests:
        library = (path.parent / "src/lib.rs").read_text(encoding="utf-8")
        problems += check(parsed[path], library, path in in_plugins, plugins, workspace)
    for problem in problems:
        print(f"  - {problem}")
    print(f"layers: {f'{len(problems)} problem(s)' if problems else 'OK'} ({len(manifests)} crates)")
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
