#!/usr/bin/env bash
#
# Detect whether a commit range introduces MAJOR, MINOR, or PATCH changes
# according to .agents/rules/versioning.md, and verify whether the project
# version in package.json was bumped appropriately.
#
# Usage:
#   ./scripts/detect-version-bump.sh                  # inspect vs origin/main (or HEAD~1)
#   ./scripts/detect-version-bump.sh --enforce        # exit 1 if MAJOR/MINOR lacks a bump
#   ./scripts/detect-version-bump.sh --base A --head B
#   ./scripts/detect-version-bump.sh --pre-push       # read ref updates from git hook stdin

set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")/.."

ENFORCE=0
PRE_PUSH=0
WORKING=0
BASE_REF=""
HEAD_REF="HEAD"
TARGET_BRANCH=""

while [ "$#" -gt 0 ]; do
    case "$1" in
        --enforce)
            ENFORCE=1
            shift
            ;;
        --pre-push)
            PRE_PUSH=1
            shift
            ;;
        --working)
            WORKING=1
            shift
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
            sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'
            exit 0
            ;;
        *)
            echo "error: unknown argument '$1'" >&2
            exit 2
            ;;
    esac
done

ZERO_SHA="0000000000000000000000000000000000000000"

resolve_default_base() {
    if git rev-parse --verify --quiet origin/main >/dev/null; then
        git merge-base origin/main "$HEAD_REF" 2>/dev/null || git rev-parse origin/main
    elif git rev-parse --verify --quiet "${HEAD_REF}~1" >/dev/null; then
        git rev-parse "${HEAD_REF}~1"
    else
        echo ""
    fi
}

