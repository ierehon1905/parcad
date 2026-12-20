#!/usr/bin/env python3
"""Check ParCAD's plugin directories for version, icon, JSON, and skill drift.

Zero dependencies (Python 3 stdlib), runs without building Rust or OpenCASCADE.

Hard invariants (always exit 1 on failure):
  - All plugin manifests, companion MCP configs, marketplace files, and
    packaging/mcpb/server.json.in carry valid JSON objects.
  - Every packaging/*-plugin directory is explicitly classified.
  - Manifests tied to the workspace release match [workspace.package].version
    in Cargo.toml, and crates/parcad-cli/Cargo.toml keeps version.workspace = true.
    (packaging/chatgpt-plugin/plugin.json is intentionally decoupled: OpenAI's
    portal requires a new version per listing change.)
  - Manifest-referenced local paths (icons, logos, skills, mcpServers) exist.
  - Every plugin icon matches app/public/icon-512.png byte-for-byte, and plugins
    mirrored without symlink dereferencing keep a regular file (not a symlink).
  - Shared skills (field-instrument) match packaging/plugin byte-for-byte
    (preserving CRLF/LF).

Tracked migration checks (warnings by default; exit 1 under --strict):
  - Hosted parcad/SKILL.md files stay byte-identical across hosted plugins.
  - SKILL.md files do not unconditionally instruct models to call tools that
    Parcad::with_capability() in crates/parcad-host/src/mcp.rs strips at runtime.

    packaging/check_plugins.py
    packaging/check_plugins.py --strict
"""

from __future__ import annotations

import argparse
import collections
import hashlib
import json
import pathlib
import re
import sys

REPO = pathlib.Path(__file__).resolve().parent.parent
PACKAGING = REPO / "packaging"

WORKSPACE_VERSION_MANIFESTS = [
    "plugin/.claude-plugin/plugin.json",
    "plugin/.codex-plugin/plugin.json",
    "claude-plugin/.claude-plugin/plugin.json",
    "antigravity-plugin/plugin.json",
    "mcpb/manifest.json",
]

# Intentionally decoupled from the workspace release version (see its README).
DECOUPLED_MANIFESTS = [
    "chatgpt-plugin/plugin.json",
]

COMPANION_JSON_FILES = [
    "packaging/plugin/codex.mcp.json",
    "packaging/chatgpt-plugin/mcp.json",
    "packaging/antigravity-plugin/mcp_config.json",
    ".claude-plugin/marketplace.json",
    ".agents/plugins/marketplace.json",
]

TEMPLATE_JSON_FILES = [
    "packaging/mcpb/server.json.in",
]

ICON_SOURCE = REPO / "app/public/icon-512.png"
# (relative path under packaging/, must_be_regular_file)
# tools/publish-claude-plugin.sh uses `rsync -a` without -L, so claude-plugin
# cannot store a symlink.
PLUGIN_ICONS = [
    ("antigravity-plugin/assets/icon.png", False),
    ("chatgpt-plugin/assets/icon.png", False),
    ("claude-plugin/.claude-plugin/icon.png", True),
]

LOCAL_PLUGIN = "plugin"
HOSTED_PLUGINS = [
    "claude-plugin",
    "chatgpt-plugin",
    "antigravity-plugin",
]
SHARED_SKILLS = ["field-instrument"]

SEMVER_RE = re.compile(r"^\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$")
# Matches a conditional qualifier governing the same sentence/clause.
CONDITIONAL_RE = re.compile(
    r"\b(?:when|if)\b(?!\s+(?:no|not|none)\b)[^.!?;]{0,60}\b(?:available|present|enabled|offered|listed)\b",
    re.I,
)
# Matches explicit prohibitions/disclaimers that do not promise the tool exists.
PROHIBITION_RE = re.compile(
    r"\b(?:never|do\s+not|don't|cannot|can't|avoid|without)\b[^.!?;]{0,40}\b(?:call|use|assume|expect)\b",
    re.I,
)
SENTENCE_SPLIT_RE = re.compile(r"(?:\n\s*\n|(?<=[.!?;])\s+)")


def read_utf8(path: pathlib.Path, errors: list[str], label: str) -> str | None:
    try:
        with path.open("r", encoding="utf-8", newline="") as handle:
            return handle.read()
    except (OSError, UnicodeDecodeError) as exc:
        errors.append(f"could not read {label}: {exc}")
        return None


