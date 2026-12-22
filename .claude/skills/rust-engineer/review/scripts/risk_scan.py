#!/usr/bin/env python3
"""Static triage of a Rust project before review. Reads files only; runs nothing.

Usage: risk_scan.py [PROJECT_DIR] [--include-tests] [--max N] [--json]

The output is a list of places to look, not a list of bugs.
"""

from __future__ import annotations

import argparse
import json
import os
import re
import sys

SKIP_DIRS = {"target", ".git", "vendor", "node_modules"}
TEST_DIRS = {"tests", "benches", "examples"}
MAX_BYTES = 2_000_000

SECRET = r"(?:password|passwd|secret|token|api_?key|private_?key|authorization|cookie)"
# Names that are very likely secret values when compared. A bare `token` or an
# `eq_token` field is usually a parser's, so tokens need a qualifier.
COMPARED = (r"(?:\w*(?:signature|hmac|digest|secret|password|api_?key)\w*|token_hash|"
            r"\w*(?:api|auth|admin|access|refresh|session|csrf|bearer|reset|expected|provided|received)_(?:token|mac))")
INTS = r"(?:u8|u16|u32|u64|u128|usize|i8|i16|i32|i64|i128|isize)"

GROUPS = [
    "Memory safety",
    "Panics",
    "Resource limits",
    "Injection, paths, processes",
    "Secrets and crypto",
    "Async and concurrency",
    "Hygiene",
]

# (rule id, group, pattern matched against code with comments and strings blanked)
CODE_RULES = [
    ("send-sync", 0, r"\bunsafe\s+impl\b[^{;]*\b(?:Send|Sync)\b"),
    ("unchecked-op", 0, r"\b(?:transmute|transmute_copy|get_unchecked(?:_mut)?|unwrap_unchecked|"
                        r"unreachable_unchecked|from_raw_parts(?:_mut)?|from_utf8_unchecked|"
                        r"assume_init|set_len|from_raw|zeroed)\s*(?:::<[^>]*>)?\s*\("),
    ("panic-call", 1, r"\.unwrap\(\)|\.expect\(|\b(?:panic|unreachable|todo|unimplemented|"
                      r"assert|assert_eq|assert_ne)!\s*[\(\[\{]"),
    ("range-slice", 1, r"[\w\)\]]\[(?!\s*\.\.\s*\])[^\[\]]*\.\.[^\[\]]*\]"),
    ("index", 1, r"[\w\)\]]\[\s*[a-z_]\w*(?:\s*[+\-*]\s*\w+)?\s*\]"),
    ("int-cast", 1, r"\bas\s+" + INTS + r"\b"),
    ("unbounded-queue", 2, r"\bunbounded(?:_channel)?\s*(?:::<[^>]*>)?\s*\(|"
                           r"\bmpsc::channel\s*(?:::<[^>]*>)?\s*\(\s*\)"),
    ("unbounded-read", 2, r"\.read_to_end\s*\(|\.read_to_string\s*\(|\bfs::read(?:_to_string)?\s*\(|"
                          r"DefaultBodyLimit::disable"),
    ("path-join", 3, r"\.join\(\s*&?\s*(?!format!)[a-z_]"),
    ("process", 3, r"\bCommand::new\s*\("),
    ("tls-off", 4, r"danger_accept_invalid_(?:certs|hostnames)|\.dangerous\(\)"),
    ("weak-crypto", 4, r"\b(?:md5|sha1|Md5|Sha1|Rc4|Des)::|\buse\s+(?:md5|sha1|rc4|des)\b"),
    ("seeded-rng", 4, r"\bseed_from_u64\b|\bSmallRng\b"),
    ("secret-compare", 4, r"(?i)\b" + COMPARED + r"\b(?:\(\))?\s*[!=]=(?!\s*(?:None\b|Some\b|0\b))|"
                          r"(?i:[!=]=\s*&?\s*(?:[a-z_]\w*\.)*" + COMPARED + r"\b)(?!\s*[.(])"),
    ("catch-unwind", 5, r"\bcatch_unwind\b"),
    ("select", 5, r"\bselect!\s*\{"),
    ("set-env", 5, r"\benv::(?:set_var|remove_var)\b"),
    ("leak", 6, r"\bmem::forget\b|\bBox::leak\b|\.leak\(\)"),
    ("lint-allow", 6, r"#!?\[\s*allow\s*\("),
    ("discarded-result", 6, r"\blet\s+_\s*=\s*[^;]*\(|\.ok\(\)\s*;|map_err\(\s*\|_\|"),
]

