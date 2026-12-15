#!/usr/bin/env python3
"""Enforce the 300-line rule for Rust source files.

Clippy has no equivalent lint, so this script is the gate: every
`.rs` file under `apps/` and `crates/` must have at most --max
lines of code. A line counts only when it contains code outside
comments and test code:

- blank lines never count;
- `//` and (nested) `/* */` comments never count, and comment
  markers inside strings, raw strings, or char literals are not
  treated as comments;
- items gated by `#[cfg(test)]` and standalone `#[test]` items
  (the project convention is a `#[cfg(test)] mod tests` block at
  the end of the file) never count.

Vendored code under `patches/` is out of scope: it is not ours to
split. Exits non-zero and lists offenders when the rule is broken.
Run it directly or via `just file-lines` (part of `just check`).
"""

import argparse
import re
import sys
from pathlib import Path

CHAR_RE = re.compile(r"'(?:\\.|[^'\\\n])'|b'(?:\\.|[^'\\\n])'")
RAW_STRING_RE = re.compile(r'(br|r)(#+)"')
IDENT_CHARS = frozenset(
    "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_"
)


def mask_comments_and_literals(text):
    """Blank out comments and string/char literal contents.

    Newlines are preserved so line numbers stay aligned; every
    other masked character becomes a space. This keeps comment or
    brace characters inside literals from skewing the count.
    """
    out = list(text)
    size = len(text)

    def blank(index):
        if out[index] != "\n":
            out[index] = " "

    def at_ident_start(index):
        return index == 0 or text[index - 1] not in IDENT_CHARS

    i = 0
    while i < size:
        char = text[i]
        raw = RAW_STRING_RE.match(text, i) if char in "rb" and at_ident_start(i) else None
        if raw:
            marker = '"' + raw.group(2)
            end = text.find(marker, raw.end())
            stop = size if end == -1 else end + len(marker)
            for k in range(i, stop):
                blank(k)
            i = stop
            continue
        if text.startswith("//", i):
            while i < size and text[i] != "\n":
                blank(i)
                i += 1
            continue
        if text.startswith("/*", i):
            depth = 1
            blank(i)
            blank(i + 1)
            i += 2
            while i < size and depth:
                if text.startswith("/*", i):
                    depth += 1
                    blank(i)
                    blank(i + 1)
                    i += 2
                elif text.startswith("*/", i):
                    depth -= 1
                    blank(i)
                    blank(i + 1)
                    i += 2
                else:
                    blank(i)
                    i += 1
            continue
        if char == '"' or (
            char == "b" and i + 1 < size and text[i + 1] == '"' and at_ident_start(i)
        ):
            if char == "b":
                blank(i)
                i += 1
            blank(i)
            i += 1
            while i < size:
                if text[i] == "\\":
                    blank(i)
                    if i + 1 < size:
                        blank(i + 1)
                    i += 2
                    continue
                done = text[i] == '"'
                blank(i)
                i += 1
                if done:
                    break
            continue
        if char == "'" or (char == "b" and i + 1 < size and text[i + 1] == "'"):
            match = CHAR_RE.match(text, i)
            if match:
                for k in range(i, match.end()):
                    blank(k)
                i = match.end()
                continue
        i += 1
    return "".join(out)


def matching_brace(masked, open_index):
    depth = 0
    for k in range(open_index, len(masked)):
        if masked[k] == "{":
            depth += 1
        elif masked[k] == "}":
            depth -= 1
            if depth == 0:
                return k
    return len(masked)


def item_keyword(masked, start):
    """First identifier of the item after an attribute, unwrapping pub."""
    i = start
    while i < len(masked) and masked[i].isspace():
        i += 1
    match = re.match(r"[A-Za-z_][A-Za-z0-9_]*", masked[i:])
    if not match:
        return ""
    word = match.group(0)
    i += match.end()
    if word == "pub":
        while i < len(masked) and masked[i].isspace():
            i += 1
        if i < len(masked) and masked[i] == "(":
            close = masked.find(")", i)
            i = len(masked) if close == -1 else close + 1
        while i < len(masked) and masked[i].isspace():
            i += 1
        match = re.match(r"[A-Za-z_][A-Za-z0-9_]*", masked[i:])
        word = match.group(0) if match else ""
    return word


def test_ranges(masked):
    """Character ranges of test-only items in masked source."""
    ranges = []
    for pattern in (r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]", r"#\[\s*test\s*\]"):
        for match in re.finditer(pattern, masked):
            keyword = item_keyword(masked, match.end())
            brace = masked.find("{", match.end())
            semicolon = masked.find(";", match.end())
            if keyword in ("use", "const", "static", "type") or (
                semicolon != -1 and (brace == -1 or semicolon < brace)
            ):
                end = semicolon + 1 if semicolon != -1 else len(masked)
            elif brace == -1:
                continue
            else:
                end = matching_brace(masked, brace) + 1
            ranges.append((match.start(), end))
    return ranges


def count_lines_of_code(path):
    masked = mask_comments_and_literals(path.read_text(encoding="utf-8"))
    excluded = bytearray(len(masked))
    for start, end in test_ranges(masked):
        for k in range(start, min(end, len(masked))):
            excluded[k] = 1
    count = 0
    offset = 0
    for line in masked.split("\n"):
        if any(
            not excluded[offset + t] and not char.isspace()
            for t, char in enumerate(line)
        ):
            count += 1
        offset += len(line) + 1
    return count


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--max",
        type=int,
        default=300,
        help="maximum lines of code per file (default: 300)",
    )
    parser.add_argument(
        "-v",
        "--verbose",
        action="store_true",
        help="print the count for every checked file",
    )
    parser.add_argument(
        "paths",
        nargs="*",
        type=Path,
        help="files or directories to check (default: apps/ and crates/)",
    )
    args = parser.parse_args(argv)

    files = []
    for root in args.paths or [Path("apps"), Path("crates")]:
        if root.is_file():
            files.append(root)
        else:
            files.extend(sorted(root.rglob("*.rs")))
    counts = [(count_lines_of_code(path), path) for path in files]
    counts.sort(reverse=True)
    if args.verbose:
        for count, path in counts:
            print(f"{count:5d} {path}")
    offenders = [(count, path) for count, path in counts if count > args.max]
    for count, path in offenders:
        print(f"OVER {args.max}: {count} lines of code in {path}")
    print(
        f"checked {len(counts)} files, {len(offenders)} over the "
        f"{args.max}-line limit"
    )
    return 1 if offenders else 0


if __name__ == "__main__":
    sys.exit(main())
