#!/usr/bin/env bash
#
# Generate Keep-a-Changelog entries and GitHub Release notes from git history
# and structural capability diffs (Tauri commands, MCP tools, views, skills).
#
# Usage:
#   ./scripts/generate-changelog.sh --init
#   ./scripts/generate-changelog.sh --update-changelog --version 0.4.0
#   ./scripts/generate-changelog.sh --release-notes --tag v0.4.0 --output release-notes.md
#   ./scripts/generate-changelog.sh --preview --base A --head B

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

MODE=""
VERSION=""
TAG=""
OUTPUT=""
BASE_REF=""
HEAD_REF="HEAD"

while [ "$#" -gt 0 ]; do
    case "$1" in
        --init)
            MODE="init"
            shift
            ;;
        --update-changelog)
            MODE="update"
            shift
            ;;
        --release-notes)
            MODE="release-notes"
            shift
            ;;
        --preview)
            MODE="preview"
            shift
            ;;
        --version)
            VERSION="${2:-}"
            shift 2
            ;;
        --tag)
            TAG="${2:-}"
            shift 2
            ;;
        --output)
            OUTPUT="${2:-}"
            shift 2
            ;;
        --base)
            BASE_REF="${2:-}"
            shift 2
            ;;
        --head)
            HEAD_REF="${2:-}"
            shift 2
            ;;
        -h|--help)
            sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "error: unknown argument '$1'" >&2
            exit 2
            ;;
    esac
done

if [ -z "$MODE" ]; then
    echo "error: specify one of --init, --update-changelog, --release-notes, or --preview" >&2
    exit 2
fi

python3 - "$MODE" "$VERSION" "$TAG" "$OUTPUT" "$BASE_REF" "$HEAD_REF" <<'PY'
import datetime
import os
import re
import subprocess
import sys

mode, version, tag, output, base_ref, head_ref = sys.argv[1:7]
ZERO_SHA = "0" * 40


def git(*args: str) -> str:
    return subprocess.check_output(["git", *args], text=True, stderr=subprocess.DEVNULL).strip()


def git_ok(*args: str) -> bool:
    try:
        subprocess.check_call(
            ["git", *args],
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
        )
        return True
    except subprocess.CalledProcessError:
        return False


def repo_https_url() -> str:
    try:
        url = git("config", "--get", "remote.origin.url")
    except subprocess.CalledProcessError:
        return "https://github.com/ArkhiMuttaqina/thinkpro-vantage"
    url = url.strip()
    if url.startswith("git@github.com:"):
        url = "https://github.com/" + url[len("git@github.com:") :]
    if url.endswith(".git"):
        url = url[:-4]
    if url.startswith("http://") or url.startswith("https://"):
        return url
    return "https://github.com/ArkhiMuttaqina/thinkpro-vantage"


REPO_URL = repo_https_url()


def all_version_tags() -> list[str]:
    try:
        raw = git("tag", "-l", "v*", "--sort=-v:refname")
    except subprocess.CalledProcessError:
        return []
    return [t.strip() for t in raw.splitlines() if t.strip()]


def tag_date(t: str) -> str:
    try:
        return git("log", "-1", "--format=%cs", t)
    except subprocess.CalledProcessError:
        return datetime.date.today().isoformat()


def ref_exists(ref: str) -> bool:
    return bool(ref) and ref != ZERO_SHA and git_ok("cat-file", "-e", f"{ref}^{{commit}}")


def read_at(ref: str, path: str, working: bool = False) -> str:
    if working:
        try:
            with open(path, encoding="utf-8") as fh:
                return fh.read()
        except OSError:
            return ""
    try:
        return git("show", f"{ref}:{path}")
    except subprocess.CalledProcessError:
        return ""