def read_json_object(path: pathlib.Path, errors: list[str], label: str) -> dict | None:
    if not path.is_file():
        errors.append(f"missing JSON file: {label}")
        return None
    text = read_utf8(path, errors, label)
    if text is None:
        return None
    try:
        data = json.loads(text)
    except json.JSONDecodeError as exc:
        errors.append(f"invalid JSON in {label}: {exc}")
        return None
    if not isinstance(data, dict):
        errors.append(f"expected JSON object in {label}, got {type(data).__name__}")
        return None
    return data


def workspace_version(errors: list[str]) -> str | None:
    cargo_toml = REPO / "Cargo.toml"
    if not cargo_toml.is_file():
        errors.append("missing Cargo.toml")
        return None
    try:
        import tomllib  # Python 3.11+

        data = tomllib.loads(cargo_toml.read_text(encoding="utf-8"))
        version = data.get("workspace", {}).get("package", {}).get("version")
        if isinstance(version, str) and version.strip():
            return version
        errors.append("missing [workspace.package].version in Cargo.toml")
        return None
    except ImportError:
        pass
    except (OSError, ValueError) as exc:
        errors.append(f"could not parse Cargo.toml: {exc}")
        return None

    text = read_utf8(cargo_toml, errors, "Cargo.toml")
    if text is None:
        return None
    in_workspace_pkg = False
    for line in text.splitlines():
        code = line.split("#", 1)[0].strip()
        if code.startswith("[") and code.endswith("]"):
            section = code[1:-1].strip()
            in_workspace_pkg = section == "workspace.package"
            continue
        if in_workspace_pkg:
            match = re.match(r'^version\s*=\s*["\']([^"\']+)["\']$', code)
            if match:
                return match.group(1)
    errors.append("could not find [workspace.package].version in Cargo.toml")
    return None


def check_cli_uses_workspace_version(errors: list[str]) -> None:
    cli_toml = REPO / "crates/parcad-cli/Cargo.toml"
    if not cli_toml.is_file():
        errors.append("missing crates/parcad-cli/Cargo.toml")
        return
    try:
        import tomllib  # Python 3.11+

        data = tomllib.loads(cli_toml.read_text(encoding="utf-8"))
        version = data.get("package", {}).get("version")
        if not (isinstance(version, dict) and version.get("workspace") is True):
            errors.append("crates/parcad-cli/Cargo.toml should use version.workspace = true")
        return
    except ImportError:
        pass
    except (OSError, ValueError) as exc:
        errors.append(f"could not parse crates/parcad-cli/Cargo.toml: {exc}")
        return

    text = read_utf8(cli_toml, errors, "crates/parcad-cli/Cargo.toml")
    if text is None:
        return
    in_pkg = False
    for line in text.splitlines():
        code = line.split("#", 1)[0].strip()
        if code.startswith("[") and code.endswith("]"):
            in_pkg = code[1:-1].strip() == "package"
            continue
        if in_pkg and re.match(r"^version\.workspace\s*=\s*true$", code):
            return
    errors.append("crates/parcad-cli/Cargo.toml should use version.workspace = true")


