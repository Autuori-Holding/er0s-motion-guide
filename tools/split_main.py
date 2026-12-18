#!/usr/bin/env python3
"""Split a large src/main.rs into modules, mechanically and reversibly.

Usage (from the project root):
    python tools/split_main.py --dry-run      # show which item goes where
    python tools/split_main.py                # write src/<module>.rs and rewrite src/main.rs
    python tools/split_main.py --leftover cli # put unmatched items in src/cli.rs instead of main.rs
    cargo fmt && cargo check && cargo test    # then verify

The original file is kept as src/main.rs.pre-split and is always the input, so you can edit RULES
and run the script again. Only the standard library is used.

How it works
- A small lexer (comments, strings, raw strings, char literals, lifetimes) finds top-level items.
- Each item is routed to a module by RULES (first match wins, matching the item name).
- Items become pub(crate); fields of structs and methods of inherent impls too, so siblings can use them.
- Every new module starts with `use crate::*;` and main.rs re-exports each module with `pub(crate) use m::*;`,
  so existing call sites keep working unchanged.
- `mod`, `use` and `mod tests` stay in main.rs; `fn main` stays in main.rs.
"""
import argparse
import re
import shutil
import sys
from pathlib import Path

# (module, description, regex on the item name). First match wins.
RULES = [
    ("util", "Small shared helpers.", r"^(have|json_escape|round2|xml_escape|slugify)$"),
    ("encoder", "ffmpeg encoder selection and argument plans.", r"^(encoder_listed|EncoderOpts|encoder_plan|probe_encode)$"),
    ("postfx", "Frame post-effects: safe zones, mosaic, blur.",
     r"^(safe_overlay|MOSAIC_COLS|BLUR_\w+|grid_rows|cell_averages|bilinear_up|box_blur_f32|apply_(mosaic|blur|blurmove))$"),
    ("scaffold", "`--new`: scaffold a film file.", r"^(RESERVED|film_name_stem|scaffold)$"),
    ("sculta", "Sculta asset building (`--assets`, budgets, decimation).",
     r"^(sculta_\w+|SCULTA_UNAVAILABLE|format_ratio|append_decimate|eval_asset|build_one_asset|asset_is_stale|build_assets)$"),
    ("backend", "Renderer backends: CPU workers and wgpu adapters.",
     r"^(Backend|cpu_backend|gpu_backend|probe_backends|probe_adapter_kind)$"),
    ("archive", "Deterministic stored ZIP writer.", r"^(CRC_TABLE|crc32|stored_zip)$"),
    ("shots", "Shot facts and timing helpers.",
     r"^(shot_starts|segment_local_frame|lens_word|ShotFacts|\w*shot_facts\w*|\w+_facts|facts_json|prompt_text|compare_json)$"),
    ("packs", "Shot packs, contact sheets, top-down maps.", r"(pack|contact|svg|^map_|_map$|build_otio|extract_stills)"),
    ("ingest", "Video ingest: cuts, palette, motion, templates.",
     r"(ingest|scene_cut|palette|luma|grab_frame|probe_video|motion|template|from_ir|SubjectEst|ShotAnalysis|IngestReport|parse_showinfo_cuts|mean_abs_diff|diff_cuts|detect_cuts|estimate_shift|camera_label|analyze_video|report_json|parse_blackdetect|detect_black_ranges)"),
    ("reproduce", "Reproduce loop and metrics.", r"(reproduce|ssim|plateau|diff_score|round_report|adjust_ir|rebuild_self)"),
    ("mcp", "MCP agent surface.", r"(^mcp|^run_mcp$|^tool_|jsonrpc|rpc_|FilmList|spawn_self_text|find_film)"),
    ("filters", "ffmpeg filter chains: burn-in, subtitles, styles, LUTs.",
     r"(burnin|subtitle|srt_|style|grade|lut|drawtext|^vf_)"),
    ("cli", "Command-line parsing and the run() orchestration.", r"^(run|parse_args|Args|Options|usage|print_help|range_for_shot)$"),
]
WASM_ATTR = re.compile(r'target_arch\s*=\s*"wasm32"')
KEEP_IN_MAIN = {"main"}

ITEM_RE = re.compile(
    r'^(?:pub(?:\([^)]*\))?\s+)?'
    r'(?:(?:async|const|unsafe|default|extern(?:\s+"[^"]*")?)\s+)*'
    r'(fn|struct|enum|union|trait|type|impl|mod|use|static|const|macro_rules!)\b'
)


class Line:
    __slots__ = ("raw", "code", "d0", "d1", "ml")