def extract_handlers(ref: str, working: bool = False) -> set[str]:
    src = read_at(ref, "src-tauri/src/lib.rs", working)
    m = re.search(r"generate_handler!\[(.*?)\]", src, re.S)
    if not m:
        return set()
    items = set()
    for raw in m.group(1).splitlines():
        clean = raw.split("//")[0].strip().rstrip(",")
        if clean:
            items.add(clean)
    return items


def extract_mcp_tools(ref: str, working: bool = False) -> set[str]:
    src = read_at(ref, "src-tauri/src/mcp.rs", working)
    tools = set()
    saw_tool = False
    for line in src.splitlines():
        if "#[tool(" in line:
            saw_tool = True
        elif saw_tool and (m := re.search(r"\bfn\s+([a-zA-Z0-9_]+)\s*\(", line)):
            tools.add(m.group(1))
            saw_tool = False
    return tools


def extract_views(ref: str, working: bool = False) -> set[str]:
    src = read_at(ref, "src/js/views/registry.js", working)
    return set(re.findall(r"id:\s*'([^']+)'", src))


def detect_capabilities(base: str | None, head: str, working: bool = False) -> list[str]:
    if not base or not ref_exists(base):
        return []
    notes: list[str] = []

    new_tools = sorted(extract_mcp_tools(head, working) - extract_mcp_tools(base))
    rem_tools = sorted(extract_mcp_tools(base) - extract_mcp_tools(head, working))
    if new_tools:
        notes.append(f"New MCP tools ({len(new_tools)}): " + ", ".join(f"`{t}`" for t in new_tools))
    if rem_tools:
        notes.append(f"Removed/renamed MCP tools: " + ", ".join(f"`{t}`" for t in rem_tools))

    new_cmds = sorted(extract_handlers(head, working) - extract_handlers(base))
    rem_cmds = sorted(extract_handlers(base) - extract_handlers(head, working))
    if new_cmds:
        notes.append("New Tauri commands: " + ", ".join(f"`{c}`" for c in new_cmds))
    if rem_cmds:
        notes.append("Removed/renamed Tauri commands: " + ", ".join(f"`{c}`" for c in rem_cmds))

    new_views = sorted(extract_views(head, working) - extract_views(base))
    if new_views:
        notes.append("New UI views: " + ", ".join(f"`{v}`" for v in new_views))

    return notes


COMMIT_RE = re.compile(r"^(?P<type>[a-zA-Z]+)(?:\((?P<scope>[^)]+)\))?(?P<bang>!)?:\s*(?P<desc>.+)$")
BUMP_RE = re.compile(r"^chore(\([^)]+\))?:\s*bump (?:version )?to v?\d+\.\d+\.\d+", re.I)


def collect_commits(base: str | None, head: str) -> list[tuple[str, str, str]]:
    if not ref_exists(head):
        return []
    rev_range = f"{base}..{head}" if base and ref_exists(base) else head
    try:
        raw = git("log", "--no-merges", "--format=%H\x1f%s\x1f%b\x1e", rev_range)
    except subprocess.CalledProcessError:
        return []
    out = []
    for rec in raw.split("\x1e"):
        rec = rec.strip()
        if not rec:
            continue
        parts = rec.split("\x1f")
        sha = parts[0].strip()
        subject = parts[1].strip() if len(parts) > 1 else ""
        body = parts[2].strip() if len(parts) > 2 else ""
        if not subject or BUMP_RE.match(subject):
            continue
        out.append((sha, subject, body))
    return out