NOTES = {
    "unsafe": "check the safety argument against every safe caller",
    "send-sync": "manual thread-safety promise",
    "unchecked-op": "needs an individual justification",
    "panic-call": "can outside input reach this?",
    "range-slice": "panics if out of range or inside a UTF-8 character",
    "index": "panics if out of range",
    "int-cast": "`as` truncates or changes sign silently",
    "sized-alloc": "who chooses this size, and is it bounded first?",
    "unbounded-queue": "no backpressure",
    "unbounded-read": "who controls the length?",
    "path-join": "absolute or `..` input escapes the base",
    "process": "check for shell use and option injection",
    "sql-format": "use bound parameters",
    "tls-off": "certificate verification disabled",
    "weak-crypto": "broken for security purposes",
    "seeded-rng": "predictable if used for secrets",
    "secret-compare": "needs constant-time comparison?",
    "secret-log": "secret may reach logs",
    "secret-debug": "derived Debug prints this field",
    "instrument": "records every argument unless skipped",
    "blocking-in-async": "stalls the runtime",
    "catch-unwind": "is state still consistent afterwards?",
    "select": "are the losing branches cancel-safe?",
    "set-env": "unsafe in multithreaded programs",
    "leak": "deliberate leak",
    "lint-allow": "why is the lint suppressed?",
    "discarded-result": "error may be swallowed",
}


def strip_code(source: str) -> str:
    """Blank comments and string/char contents, preserving length and newlines."""
    out = list(source)
    i, n = 0, len(source)

    def blank(start: int, end: int) -> None:
        for k in range(start, min(end, n)):
            if out[k] != "\n":
                out[k] = " "

    raw_string = re.compile(r'(?:b|c)?r(#*)"')
    while i < n:
        c = source[i]
        if source.startswith("//", i):
            end = source.find("\n", i)
            end = n if end < 0 else end
            blank(i, end)
            i = end
        elif source.startswith("/*", i):
            depth, j = 1, i + 2
            while j < n and depth:
                if source.startswith("/*", j):
                    depth, j = depth + 1, j + 2
                elif source.startswith("*/", j):
                    depth, j = depth - 1, j + 2
                else:
                    j += 1
            blank(i, j)
            i = j
        elif c in "rbc" and (i == 0 or not (source[i - 1].isalnum() or source[i - 1] == "_")) \
                and (match := raw_string.match(source, i)):
            closer = '"' + match.group(1)
            end = source.find(closer, match.end())
            end = n if end < 0 else end
            blank(match.end(), end)
            i = end + len(closer)
        elif c == '"':
            j = i + 1
            while j < n and source[j] != '"':
                j += 2 if source[j] == "\\" else 1
            blank(i + 1, j)
            i = j + 1
        elif c == "'":
            if source.startswith("\\", i + 1):
                end = source.find("'", i + 3)
                end = n if end < 0 else end
                blank(i + 1, end)
                i = end + 1
            elif i + 2 < n and source[i + 2] == "'":
                blank(i + 1, i + 2)
                i += 3
            else:  # a lifetime
                i += 1
        else:
            i += 1
    return "".join(out)


def block_end(code: str, start: int) -> int | None:
    """Offset just past the `{...}` that follows `start`, or None if `;` comes first."""
    depth = 0
    i = start
    while i < len(code):
        c = code[i]
        if c in "([":
            depth += 1
        elif c in ")]":
            depth -= 1
        elif c == ";" and depth == 0:
            return None
        elif c == "{" and depth == 0:
            braces = 0
            for j in range(i, len(code)):
                if code[j] == "{":
                    braces += 1
                elif code[j] == "}":
                    braces -= 1
                    if braces == 0:
                        return j + 1
            return len(code)
        i += 1
    return None


def line_ranges(code: str, pattern: str) -> set[int]:
    """1-based line numbers inside any block introduced by `pattern`."""
    lines: set[int] = set()
    for match in re.finditer(pattern, code):
        end = block_end(code, match.end())
        if end is not None:
            first = code.count("\n", 0, match.start()) + 1
            last = code.count("\n", 0, end) + 1
            lines.update(range(first, last + 1))
    return lines


def documented(lines: list[str], index: int) -> bool:
    """Is there a safety note on this line or in the comments and attributes above it?"""
    found = re.compile(r"safety:|#\s*safety", re.IGNORECASE).search
    if found(lines[index]):
        return True
    k = index - 1
    # Step over the rest of a statement such as `let x =` on the line above.
    if k >= 0 and lines[k].rstrip().endswith(("=", "(")):
        k -= 1
    while k >= 0 and lines[k].lstrip().startswith(("//", "#[", "#![")):
        if found(lines[k]):
            return True
        k -= 1
    return False