def analyze(text):
    """Return one Line per source line with code-only text and brace depth before/after."""
    lines = text.split("\n")
    out = []
    depth = 0
    block = 0          # nested /* */ depth
    in_str = False
    raw_hashes = None  # int while inside a raw string
    for raw in lines:
        L = Line()
        L.raw = raw
        L.d0 = depth
        L.ml = bool(block or in_str or raw_hashes is not None)
        code = []
        i, n = 0, len(raw)
        while i < n:
            c = raw[i]
            if block:
                if raw.startswith("*/", i):
                    block -= 1; i += 2
                elif raw.startswith("/*", i):
                    block += 1; i += 2
                else:
                    i += 1
                continue
            if raw_hashes is not None:
                if c == '"' and raw[i + 1:i + 1 + raw_hashes] == "#" * raw_hashes:
                    i += 1 + raw_hashes; raw_hashes = None
                else:
                    i += 1
                continue
            if in_str:
                if c == "\\":
                    i += 2
                elif c == '"':
                    in_str = False; i += 1
                else:
                    i += 1
                continue
            if raw.startswith("//", i):
                break
            if raw.startswith("/*", i):
                block += 1; i += 2; continue
            prev = raw[i - 1] if i else " "
            if c in "rb" and not (prev.isalnum() or prev == "_"):
                m = re.match(r'b?r(#*)"', raw[i:])
                if m:
                    raw_hashes = len(m.group(1)); i += m.end(); continue
                if raw.startswith('b"', i):
                    in_str = True; i += 2; continue
            if c == '"':
                in_str = True; i += 1; continue
            if c == "'":
                if i + 1 < n and raw[i + 1] == "\\":
                    j = raw.find("'", i + 2)
                    i = (j + 1) if j != -1 else n
                    continue
                if i + 2 < n and raw[i + 2] == "'":
                    i += 3; continue
                code.append(c); i += 1; continue   # lifetime
            if c in "({[":
                depth += 1
            elif c in ")}]":
                depth -= 1
            code.append(c); i += 1
        L.code = "".join(code)
        L.d1 = depth
        out.append(L)
    return out


class Item:
    def __init__(self, lines, prefix_n):
        self.lines = lines          # list[Line], prefix first
        self.prefix_n = prefix_n    # how many leading lines are attrs/docs/comments
        head = lines[prefix_n] if prefix_n < len(lines) else lines[0]
        self.head = head.code.strip()
        m = ITEM_RE.match(self.head)
        self.kind = m.group(1) if m else None
        self.name = self._name()
        self.attrs = "\n".join(l.raw for l in lines[:prefix_n])

    def _name(self):
        if self.kind is None:
            return None
        if self.kind == "impl":
            header = " ".join(l.code.strip() for l in self.lines[self.prefix_n:]).split("{")[0]
            header = re.sub(r"^\s*(?:unsafe\s+)?impl\s*(<[^>]*>)?\s*", "", header)
            ty = header.split(" for ")[-1] if " for " in header else header
            m = re.match(r"\s*&?\s*(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)", ty)
            return m.group(1) if m else "impl"
        if self.kind == "use":
            return None
        m = re.match(
            r'(?:pub(?:\([^)]*\))?\s+)?(?:(?:async|const|unsafe|default|extern(?:\s+"[^"]*")?)\s+)*'
            r'(?:fn|struct|enum|union|trait|type|mod|static|const|macro_rules!)\s*(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)',
            self.head)
        return m.group(1) if m else None

    def text(self):
        return "\n".join(l.raw for l in self.lines)


def split_items(text):
    lines = analyze(text)
    items, header, prefix = [], [], []
    i, n = 0, len(lines)
    while i < n:
        L = lines[i]
        top = L.d0 == 0 and not L.ml
        s = L.raw.strip()
        if top and not s:
            if prefix:                     # blank line detaches plain comments, keeps attributes
                if not any(p.raw.strip().startswith("#[") for p in prefix):
                    header.extend(prefix); prefix = []
            i += 1
            continue
        if top and (s.startswith("//") or s.startswith("#[") or s.startswith("#![")):
            if s.startswith("//!") or s.startswith("#!["):
                header.append(L); i += 1; continue
            # attribute or comment; attributes may span lines
            j = i
            if s.startswith("#["):
                while j < n and not (lines[j].d1 == 0 and lines[j].raw.rstrip().endswith("]")):
                    j += 1
            prefix.extend(lines[i:j + 1]); i = j + 1
            continue
        if not top:
            raise SystemExit(f"Parser lost sync at line {i + 1}: {L.raw!r}")
        j = i
        while j < n:
            c = lines[j].code.rstrip()
            if lines[j].d1 == 0 and (c.endswith("}") or c.endswith(";")):
                break
            j += 1
        item_lines = lines[i:j + 1]
        # `const X: T = { ... };` and `use a::{ ... };` already end with ';'. A lone '}' ends blocks.
        items.append(Item(prefix + item_lines, len(prefix)))
        prefix = []
        i = j + 1
    for p in prefix:
        header.append(p)
    return header, items