def format_section_body(
    base: str | None,
    head: str,
    compare_from: str | None = None,
    compare_to: str | None = None,
    include_working: bool = False,
) -> str:
    commits = collect_commits(base, head)
    caps = detect_capabilities(base, head, working=include_working)

    buckets: dict[str, list[str]] = {
        "Breaking Changes": [],
        "Features": [],
        "Bug Fixes": [],
        "Performance & Refactoring": [],
        "Documentation": [],
        "Security & Maintenance": [],
    }

    for sha, subject, body in commits:
        short = sha[:7]
        link = f"([{short}]({REPO_URL}/commit/{sha}))"
        m = COMMIT_RE.match(subject)
        is_breaking = "BREAKING CHANGE:" in body or (m and m.group("bang") == "!")

        if m:
            ctype = m.group("type").lower()
            scope = m.group("scope")
            desc = m.group("desc").strip()
            prefix = f"**{scope}:** " if scope else ""
            bullet = f"- {prefix}{desc} {link}"
        else:
            ctype = ""
            bullet = f"- {subject} {link}"

        if is_breaking:
            buckets["Breaking Changes"].append(bullet)
        elif ctype == "feat":
            buckets["Features"].append(bullet)
        elif ctype == "fix":
            buckets["Bug Fixes"].append(bullet)
        elif ctype in ("perf", "refactor"):
            buckets["Performance & Refactoring"].append(bullet)
        elif ctype == "docs":
            buckets["Documentation"].append(bullet)
        elif ctype in ("chore", "ci", "build", "test", "style", "security"):
            buckets["Security & Maintenance"].append(bullet)
        else:
            # Non-conventional subjects: infer from verb or fall into Features/Maintenance.
            lowered = subject.lower()
            if lowered.startswith(("fix", "repair", "resolve", "prevent", "correct")):
                buckets["Bug Fixes"].append(bullet)
            elif lowered.startswith(("add", "implement", "support", "introduce", "enable", "detect")):
                buckets["Features"].append(bullet)
            elif lowered.startswith(("document", "update readme", "docs")):
                buckets["Documentation"].append(bullet)
            else:
                buckets["Security & Maintenance"].append(bullet)

    lines: list[str] = []
    if caps:
        lines.append("### Highlights & Capabilities")
        lines.append("")
        for c in caps:
            lines.append(f"- {c}")
        lines.append("")

    for heading, items in buckets.items():
        if not items:
            continue
        lines.append(f"### {heading}")
        lines.append("")
        lines.extend(items)
        lines.append("")

    if not commits and not caps:
        lines.append("- Maintenance and release packaging updates.")
        lines.append("")

    if compare_from and compare_to:
        lines.append(
            f"**Full Changelog:** [{compare_from}...{compare_to}]({REPO_URL}/compare/{compare_from}...{compare_to})"
        )
        lines.append("")

    return "\n".join(lines).rstrip() + "\n"


CHANGELOG_HEADER = """# Changelog

All notable changes to **ThinkPro Vantage** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) (while pre-1.0, breaking changes and new features bump the minor version).
"""


def render_full_changelog(tags: list[str], extra_release: tuple[str, str, str] | None = None) -> str:
    # tags is newest -> oldest
    parts = [CHANGELOG_HEADER.rstrip(), ""]

    newest_tag = tags[0] if tags else None
    if extra_release:
        ver, date_str, body = extra_release
        parts.append("## [Unreleased]")
        parts.append("")
        parts.append(f"## [{ver}] - {date_str}")
        parts.append("")
        parts.append(body.rstrip())
        parts.append("")
    else:
        unreleased_body = format_section_body(newest_tag, "HEAD", include_working=True)
        parts.append("## [Unreleased]")
        parts.append("")
        if newest_tag is None or collect_commits(newest_tag, "HEAD") or detect_capabilities(newest_tag, "HEAD", working=True):
            parts.append(unreleased_body.rstrip())
            parts.append("")

    for idx, cur_tag in enumerate(tags):
        prev_tag = tags[idx + 1] if idx + 1 < len(tags) else None
        if extra_release and cur_tag.lstrip("v") == extra_release[0]:
            continue
        label = cur_tag.lstrip("v")
        date_str = tag_date(cur_tag)
        body = format_section_body(prev_tag, cur_tag, compare_from=prev_tag, compare_to=cur_tag)
        parts.append(f"## [{label}] - {date_str}")
        parts.append("")
        parts.append(body.rstrip())
        parts.append("")

    return "\n".join(parts).rstrip() + "\n"