run_detection() {
    local base="$1"
    local head="$2"
    local enforce_mode="$3"
    local branch_label="${4:-}"

    if [ -z "$base" ] || [ "$base" = "$ZERO_SHA" ]; then
        echo "version-detect: no base commit to diff against (initial push or shallow clone); skipping diff analysis."
        return 0
    fi

    if ! git cat-file -e "${base}^{commit}" 2>/dev/null || ! git cat-file -e "${head}^{commit}" 2>/dev/null; then
        echo "version-detect: base ($base) or head ($head) commit unavailable locally; skipping diff analysis."
        return 0
    fi

    if [ "$base" = "$head" ] && [ "$WORKING" -eq 0 ]; then
        echo "version-detect: no new commits in ${base}..${head}."
        return 0
    fi

    local base_ver head_ver
    base_ver=$(git show "${base}:package.json" 2>/dev/null | jq -r '.version // empty' || true)
    if [ "$WORKING" -eq 1 ]; then
        head_ver=$(jq -r '.version' package.json)
    else
        head_ver=$(git show "${head}:package.json" 2>/dev/null | jq -r '.version // empty' || true)
        if [ -z "$head_ver" ]; then
            head_ver=$(jq -r '.version' package.json)
        fi
    fi
    if [ -z "$base_ver" ]; then
        base_ver="$head_ver"
    fi

    python3 - "$base" "$head" "$base_ver" "$head_ver" "$enforce_mode" "$branch_label" "$WORKING" <<'PY'
import os
import re
import subprocess
import sys

base, head, base_ver, head_ver, enforce_str, branch_label, working_str = sys.argv[1:8]
enforce = enforce_str == "1"
working = working_str == "1"


def git(*args: str) -> str:
    return subprocess.check_output(["git", *args], text=True, stderr=subprocess.DEVNULL)


def read_at(ref: str, path: str, is_working: bool = False) -> str:
    if is_working:
        try:
            with open(path, encoding="utf-8") as fh:
                return fh.read()
        except OSError:
            return ""
    try:
        return git("show", f"{ref}:{path}")
    except subprocess.CalledProcessError:
        return ""


def parse_semver(v: str) -> tuple[int, int, int]:
    m = re.match(r"^(\d+)\.(\d+)\.(\d+)$", v.strip())
    if not m:
        return (0, 0, 0)
    return (int(m.group(1)), int(m.group(2)), int(m.group(3)))


commits = "" if working else git("log", "--format=%s%n%b", f"{base}..{head}")
diff_range = [base] if working else [f"{base}..{head}"]
diff_files_raw = git("diff", "--name-status", *diff_range)

major_reasons: list[str] = []
minor_reasons: list[str] = []

# 1. Commit message signals (Conventional Commits)
for line in commits.splitlines():
    stripped = line.strip()
    if not stripped:
        continue
    if re.match(r"^[a-z]+(\([^)]+\))?!:", stripped) or "BREAKING CHANGE:" in stripped:
        major_reasons.append(f"commit signals breaking change: {stripped[:90]}")
    elif re.match(r"^feat(\([^)]+\))?:", stripped):
        minor_reasons.append(f"feat commit: {stripped[:90]}")

# 2. File-level signals (new views, skills, rules, backend modules)
added_files = []
deleted_files = []
for entry in diff_files_raw.splitlines():
    parts = entry.split("\t")
    if len(parts) < 2:
        continue
    status, path = parts[0], parts[-1]
    if status.startswith("A"):
        added_files.append(path)
    elif status.startswith("D"):
        deleted_files.append(path)

# Also include untracked files in working-tree mode so newly created skills/rules/views count.
if working:
    untracked = git("ls-files", "--others", "--exclude-standard")
    for path in untracked.splitlines():
        path = path.strip()
        if path:
            added_files.append(path)
    if os.path.exists(".agents"):
        for root, _, files in os.walk(".agents"):
            for fname in files:
                rel = os.path.join(root, fname).replace("\\", "/")
                if rel not in added_files:
                    added_files.append(rel)

for path in added_files:
    if path.startswith("src/templates/views/") and path.endswith(".html"):
        minor_reasons.append(f"added frontend view template: {path}")
    elif path.startswith(".agents/skills/") and path.endswith("/SKILL.md"):
        minor_reasons.append(f"added agent skill: {path}")
    elif path.startswith(".agents/rules/") and path.endswith(".md"):
        minor_reasons.append(f"added agent rule: {path}")

for path in deleted_files:
    if path.startswith("src/templates/views/") and path.endswith(".html"):
        major_reasons.append(f"removed frontend view template: {path}")
    elif path.startswith(".agents/skills/") and path.endswith("/SKILL.md"):
        major_reasons.append(f"removed agent skill: {path}")


def diff_file_lines(path: str) -> tuple[list[str], list[str]]:
    try:
        patch = git("diff", "-U0", *diff_range, "--", path)
    except subprocess.CalledProcessError:
        return [], []
    added, removed = [], []
    for line in patch.splitlines():
        if line.startswith("+++") or line.startswith("---"):
            continue
        if line.startswith("+"):
            added.append(line[1:])
        elif line.startswith("-"):
            removed.append(line[1:])
    return added, removed


# 3. Rust Tauri commands & modules in src-tauri/src/lib.rs
lib_add, lib_rem = diff_file_lines("src-tauri/src/lib.rs")
cmd_re = re.compile(r"^\s*([a-zA-Z0-9_:]+),\s*$")
mod_re = re.compile(r"^\s*(?:pub\s+)?mod\s+([a-zA-Z0-9_]+);")

for line in lib_add:
    if m := mod_re.match(line):
        minor_reasons.append(f"added backend module: {m.group(1)}")
for line in lib_rem:
    if m := mod_re.match(line):
        major_reasons.append(f"removed backend module: {m.group(1)}")

# Inspect generate_handler![] additions/removals in lib.rs
def extract_handlers(ref: str, is_working: bool = False) -> set[str]:
    src = read_at(ref, "src-tauri/src/lib.rs", is_working)
    if not src:
        return set()
    m = re.search(r"generate_handler!\[(.*?)\]", src, re.S)
    if not m:
        return set()
    items = set()
    for raw in m.group(1).splitlines():
        clean = raw.split("//")[0].strip().rstrip(",")
        if clean:
            items.add(clean)
    return items


base_handlers = extract_handlers(base)
head_handlers = extract_handlers(head, working)
if base_handlers or head_handlers:
    for h in sorted(head_handlers - base_handlers):
        minor_reasons.append(f"added Tauri command: {h}")
    for h in sorted(base_handlers - head_handlers):
        major_reasons.append(f"removed/renamed Tauri command: {h}")


# 4. MCP tools in src-tauri/src/mcp.rs
def extract_mcp_tools(ref: str, is_working: bool = False) -> set[str]:
    src = read_at(ref, "src-tauri/src/mcp.rs", is_working)
    if not src:
        return set()
    # Match fn names inside #[tool_router] impl block following #[tool(
    tools = set()
    lines = src.splitlines()
    saw_tool = False
    for line in lines:
        if "#[tool(" in line:
            saw_tool = True
        elif saw_tool and (m := re.search(r"\bfn\s+([a-zA-Z0-9_]+)\s*\(", line)):
            tools.add(m.group(1))
            saw_tool = False
    return tools


base_tools = extract_mcp_tools(base)
head_tools = extract_mcp_tools(head, working)
if base_tools or head_tools:
    for t in sorted(head_tools - base_tools):
        minor_reasons.append(f"added MCP tool: {t}")
    for t in sorted(base_tools - head_tools):
        major_reasons.append(f"removed/renamed MCP tool: {t}")


# 5. Frontend views in src/js/views/registry.js
def extract_views(ref: str, is_working: bool = False) -> set[str]:
    src = read_at(ref, "src/js/views/registry.js", is_working)
    if not src:
        return set()
    return set(re.findall(r"id:\s*'([^']+)'", src))


base_views = extract_views(base)
head_views = extract_views(head, working)
if base_views or head_views:
    for v in sorted(head_views - base_views):
        minor_reasons.append(f"added frontend view: {v}")
    for v in sorted(base_views - head_views):
        major_reasons.append(f"removed frontend view: {v}")


# 6. Helper CLI verbs in packaging/helper/thinkpro-ctl
def extract_helper_verbs(ref: str, is_working: bool = False) -> set[str]:
    src = read_at(ref, "packaging/helper/thinkpro-ctl", is_working)
    if not src:
        return set()
    return set(re.findall(r'^\s*"([^"]+)"(?:\|"[^"]+")*\)\s*$', src, re.M))


base_verbs = extract_helper_verbs(base)
head_verbs = extract_helper_verbs(head, working)
if base_verbs or head_verbs:
    for v in sorted(head_verbs - base_verbs):
        minor_reasons.append(f"added helper verb: {v}")
    for v in sorted(base_verbs - head_verbs):
        major_reasons.append(f"removed helper verb: {v}")

# Deduplicate preserving order
def dedup(items: list[str]) -> list[str]:
    seen = set()
    out = []
    for item in items:
        if item not in seen:
            seen.add(item)
            out.append(item)
    return out


major_reasons = dedup(major_reasons)
minor_reasons = dedup(minor_reasons)

if major_reasons:
    impact = "MAJOR"
elif minor_reasons:
    impact = "MINOR"
else:
    impact = "PATCH"

bmaj, bmin, bpat = parse_semver(base_ver)
hmaj, hmin, hpat = parse_semver(head_ver)

pre_1_0 = bmaj == 0
if impact == "MAJOR":
    if pre_1_0:
        min_required = (bmaj, bmin + 1, 0)
        satisfied = (hmaj > bmaj) or (hmaj == bmaj and hmin > bmin)
    else:
        min_required = (bmaj + 1, 0, 0)
        satisfied = hmaj > bmaj
elif impact == "MINOR":
    min_required = (bmaj, bmin + 1, 0)
    satisfied = (hmaj > bmaj) or (hmaj == bmaj and hmin > bmin)
else:
    min_required = (bmaj, bmin, bpat)
    satisfied = (hmaj, hmin, hpat) >= (bmaj, bmin, bpat)

req_str = f"{min_required[0]}.{min_required[1]}.{min_required[2]}"

print(f"version-detect: range={base[:7]}..{head[:7]} impact={impact} base={base_ver} head={head_ver}")
if major_reasons:
    print("  MAJOR triggers:")
    for r in major_reasons:
        print(f"    - {r}")
if minor_reasons:
    print("  MINOR triggers:")
    for r in minor_reasons:
        print(f"    - {r}")
if not major_reasons and not minor_reasons:
    print("  PATCH / maintenance changes only.")

if os.environ.get("GITHUB_ACTIONS") == "true":
    if impact in ("MAJOR", "MINOR") and not satisfied:
        print(
            f"::warning::Detected {impact} feature/breaking changes in {base[:7]}..{head[:7]} "
            f"(version is {head_ver}; expected at least {req_str} via ./scripts/bump-version.sh {req_str})."
        )
    else:
        print(f"::notice::Version impact={impact}, base={base_ver}, head={head_ver}")

    summary_path = os.environ.get("GITHUB_STEP_SUMMARY")
    if summary_path:
        with open(summary_path, "a", encoding="utf-8") as fh:
            fh.write("### Feature & Version Impact Detection\n\n")
            fh.write(f"- **Detected impact:** `{impact}`\n")
            fh.write(f"- **Base version:** `{base_ver}` → **Head version:** `{head_ver}`\n")
            if impact in ("MAJOR", "MINOR") and not satisfied:
                fh.write(f"- **Action needed before release:** run `./scripts/bump-version.sh {req_str}`\n")
            if major_reasons or minor_reasons:
                fh.write("\n**Detected signals:**\n")
                for r in major_reasons + minor_reasons:
                    fh.write(f"- {r}\n")
            fh.write("\n")

if impact in ("MAJOR", "MINOR") and not satisfied:
    msg = (
        f"  REQUIRED: {impact} change detected without a version bump "
        f"(current {head_ver}, minimum required {req_str}).\n"
        f"  Run: ./scripts/bump-version.sh {req_str} && ./scripts/bump-version.sh --check"
    )
    print(msg, file=sys.stderr if enforce else sys.stdout)
    if enforce:
        sys.exit(1)
elif impact in ("MAJOR", "MINOR") and satisfied:
    print(f"  OK: version bump {base_ver} -> {head_ver} satisfies {impact} requirement.")
PY
}