def clean(text: str, limit: int = 110) -> str:
    """Make hostile source safe to print to a terminal."""
    text = "".join(ch if ch.isprintable() else " " for ch in text.strip())
    return text if len(text) <= limit else text[: limit - 3] + "..."


def read_text(path: str) -> str | None:
    try:
        if os.path.islink(path) or not os.path.isfile(path) or os.path.getsize(path) > MAX_BYTES:
            return None
        with open(path, encoding="utf-8", errors="replace") as handle:
            return handle.read()
    except OSError:
        return None


def scan_rust(rel: str, source: str, include_tests: bool) -> list[tuple[str, int, int, str, str]]:
    """Return (rule, group, line, snippet, extra) tuples for one file."""
    code = strip_code(source)
    raw_lines = source.split("\n")
    code_lines = code.split("\n")

    skip: set[int] = set()
    if not include_tests:
        parts = rel.split(os.sep)
        if TEST_DIRS.intersection(parts[:-1]) or parts[-1] in ("tests.rs", "test.rs"):
            return []
        if re.search(r"#!\[\s*cfg\(\s*test\b", code):
            return []
        skip = line_ranges(
            code,
            r"#\[\s*(?:cfg\(\s*(?:all\(\s*)?test\b[^\]]*|test|\w+::test\b[^\]]*|rstest[^\]]*)\]",
        )

    async_lines = line_ranges(code, r"\basync\s+(?:unsafe\s+)?fn\b|\basync\s+(?:move\s+)?(?=\{)")
    # Closures handed to a blocking pool may block.
    offloaded = line_ranges(code, r"\b(?:spawn_blocking|block_in_place|asyncify)\s*\(\s*(?:move\s*)?\|[^|]*\|\s*(?=\{)")
    uses_std_fs = bool(re.search(r"\buse\s+std::(?:fs\b|\{[^}]*\bfs\b)", code))
    hits: list[tuple[str, int, int, str, str]] = []

    def add(rule: str, group: int, number: int, extra: str = "") -> None:
        hits.append((rule, group, number, clean(raw_lines[number - 1]), extra))

    for number, line in enumerate(code_lines, start=1):
        if number in skip:
            continue
        raw = raw_lines[number - 1]

        if re.search(r"\bunsafe\s*(?:\{|$)|\bunsafe\s+(?:impl|fn|trait|extern)\b", line):
            is_fn = re.search(r"\bunsafe\s+(?:extern\s+\"[^\"]*\"\s+)?fn\b", line)
            marker = "# Safety" if is_fn else "SAFETY:"
            declaration = re.search(r"\bunsafe\s+extern\s+\"[^\"]*\"\s*\{", line)
            ok = declaration or documented(raw_lines, number - 1)
            add("unsafe", 0, number, "" if ok else f"NO {marker} comment")

        for rule, group, pattern in CODE_RULES:
            if rule == "int-cast" and re.match(r"\s*(?:pub\s+)?use\b", line):
                continue
            if re.search(pattern, line):
                extra = ""
                if rule == "process":
                    window = " ".join(raw_lines[number - 1 : number + 3])
                    if re.search(r'"(?:sh|bash|zsh|cmd|powershell)"|"-c"|"/C"', window):
                        extra = "SHELL"
                add(rule, group, number, extra)

        sized = re.search(r"\b(?:with_capacity|reserve|reserve_exact)\s*\(([^;]*)\)|vec!\[[^;\]]*;([^\]]*)\]", line)
        if sized:
            argument = (sized.group(1) or sized.group(2) or "").strip()
            if re.search(r"[a-z]", argument) and not re.match(r"[A-Z0-9_]+\b", argument):
                add("sized-alloc", 2, number)

        if "format!" in line:
            window = " ".join(raw_lines[number - 1 : number + 4])
            if re.search(r"(?i)\b(?:select\s.+\sfrom|insert\s+into|delete\s+from|update\s+\w+\s+set)\b", window) \
                    and "{" in window:
                add("sql-format", 3, number)

        if re.search(r"\b(?:trace|debug|info|warn|error|println|eprintln|print|dbg)!\s*\(", line):
            if re.search(r"(?i)" + SECRET, raw):
                add("secret-log", 4, number)

        if re.search(r"#\[\s*(?:tracing::)?instrument\b(?![^\]]*skip)", line):
            add("instrument", 4, number)

        if number in async_lines and number not in offloaded \
                and not re.search(r"\b(?:spawn_blocking|block_in_place|asyncify)\b", line) and (
            re.search(r"\bthread::sleep\b|\bstd::fs::|\breqwest::blocking\b", line)
            or (uses_std_fs and re.search(r"(?<![\w:])fs::\w+\s*\(", line))
        ):
            add("blocking-in-async", 5, number)

    for match in re.finditer(r"#\[\s*derive\([^)]*\bDebug\b[^)]*\)\s*\]", code):
        end = block_end(code, match.end())
        if end is None:
            continue
        first = code.count("\n", 0, match.end()) + 1
        last = code.count("\n", 0, end) + 1
        for number in range(first, last + 1):
            field = r"(?i)^\s*(?:pub(?:\([^)]*\))?\s+)?\w*" + SECRET + r"\w*\s*:\s*(?:Option<)?(?:String|Vec<u8>|\[u8)"
            if number not in skip and re.search(field, code_lines[number - 1]):
                add("secret-debug", 4, number)

    return hits