def route(item, leftover):
    if item.kind in ("use", "mod") or item.name in KEEP_IN_MAIN:
        return None
    if WASM_ATTR.search(item.attrs):
        return "wasm"
    if item.kind == "macro_rules!":
        return None
    for mod, _doc, pat in RULES:
        if item.name and re.search(pat, item.name):
            return mod
    return leftover


def make_pub(item):
    """Return the item's text with pub(crate) added where siblings need access."""
    out = [l.raw for l in item.lines]
    k = item.prefix_n
    head = item.lines[k]
    if item.kind in ("fn", "struct", "enum", "union", "trait", "type", "const", "static") \
            and not head.raw.lstrip().startswith("pub"):
        out[k] = "pub(crate) " + out[k]
    if item.kind == "struct" and head.code.rstrip().endswith("{"):
        for idx in range(k + 1, len(item.lines)):
            L = item.lines[idx]
            if L.d0 == 1 and re.match(r"^\s+(?!pub\b)[A-Za-z_]\w*\s*:", L.raw):
                out[idx] = re.sub(r"^(\s+)", r"\1pub(crate) ", L.raw, count=1)
    elif item.kind == "struct" and re.search(r"struct\s+\w+(<[^>]*>)?\s*\(", head.code):
        print(f"  note: tuple struct {item.name}: check field visibility by hand", file=sys.stderr)
    if item.kind == "impl":
        header = " ".join(l.code.strip() for l in item.lines[k:]).split("{")[0]
        if " for " not in header:
            for idx in range(k + 1, len(item.lines)):
                L = item.lines[idx]
                m = re.match(r"^(\s+)((?:(?:async|const|unsafe)\s+)*(?:fn|const|type)\b)", L.raw)
                if L.d0 == 1 and m and not L.raw.lstrip().startswith("pub"):
                    out[idx] = m.group(1) + "pub(crate) " + L.raw[len(m.group(1)):]
    return "\n".join(out)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--src", default="src", help="source folder (default: src)")
    ap.add_argument("--dry-run", action="store_true")
    ap.add_argument("--leftover", default="main", help="module for unmatched items; 'main' keeps them in main.rs")
    a = ap.parse_args()

    src = Path(a.src)
    main_rs, backup = src / "main.rs", src / "main.rs.pre-split"
    if not backup.exists():
        if a.dry_run:
            backup = main_rs
        else:
            shutil.copyfile(main_rs, backup)
    text = backup.read_text(encoding="utf-8")
    header, items = split_items(text)

    left = None if a.leftover == "main" else a.leftover
    groups, stay, leftovers = {}, [], []
    for it in items:
        m = route(it, left)
        if m is None:
            stay.append(it)
            if it.kind not in ("use", "mod") and it.name not in KEEP_IN_MAIN:
                leftovers.append(it)
        else:
            groups.setdefault(m, []).append(it)

    print(f"{len(items)} top-level items")
    for m, lst in sorted(groups.items()):
        print(f"  {m:10s} {len(lst):3d}  " + ", ".join(str(i.name) for i in lst[:8]) + (" ..." if len(lst) > 8 else ""))
    if leftovers:
        print(f"  unmatched, staying in main.rs ({len(leftovers)}): " + ", ".join(f"{i.kind} {i.name}" for i in leftovers))
        print("  -> add a rule in RULES (or use --leftover cli) and run again")
    if a.dry_run:
        return

    docs = {m: d for m, d, _ in RULES}
    docs["wasm"] = "WebAssembly exports (wasm32 only)."
    docs["cli"] = docs.get("cli", "Command-line entry.")
    for m, lst in groups.items():
        body = "\n\n".join(make_pub(i) for i in lst)
        (src / f"{m}.rs").write_text(
            f"//! {docs.get(m, m)}\n#![allow(unused_imports)]\n\nuse crate::*;\n\n{body}\n", encoding="utf-8")

    # main.rs: header, existing mod/use items, new mod declarations and re-exports, then what stays.
    decl = []
    for m in sorted(groups):
        if m == "wasm":
            decl.append('#[cfg(target_arch = "wasm32")]\nmod wasm;')
        else:
            decl.append(f"mod {m};")
    reexp = [f"#[allow(unused_imports)]\npub(crate) use {m}::*;" for m in sorted(groups) if m != "wasm"]
    out = ["\n".join(l.raw for l in header).rstrip()] if header else []
    mods = [i for i in stay if i.kind == "mod" and i.text().rstrip().endswith(";")]
    rest = [i for i in stay if i not in mods]
    out.append("\n".join(i.text() for i in mods))
    out.append("\n".join(decl))
    out.append("\n".join(reexp))
    out.extend(i.text() for i in rest)
    (src / "main.rs").write_text("\n\n".join(s for s in out if s.strip()) + "\n", encoding="utf-8")
    print(f"Wrote {len(groups)} modules. Original kept as {backup}. Now run: cargo fmt && cargo check && cargo test")


if __name__ == "__main__":
    main()
