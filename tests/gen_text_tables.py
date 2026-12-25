#!/usr/bin/env python3
"""Writes src/text_tables.rs: what a character is (its category in Unicode, whether it combines), which script it
belongs to, how wide it is drawn, which fonts are asked for a script, which characters are emoji, and which words are
fillers.

    python3 tests/gen_text_tables.py --py /path/to/ffmpeg-skill [--check]

The scripts, widths, fonts, emoji and fillers are 4.x's own (`_common/fonts.py`, `wrap.py`, `emoji.py`, `decision.py`),
so nothing is typed twice; the categories are Unicode's, as Python's unicodedata has them."""
import argparse
import sys
import unicodedata
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


# "is" in Portuguese and "this" in Spanish: 4.x takes them out unasked, and with them the meaning of a sentence
NOT_BY_DEFAULT = {"pt": {"é"}, "es": {"este", "esto"}}


def text(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"') + '"'


def spans(cps):
    """A set of code points as ranges."""
    out = []
    for c in sorted(cps):
        if out and c == out[-1][1] + 1:
            out[-1][1] = c
        else:
            out.append([c, c])
    return out


def rows(name, about, kind, items):
    lines, line = [], "   "
    for i in items:
        if len(line) + len(i) + 2 > 116:
            lines.append(line)
            line = "   "
        line += f" {i},"
    return f"/// {about}\n#[rustfmt::skip]\npub static {name}: &[{kind}] = &[\n" + "\n".join(lines + [line]) + "\n];\n"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--py", required=True)
    ap.add_argument("--check", action="store_true")
    args = ap.parse_args()
    sys.path.insert(0, str(Path(args.py) / "scripts"))
    from _common import decision, drawtext, emoji, fonts, wrap

    cats = sorted({unicodedata.category(chr(c)) for c in range(0x110000)})
    runs, last = [], None
    for c in range(0x110000):
        k = unicodedata.category(chr(c))
        if k != last:
            runs.append((c, cats.index(k)))
            last = k
    hexed = lambda r: f"({r[0]:#x}, {r[1]:#x})"
    pair = lambda p: f"({text(p[0])}, {text(p[1])})"
    out = ["//! Written by tests/gen_text_tables.py from 4.x and from Unicode "
           f"{unicodedata.unidata_version}. Do not edit.\n"]
    out.append(rows("CATEGORIES", "Unicode's categories, by their number in [`CATEGORY`].", "&str", [text(c) for c in cats]))
    out.append(rows("CATEGORY", "From which character on which category holds.", "(u32, u8)", [f"({a:#x}, {b})" for a, b in runs]))
    out.append(rows("COMBINING", "Characters with a combining class.", "(u32, u32)",
                    map(hexed, spans(c for c in range(0x110000) if unicodedata.combining(chr(c))))))
    out.append(rows("UPPER", "Characters `str.isupper()` is true of.", "(u32, u32)", map(hexed, spans(c for c in range(0x110000) if chr(c).isupper()))))
    out.append(rows("DIGIT", "Characters `str.isdigit()` is true of.", "(u32, u32)", map(hexed, spans(c for c in range(0x110000) if chr(c).isdigit()))))
    out.append(rows("ALNUM", "Characters `str.isalnum()` is true of.", "(u32, u32)", map(hexed, spans(c for c in range(0x110000) if chr(c).isalnum()))))
    out.append(rows("SCRIPT_RANGES", "fonts._SCRIPT_RANGES, in the order they are looked at.", "(&str, &[(u32, u32)])",
                    [f"({text(n)}, &[{', '.join(map(hexed, r))}])" for n, r in fonts._SCRIPT_RANGES]))
    every = range(0x110000)
    out.append(rows("EMOJI", "emoji._is_emoji_char().", "(u32, u32)", map(hexed, spans(c for c in every if emoji._is_emoji_char(chr(c))))))
    out.append(rows("EMOJI_TEXT_DEFAULT", "emoji._EMOJI_TEXT_DEFAULT_SYMBOLS: drawn as text unless asked for as emoji.", "(u32, u32)",
                    map(hexed, spans(emoji._EMOJI_TEXT_DEFAULT_SYMBOLS))))
    out.append(rows("LATIN_EM", "wrap.LATIN_EM: how wide a letter is, in parts of its size.", "(char, f64)",
                    [f"({chr(39)}{chr(92) if k in (chr(39), chr(92)) else ''}{k}{chr(39)}, {float(v)!r})" for k, v in wrap.LATIN_EM.items()]))
    out.append(rows("ADVANCE_EM", "wrap.ADVANCE_EM, for a letter of a script.", "(&str, f64)", [f"({text(k)}, {float(v)!r})" for k, v in wrap.ADVANCE_EM.items()]))
    out.append(rows("FUNCTION_WORDS", "wrap.FUNCTION_WORDS: words a line does not end on.", "(&str, &[&str])",
                    [f"({text(k)}, &[{', '.join(sorted(map(text, v)))}])" for k, v in wrap.FUNCTION_WORDS.items()]))
    out.append(rows("CHINESE_WORDS", "wrap._CHINESE_WORDS: two characters no line ends between.", "&str", sorted(map(text, wrap._CHINESE_WORDS))))
    out.append(rows("LANGUAGE_NAMES", "fonts.LANGUAGE_NAMES.", "(&str, &str)", map(pair, fonts.LANGUAGE_NAMES.items())))
    out.append(rows("FC_LANG", "fonts.FC_LANG: what fontconfig calls a script's language.", "(&str, &str)", map(pair, fonts.FC_LANG.items())))
    out.append(rows("PREFERRED_FAMILIES", "fonts.PREFERRED_FAMILIES, the best first.", "(&str, &[&str])",
                    [f"({text(k)}, &[{', '.join(map(text, v))}])" for k, v in fonts.PREFERRED_FAMILIES.items()]))
    out.append(rows("WINDOWS_FONTS", "fonts.WINDOWS_FONTS: file and family.", "(&str, &[(&str, &str)])",
                    [f"({text(k)}, &[{', '.join(map(pair, v))}])" for k, v in fonts.WINDOWS_FONTS.items()]))
    out.append(rows("WINDOWS_LATIN_FONTS", "fonts.WINDOWS_LATIN_FONTS.", "(&str, &str)", map(pair, fonts.WINDOWS_LATIN_FONTS)))
    out.append(rows("SHAPING_SCRIPTS", "drawtext.SHAPING_SCRIPTS: their marks are put in place by harfbuzz.", "&str", sorted(map(text, drawtext.SHAPING_SCRIPTS))))
    out.append(rows("RIGHT_TO_LEFT", "unicodedata.bidirectional: R or AL.", "(u32, u32)",
                    map(hexed, spans(c for c in range(0x110000) if unicodedata.bidirectional(chr(c)) in ("R", "AL")))))
    folded = [(c, chr(c).casefold()) for c in range(0x110000) if chr(c).casefold() != chr(c).lower()]
    out.append(rows("CASEFOLD", "`str.casefold()` where it differs from `str.lower()`.", "(u32, &str)", [f"({c:#x}, {text(t)})" for c, t in folded]))
    out.append(rows("FILLER_WORDS", "decision.FILLER_WORDS: what `silence --filler` takes out, by language.", "(&str, &[&str])",
                    [f"({text(k)}, &[{', '.join(map(text, sorted(v - NOT_BY_DEFAULT.get(k, set()))))}])" for k, v in sorted(decision.FILLER_WORDS.items())]))
    out.append(rows("FILLER_AMBIGUOUS", "decision.FILLER_AMBIGUOUS: words of a list that are ordinary words as well.", "(&str, &[&str])",
                    [f"({text(k)}, &[{', '.join(map(text, sorted(v)))}])" for k, v in decision.FILLER_AMBIGUOUS.items()]))
    out.append(rows("FILLER_DISCOURSE_MARKERS", "decision.FILLER_DISCOURSE_MARKERS: words that are asked for by name.", "(&str, &[&str])",
                    [f"({text(k)}, &[{', '.join(map(text, v))}])" for k, v in decision.FILLER_DISCOURSE_MARKERS.items()]))
    out.append(f"/// emoji.EMOJI_ASSET_HINT.\npub const EMOJI_ASSET_HINT: &str = {text(emoji.EMOJI_ASSET_HINT)};\n")
    new, path = "\n".join(out), ROOT / "src" / "text_tables.rs"
    if args.check:
        same = path.exists() and path.read_text(encoding="utf-8") == new
        print("src/text_tables.rs is current" if same else "src/text_tables.rs is out of date: run tests/gen_text_tables.py")
        return not same
    path.write_text(new, encoding="utf-8")
    print(f"{path}: {len(new)} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