def toml_sections(text: str):
    """Yield (header, [(line number, line)]) for a TOML file, comments removed."""
    header, body = "", []
    for number, line in enumerate(text.split("\n"), start=1):
        stripped = re.sub(r"(^|\s)#.*$", "", line).strip()
        if re.match(r"^\[\[?[^\]=]+\]\]?$", stripped):
            yield header, body
            header, body = stripped.strip("[]"), []
        elif stripped:
            body.append((number, stripped))
    yield header, body


def scan_manifest(rel: str, text: str) -> list[str]:
    """Things in a Cargo.toml that change what runs or where code comes from."""
    notes = []
    folder = os.path.dirname(rel) or "."
    for header, body in toml_sections(text):
        is_deps = "dependencies" in header
        joined = " ".join(line for _, line in body)
        if header == "lib" and re.search(r"\bproc-macro\s*=\s*true", joined):
            notes.append(f"proc-macro crate (runs at compile time): {folder}")
        if header == "package" and re.search(r"(?:^| )build\s*=\s*\"", joined):
            notes.append(f"custom build script declared: {rel}")
        if is_deps and re.search(r"\.[\w-]+$", header) and re.search(r"\bgit\s*=", joined) \
                and not re.search(r"\brev\s*=", joined):
            notes.append(f"git dependency without rev: {rel} [{header}]")
        if is_deps:
            for number, line in body:
                if re.search(r"\bgit\s*=\s*\"", line) and "{" in line and not re.search(r"\brev\s*=", line):
                    notes.append(f"git dependency without rev: {rel}:{number}  {clean(line)}")
                if re.search(r"(?:^[\w-]+|\bversion)\s*=\s*\"\*\"", line):
                    notes.append(f"wildcard version: {rel}:{number}  {clean(line)}")
    return notes


def scan_cargo_config(rel: str, text: str) -> list[str]:
    notes = []
    risky = r"^(?:rustc|rustc-wrapper|rustc-workspace-wrapper|rustdoc|runner|linker|rustflags|" \
            r"rustdocflags|credential-provider|global-credential-providers|replace-with)\b|" \
            r"^(?:build|target)\..*\b(?:rustc|wrapper|runner|linker|rustflags)\b"
    for header, body in toml_sections(text):
        for number, line in body:
            if re.search(risky, line) or header in ("alias", "env"):
                notes.append(f"{rel}:{number}  [{header}] {clean(line)}")
    return notes