def update_existing_changelog(ver: str) -> str:
    clean_ver = ver.lstrip("v")
    tags = all_version_tags()
    # Exclude the target tag itself if it already exists, so prev_tag is the prior release.
    prior_tags = [t for t in tags if t.lstrip("v") != clean_ver]
    prev_tag = prior_tags[0] if prior_tags else None
    today = datetime.date.today().isoformat()
    target_tag = f"v{clean_ver}"
    body = format_section_body(
        prev_tag,
        "HEAD",
        compare_from=prev_tag,
        compare_to=target_tag if prev_tag else None,
        include_working=True,
    )

    if not os.path.exists("CHANGELOG.md"):
        return render_full_changelog(prior_tags, extra_release=(clean_ver, today, body))

    with open("CHANGELOG.md", encoding="utf-8") as fh:
        existing = fh.read()

    # Remove existing section for this version if re-running bump-version.
    sec_re = re.compile(
        rf"^## \[{re.escape(clean_ver)}\][^\n]*\n.*?(?=^## \[|\Z)",
        re.M | re.S,
    )
    existing = sec_re.sub("", existing)

    new_section = f"## [{clean_ver}] - {today}\n\n{body.rstrip()}\n\n"

    unrel_re = re.compile(r"^## \[Unreleased\][^\n]*\n.*?(?=^## \[|\Z)", re.M | re.S)
    if unrel_re.search(existing):
        updated = unrel_re.sub(f"## [Unreleased]\n\n{new_section}", existing, count=1)
    else:
        first_ver = re.search(r"^## \[", existing, re.M)
        if first_ver:
            idx = first_ver.start()
            updated = existing[:idx] + f"## [Unreleased]\n\n{new_section}" + existing[idx:]
        else:
            updated = existing.rstrip() + f"\n\n## [Unreleased]\n\n{new_section}"

    # Collapse 3+ blank lines cleanly.
    updated = re.sub(r"\n{3,}", "\n\n", updated).rstrip() + "\n"
    return updated


if mode == "init":
    content = render_full_changelog(all_version_tags())
    with open("CHANGELOG.md", "w", encoding="utf-8") as fh:
        fh.write(content)
    print("Generated CHANGELOG.md")

elif mode == "update":
    if not version:
        raise SystemExit("error: --version is required with --update-changelog")
    content = update_existing_changelog(version)
    with open("CHANGELOG.md", "w", encoding="utf-8") as fh:
        fh.write(content)
    print(f"Updated CHANGELOG.md for {version.lstrip('v')}")

elif mode == "release-notes":
    target = tag or (all_version_tags()[0] if all_version_tags() else "HEAD")
    clean_ver = target.lstrip("v")
    tags = all_version_tags()
    if target in tags:
        idx = tags.index(target)
        prev_tag = tags[idx + 1] if idx + 1 < len(tags) else None
    else:
        prev_tag = tags[0] if tags else None

    body = format_section_body(
        prev_tag,
        target if ref_exists(target) else "HEAD",
        compare_from=prev_tag,
        compare_to=target if ref_exists(target) and prev_tag else None,
    )
    notes = f"## ThinkPro Vantage {target}\n\n{body}"
    if output:
        with open(output, "w", encoding="utf-8") as fh:
            fh.write(notes)
        print(f"Wrote release notes for {target} to {output}")
    else:
        print(notes, end="")

elif mode == "preview":
    tags = all_version_tags()
    base = base_ref if ref_exists(base_ref) else (tags[0] if tags else None)
    head = head_ref if ref_exists(head_ref) else "HEAD"
    working = (base == head) and bool(git("status", "--porcelain"))
    body = format_section_body(base, head, include_working=working)
    if output:
        with open(output, "w", encoding="utf-8") as fh:
            fh.write(body)
    else:
        print(body, end="")
PY