if [ "$PRE_PUSH" -eq 1 ]; then
    # Git passes lines: "<local ref> <local sha> <remote ref> <remote sha>" on stdin.
    had_stdin=0
    while read -r local_ref local_sha remote_ref remote_sha; do
        [ -n "${local_ref:-}" ] || continue
        had_stdin=1
        if [ "$local_sha" = "$ZERO_SHA" ]; then
            continue
        fi
        local_enforce=0
        if [ "$ENFORCE" -eq 1 ] && [ "$remote_ref" = "refs/heads/main" ]; then
            local_enforce=1
        fi
        if [ "${ALLOW_UNBUMPED_PUSH:-0}" = "1" ]; then
            local_enforce=0
        fi
        base="$remote_sha"
        if [ "$base" = "$ZERO_SHA" ]; then
            base=$(resolve_default_base)
        fi
        run_detection "$base" "$local_sha" "$local_enforce" "$remote_ref"
    done
    if [ "$had_stdin" -eq 0 ]; then
        base=$(resolve_default_base)
        run_detection "$base" "$HEAD_REF" "$ENFORCE"
    fi
else
    if [ -z "$BASE_REF" ]; then
        BASE_REF=$(resolve_default_base)
    fi
    if [ "$WORKING" -eq 0 ] && [ "$BASE_REF" = "$(git rev-parse "$HEAD_REF" 2>/dev/null || echo "")" ] && [ -n "$(git status --porcelain)" ]; then
        WORKING=1
    fi
    run_detection "$BASE_REF" "$HEAD_REF" "$ENFORCE"
fi