def sha256(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def check_plugin_dirs_classified(errors: list[str]) -> None:
    known = {LOCAL_PLUGIN, *HOSTED_PLUGINS}
    for entry in sorted(PACKAGING.iterdir()):
        if not entry.is_dir():
            continue
        if entry.name == LOCAL_PLUGIN or entry.name.endswith("-plugin"):
            if entry.name not in known:
                errors.append(
                    f"unclassified plugin directory packaging/{entry.name}: "
                    f"add it to packaging/check_plugins.py"
                )


def check_ref_exists(base: pathlib.Path, value: object, label: str, errors: list[str]) -> None:
    if not isinstance(value, str) or not value.strip():
        return
    target = base / value
    if not target.exists():
        errors.append(f"broken local path reference in {label}: {value!r}")


def check_manifests(expected: str | None, errors: list[str]) -> None:
    loaded: dict[str, dict] = {}
    for rel in WORKSPACE_VERSION_MANIFESTS:
        data = read_json_object(PACKAGING / rel, errors, f"packaging/{rel}")
        if data is None:
            continue
        loaded[rel] = data
        if expected is not None:
            actual = data.get("version")
            if actual != expected:
                errors.append(
                    f"version drift in packaging/{rel}: expected {expected!r}, got {actual!r}"
                )

    for rel in DECOUPLED_MANIFESTS:
        data = read_json_object(PACKAGING / rel, errors, f"packaging/{rel}")
        if data is None:
            continue
        loaded[rel] = data
        actual = data.get("version")
        if not isinstance(actual, str) or not SEMVER_RE.match(actual):
            errors.append(
                f"invalid semver version in packaging/{rel}: {actual!r}"
            )

    for rel in COMPANION_JSON_FILES:
        read_json_object(REPO / rel, errors, rel)

    for rel in TEMPLATE_JSON_FILES:
        path = REPO / rel
        if not path.is_file():
            errors.append(f"missing template JSON: {rel}")
            continue
        text = read_utf8(path, errors, rel)
        if text is None:
            continue
        filled = re.sub(r"\{\{[^}]+\}\}", "0.0.0", text)
        try:
            data = json.loads(filled)
        except json.JSONDecodeError as exc:
            errors.append(f"invalid template JSON in {rel}: {exc}")
            continue
        if not isinstance(data, dict):
            errors.append(f"expected JSON object in {rel}, got {type(data).__name__}")

    # Verify local path references inside plugin manifests.
    if (d := loaded.get("antigravity-plugin/plugin.json")):
        check_ref_exists(PACKAGING / "antigravity-plugin", d.get("logo"), "antigravity-plugin/plugin.json logo", errors)
    if (d := loaded.get("claude-plugin/.claude-plugin/plugin.json")):
        check_ref_exists(PACKAGING / "claude-plugin", d.get("icon"), "claude-plugin/.claude-plugin/plugin.json icon", errors)
    if (d := loaded.get("chatgpt-plugin/plugin.json")):
        iface = d.get("extensions", {}).get("com.openai", {}).get("interface", {})
        if isinstance(iface, dict):
            for field in ("logo", "composerIcon"):
                check_ref_exists(PACKAGING / "chatgpt-plugin", iface.get(field), f"chatgpt-plugin/plugin.json interface.{field}", errors)
    if (d := loaded.get("plugin/.codex-plugin/plugin.json")):
        for field in ("skills", "mcpServers"):
            check_ref_exists(PACKAGING / "plugin", d.get(field), f"plugin/.codex-plugin/plugin.json {field}", errors)


def check_icons(errors: list[str]) -> None:
    if not ICON_SOURCE.is_file():
        errors.append(f"missing icon source: {ICON_SOURCE.relative_to(REPO)}")
        return
    expected = sha256(ICON_SOURCE)
    for rel, must_be_regular in PLUGIN_ICONS:
        path = PACKAGING / rel
        if path.is_symlink() and not path.exists():
            errors.append(f"dangling symlink for icon: packaging/{rel}")
            continue
        if must_be_regular and path.is_symlink():
            errors.append(
                f"icon packaging/{rel} must be a regular file (mirrored without symlink dereferencing)"
            )
            continue
        if not path.is_file():
            errors.append(f"missing icon file: packaging/{rel}")
            continue
        actual = sha256(path)
        if actual != expected:
            size = path.stat().st_size
            hint = " (possible unmaterialized symlink on Windows?)" if size < 128 else ""
            errors.append(
                f"icon drift in packaging/{rel}: sha256 {actual[:12]} != {expected[:12]}{hint}"
            )


def check_shared_skills(errors: list[str]) -> None:
    for skill in SHARED_SKILLS:
        source_path = PACKAGING / LOCAL_PLUGIN / "skills" / skill / "SKILL.md"
        if not source_path.is_file():
            errors.append(f"missing shared skill source: {source_path.relative_to(REPO)}")
            continue
        expected = source_path.read_bytes()
        for plugin in HOSTED_PLUGINS:
            target_path = PACKAGING / plugin / "skills" / skill / "SKILL.md"
            if not target_path.is_file():
                errors.append(f"missing shared skill copy: {target_path.relative_to(REPO)}")
                continue
            if target_path.read_bytes() != expected:
                errors.append(
                    f"shared skill drift: packaging/{plugin}/skills/{skill}/SKILL.md "
                    f"differs from packaging/{LOCAL_PLUGIN}/skills/{skill}/SKILL.md"
                )


def check_hosted_parcad_skills(warnings: list[str]) -> None:
    groups: dict[bytes, list[str]] = collections.defaultdict(list)
    for plugin in HOSTED_PLUGINS:
        path = PACKAGING / plugin / "skills/parcad/SKILL.md"
        if not path.is_file():
            warnings.append(f"missing hosted skill: packaging/{plugin}/skills/parcad/SKILL.md")
            continue
        groups[path.read_bytes()].append(plugin)

    if len(groups) <= 1:
        return
    # Treat the largest matching group as the majority copy; report minority copies.
    ranked = sorted(groups.items(), key=lambda item: (-len(item[1]), item[1][0]))
    majority = ", ".join(ranked[0][1])
    for _, plugins in ranked[1:]:
        for plugin in plugins:
            warnings.append(
                f"hosted parcad skill drift: packaging/{plugin}/skills/parcad/SKILL.md "
                f"differs from [{majority}]"
            )


def parse_runtime_gated_tools(errors: list[str]) -> tuple[set[str], set[str]]:
    """Return (hosted_gated_tools, local_gated_tools) from crates/parcad-host/src/mcp.rs."""
    mcp_rs = REPO / "crates/parcad-host/src/mcp.rs"
    text = read_utf8(mcp_rs, errors, "crates/parcad-host/src/mcp.rs")
    if text is None:
        return set(), set()

    def const_list(name: str) -> set[str]:
        match = re.search(rf"const\s+{name}\s*:\s*&\[&str\]\s*=\s*&\[([^\]]*)\];", text)
        if not match:
            errors.append(f"could not find {name} in crates/parcad-host/src/mcp.rs")
            return set()
        return set(re.findall(r'"([^"]+)"', match.group(1)))

    only_local = const_list("ONLY_ON_YOUR_MACHINE")
    only_edge = const_list("ONLY_BEHIND_AN_EDGE")
    removed_direct = set(re.findall(r'self\.tool_router\.map\.remove\("([^"]+)"\)', text))

    hosted_gated = only_local | only_edge | removed_direct
    local_gated = only_edge | removed_direct
    return hosted_gated, local_gated


def check_runtime_gated_tool_mentions(
    hosted_gated: set[str],
    local_gated: set[str],
    warnings: list[str],
) -> None:
    for plugin in [LOCAL_PLUGIN, *HOSTED_PLUGINS]:
        skills_dir = PACKAGING / plugin / "skills"
        if not skills_dir.is_dir():
            warnings.append(f"missing skills directory: packaging/{plugin}/skills")
            continue
        gated = local_gated if plugin == LOCAL_PLUGIN else hosted_gated
        for skill_file in sorted(skills_dir.rglob("SKILL.md")):
            try:
                with skill_file.open("r", encoding="utf-8", newline="") as handle:
                    text = handle.read()
            except (OSError, UnicodeDecodeError) as exc:
                warnings.append(f"could not read {skill_file.relative_to(REPO)}: {exc}")
                continue
            rel = skill_file.relative_to(REPO)
            # Split into sentences/paragraphs so qualifiers in the next paragraph
            # never silence an unconditional instruction.
            offset = 0
            for chunk in SENTENCE_SPLIT_RE.split(text):
                start = text.find(chunk, offset)
                offset = start + len(chunk)
                line_no = text.count("\n", 0, start) + 1
                normalized = " ".join(chunk.split())
                for tool in sorted(gated):
                    if not re.search(rf"\b{re.escape(tool)}\b", normalized):
                        continue
                    if CONDITIONAL_RE.search(normalized) or PROHIBITION_RE.search(normalized):
                        continue
                    warnings.append(
                        f"{rel}:{line_no}: unconditional reference to runtime-gated tool `{tool}`"
                    )


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--strict",
        action="store_true",
        help="fail (exit 1) on tracked migration warnings as well as hard errors",
    )
    args = parser.parse_args()

    errors: list[str] = []
    warnings: list[str] = []

    expected = workspace_version(errors)
    check_cli_uses_workspace_version(errors)
    check_plugin_dirs_classified(errors)
    check_manifests(expected, errors)
    check_icons(errors)
    check_shared_skills(errors)
    check_hosted_parcad_skills(warnings)
    hosted_gated, local_gated = parse_runtime_gated_tools(errors)
    check_runtime_gated_tool_mentions(hosted_gated, local_gated, warnings)

    for msg in errors:
        print(f"ERROR: {msg}", file=sys.stderr)
    for msg in warnings:
        print(f"WARN:  {msg}", file=sys.stderr)

    label = expected if expected is not None else "unknown"
    if not errors and not warnings:
        print(f"ok: all plugin checks passed (workspace version {label})")
    else:
        print(
            f"summary: {len(errors)} error(s), {len(warnings)} warning(s) "
            f"(workspace version {label})",
            file=sys.stderr,
        )

    if errors or (args.strict and warnings):
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