def scan(root: str, include_tests: bool):
    execution: list[str] = []
    settings: list[str] = []
    hits: list[tuple[str, int, str, int, str, str]] = []
    root_manifest = read_text(os.path.join(root, "Cargo.toml"))
    rust_files = 0
    skipped: list[str] = []

    def walk_error(error: OSError) -> None:
        skipped.append(os.path.relpath(error.filename or root, root) + " (unreadable directory)")

    for folder, dirs, files in os.walk(root, onerror=walk_error):
        for directory in dirs:
            path = os.path.join(folder, directory)
            if directory not in SKIP_DIRS and os.path.islink(path):
                skipped.append(os.path.relpath(path, root) + " (symlink directory; inspect manually)")
        if "vendor" in dirs:
            skipped.append(os.path.relpath(os.path.join(folder, "vendor"), root))
        dirs[:] = sorted(d for d in dirs if d not in SKIP_DIRS)
        for name in sorted(files):
            path = os.path.join(folder, name)
            rel = os.path.relpath(path, root)
            parent = os.path.basename(folder)
            if parent == ".cargo" and name in ("config", "config.toml"):
                source = read_text(path)
                if source is None:
                    skipped.append(rel + " (unreadable, symlink or too large; inspect manually)")
                else:
                    execution.extend(scan_cargo_config(rel, source))
                continue
            if name in ("rust-toolchain", "rust-toolchain.toml"):
                source = read_text(path)
                if source is None:
                    skipped.append(rel + " (unreadable, symlink or too large; inspect manually)")
                elif re.search(r"(?m)^\s*path\s*=", source):
                    execution.append(f"toolchain loaded from a local path: {rel}")
                continue
            if name == "Cargo.toml":
                source = read_text(path)
                if source is None:
                    skipped.append(rel + " (unreadable, symlink or too large; inspect manually)")
                else:
                    execution.extend(scan_manifest(rel, source))
                continue
            if not name.endswith(".rs"):
                continue
            if name == "build.rs":
                execution.append(f"build script (may run during a build): {rel}")
            source = read_text(path)
            if source is None:
                skipped.append(rel + " (unreadable, symlink or too large)")
                continue
            rust_files += 1
            for rule, group, line, snippet, extra in scan_rust(rel, source, include_tests):
                hits.append((rule, group, rel, line, snippet, extra))

    if root_manifest is not None:
        release = dict(toml_sections(root_manifest)).get("profile.release", [])
        if not any(re.match(r"overflow-checks\s*=\s*true", line) for _, line in release):
            settings.append("release builds wrap on integer overflow (no overflow-checks = true)")
        if not re.search(r"(?m)^\s*unsafe_code\s*=", root_manifest):
            settings.append("unsafe_code lint not set in the root Cargo.toml")
        if not os.path.isfile(os.path.join(root, "Cargo.lock")):
            settings.append("no Cargo.lock: dependency versions are not fixed")
        if not os.path.isfile(os.path.join(root, "deny.toml")):
            settings.append("no deny.toml: no dependency policy")

    return execution, hits, settings, rust_files, skipped


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("root", nargs="?", default=".", help="project directory")
    parser.add_argument("--include-tests", action="store_true", help="also scan test code")
    parser.add_argument("--max", type=int, default=15, help="hits shown per rule; 0 for all")
    parser.add_argument("--json", action="store_true", help="machine-readable output, uncapped")
    args = parser.parse_args()

    if not os.path.isdir(args.root):
        print(f"not a directory: {args.root}", file=sys.stderr)
        return 2

    execution, hits, settings, rust_files, skipped = scan(args.root, args.include_tests)

    if args.json:
        json.dump(
            {
                "rust_files": rust_files,
                "execution_surface": execution,
                "leads": [
                    {"rule": r, "group": GROUPS[g], "file": f, "line": n, "code": s, "detail": x}
                    for r, g, f, n, s, x in hits
                ],
                "settings": settings,
                "skipped": skipped,
            },
            sys.stdout,
            indent=2,
        )
        print()
        return 0

    if rust_files == 0:
        print(f"No Rust files found under {args.root}")
    print("== Read these before running any cargo command ==")
    for note in execution or ["nothing found (dependencies can still run code at build time)"]:
        print(f"  {note}")

    print(f"\n== Leads, not findings: {len(hits)} in {rust_files} Rust files"
          f"{'' if args.include_tests else ', test code excluded'} ==")
    for index, group in enumerate(GROUPS):
        in_group = [h for h in hits if h[1] == index]
        if not in_group:
            continue
        print(f"\n-- {group} --")
        for rule in dict.fromkeys(h[0] for h in in_group):
            matches = [h for h in in_group if h[0] == rule]
            matches.sort(key=lambda h: (not h[5], h[2], h[3]))  # flagged details first
            print(f"[{rule}] {NOTES.get(rule, '')} ({len(matches)})")
            shown = matches if args.max <= 0 else matches[: args.max]
            for _, _, rel, line, snippet, extra in shown:
                detail = f"  <- {extra}" if extra else ""
                print(f"  {clean(rel, 200)}:{line}  {snippet}{detail}")
            if len(matches) > len(shown):
                print(f"  ... {len(matches) - len(shown)} more (--max 0)")

    if settings:
        print("\n== Project settings ==")
        for note in settings:
            print(f"  {note}")
    if skipped:
        print("\n== Not scanned ==")
        for note in skipped:
            print(f"  {clean(note, 200)}")
    print("\nThis finds patterns only. It cannot see missing authorization, missing limits or wrong logic.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
