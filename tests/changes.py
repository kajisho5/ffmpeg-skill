"""What 5.0 does another way than 4.x, as code: how a call written for 4.x is written now, and how an
answer of 4.x is given now. compare.py reads the reference through this, so whatever else differs is a
defect. docs/changes-5.0.md says the same to a reader, and tests/changed.py runs the new forms by
themselves, where there is nothing in 4.x to compare them with."""
import json
import os
import re
import shutil
from pathlib import Path

# the places whose own length 4.x cut a longer video at
CUT_AT = ("reels", "x", "tiktok", "shorts", "linkedin", "ig", "instagram", "twitter", "youtube-shorts", "yt-shorts")


# A word of Python in a sentence of 5.0's: something was printed that is no text. {the line: the first call that said it}
OF_PYTHON = {}


def listen(cmd, stdout, stderr):
    """Keep what a run of 5.0 says in Python's words: None, True, False."""
    if Path(cmd[0]).name.startswith("python"):
        return

    def sentences(v):
        if isinstance(v, dict):
            for k, x in v.items():
                if k not in ("commands", "command", "argv", "cmd", "tags", "text"):
                    yield from sentences(x)
        elif isinstance(v, list):
            for x in v:
                yield from sentences(x)
        elif isinstance(v, str):
            yield v
    try:
        said = list(sentences(json.loads(stdout)))
    except ValueError:
        said = stdout.splitlines()
    for line in said + [ln for ln in stderr.splitlines() if not re.match(r"\s*(\[dry-run\] )?\$ ", ln)]:
        if re.search(r"\b(None|True|False)\b|Traceback", line.replace("word_timestamps=True", "")):  # that is an option of another program
            OF_PYTHON.setdefault(line[:200], " ".join(map(str, cmd))[-160:])


def _value(argv, *names):
    """Where an option's value is: (index, value, the option as `--name=` or None), or None."""
    for i, a in enumerate(argv):
        for n in names:
            if a == n and i + 1 < len(argv):
                return i + 1, argv[i + 1], None
            if a.startswith(n + "="):
                return i, a[len(n) + 1:], n + "="
    return None


def call(tool, argv, name=""):
    """(the case for 4.x, the case for 5.0), or None where 5.0 answers it in a way of its own."""
    old, new = list(argv), list(argv)
    if any(re.match(r"-\.?\d", a) and not re.fullmatch(r"-(\d+(\.\d+)?|\.\d+)", a) for a in argv):
        return None  # a value below zero with a unit, an exponent or a second number: an option to 4.x
    if tool == "redact" and (at := _value(new, "--rect")):
        i, value, joined = at
        numbers = re.fullmatch(r"(\d+)[:,x](\d+)[:,x](\d+)[:,x](\d+)", value)
        if not numbers or {"--x", "--y", "--width", "--height"} & set(new) or max(map(len, numbers.groups())) > 9:
            return None
        words = [w for pair in zip(("--x", "--y", "--width", "--height"), numbers.groups()) for w in pair]
        new[i if joined else i - 1:i + 1] = words
    if tool == "audio" and (at := _value(new, "--denoise-strength")):
        i, value, joined = at
        if joined or not 20 <= float(value) <= 60:
            return None
        new[i - 1:i + 1] = ["--denoise-floor", "-" + value]
    if tool in ("caption", "graphics") and (at := _value(new, "--color", "--outline-color", "--highlight-color", "--upcoming-color",
                                                         "--primary", "--text-color")) and at[1].isalpha() and not re.fullmatch("[0-9a-fA-F]{6}", at[1]):
        return None  # a colour by its name
    if tool == "graphics" and name in ("title --brand with a bad colour", "title --brand with a safe_margin string"):
        return None  # "red" is a colour now, and a margin that is no number is said; 4.x met that with a traceback
    if tool == "caption" and any("\U0001f389" in a for a in argv) and "--emoji-assets" not in argv:
        return None  # an emoji has its colours now: tests/emoji.py
    if tool == "audio" and any(a.startswith("WRITE:") and "NaN" in a for a in argv):
        return None  # no JSON
    if tool == "loop" and (at := _value(new, "--times")) and at[1].isdigit() and int(at[1]) > 100000:
        return None  # 4.x wrote for half an hour, and was stopped
    if tool == "verify" and ("--timeout" in argv and "0.01" in argv or "TEXT.mp4/x" in argv):
        return None  # how far a run gets in no time at all; and a traceback
    if tool in ("overlay", "crop") and (at := _value(new, "--position", "--rect")) and re.search(r"\d{19}", at[1]):
        return None  # farther than any picture reaches: refused, where 4.x wrote a file without the layer
    if tool == "fit" and ((at := _value(new, "--aspect")) and max(map(len, at[1].split(":"))) > 30 or name == "a number with its unit"):
        return None
    if tool == "export" and "--allow-long" in argv and (at := _value(old, "--preset")) and at[1] not in CUT_AT:
        return None  # it is taken and does nothing
    if tool == "export" and (at := _value(old, "--preset")) and at[1] in CUT_AT and "--allow-long" not in old:
        old.append("--allow-long")
    if tool == "check" and not any(a.startswith("--platform") for a in argv):
        # no place means none now; 4.x took YouTube's rules and softened them
        old, new = old + ["--platform", "youtube"], new + ["--platform", "youtube"]
    if tool == "waveform" and (at := _value(old, "--platform")) and at[2] is None:
        old[at[0]] = at[1].lower()  # capitals are taken
    if tool in ("fit", "crop") and (at := _value(old, "--rect")) and re.fullmatch(r"\d+x\d+", at[1]) and at[2] is None:
        old[at[0]] = at[1].replace("x", ":")  # a size is taken as it is said
    if tool == "join" and (at := _value(new, "--allow-silent")):
        i, value, joined = at
        if joined or not re.fullmatch(r"[1-9]\d*(,[1-9]\d*)*", value):
            return None
        new[i] = ",".join(str(int(n) - 1) for n in value.split(","))  # counted from 0, as in the result
    return old, new


def reference(py_root: Path, into: Path) -> Path:
    """4.x to render with, in a folder of its own: its templates asked for the loudness twice, in a stage
    before the export and in the export, and 5.0's leave it to the export."""
    into.mkdir()
    for f in py_root.iterdir():
        if f.name == "scripts":
            shutil.copytree(f, into / f.name, ignore=shutil.ignore_patterns("__pycache__"))
        elif f.name != "templates" and not f.name.startswith("."):
            os.symlink(f, into / f.name)
    (into / "templates").mkdir()
    for f in (py_root / "templates").glob("*.json"):
        t = json.loads(f.read_text(encoding="utf-8"))
        if "export" in t:
            t.pop("loudness", None)
        (into / "templates" / f.name).write_text(json.dumps(t, ensure_ascii=False), encoding="utf-8")
    return into


def project(p):
    """A project 4.x wrote, from a template or to start with: where it goes is said once."""
    export, check = p.get("export") or {}, p.get("check") or {}
    place = check.get("platform") if "template" in p or export.get("preset") == check.get("platform") else None
    if not place:
        return p
    if "template" not in p:  # its loudness was the place's own
        p = {k: v for k, v in p.items() if k != "loudness"}
    export = {k: v for k, v in export.items() if (k, v) not in (("preset", place), ("normalize", True))}
    check = {k: v for k, v in check.items() if (k, v) != ("platform", place)}
    rest = {k: v for k, v in p.items() if k not in ("template", "export", "check")}
    return {"platform": place, **rest, **({"export": export} if export else {}), **({"check": check} if check else {})}


def two_answers(p):
    """Whether 5.0 refuses this project for saying two things about one, which 4.x read one of."""
    if not isinstance(p, dict):
        return False
    captions, frame, fit = (p.get(k) if isinstance(p.get(k), dict) else {} for k in ("captions", "frame", "fit"))
    layers = [o for o in p.get("overlays") or [] if isinstance(o, dict)] if isinstance(p.get("overlays"), list) else []
    return (sum(bool(captions.get(k)) for k in ("text", "srt", "ass")) > 1
            or any(frame.get(k) and fit.get(k) and frame[k] != fit[k] for k in ("aspect", "fit", "width", "height", "fps"))
            or any(sum(bool(o.get(k)) for k in ("logo", "image", "text", "video")) > 1 for o in layers))


def plan(text):
    """A case's own plan (or project), in the version 5.0 writes."""
    return re.sub(r'("plan_version": "?)(\d)', lambda m: m[1] + str(int(m[2]) + 1), text)


def _written(name, text, new):
    """What a file of a render holds: a project, a record, or a line per record."""
    if name.endswith((".json", ".jsonl")):
        try:
            values = [json.loads(line) for line in text.splitlines()] if name.endswith(".jsonl") else [json.loads(text)]
        except ValueError:
            return text
        if not new and name in ("w.json", "i.json"):  # what --write-project and --init wrote
            values = [project(v) for v in values]
        return [document("render", v, new) for v in values]
    return text


def probed(text, new):
    """What probe printed: 5.0 says that it went well, and lists several files under a name."""
    try:
        v = json.loads(text)
    except ValueError:  # --compact: the size a player shows, and the stored one where it is another
        return document("probe", re.sub(r"\d+x\d+( @[^|]*?) \(stored (\d+x\d+)\)", r"\2\1", text), new)
    if new and isinstance(v, dict) and v.get("status") == "completed":
        v = v["files"] if "files" in v else {k: x for k, x in v.items() if k != "status"}
    return document("probe", v, new)


def rendered(o, new, tool="render"):
    """A render's outcome: as outcome(), with the files it left read as well."""
    if not new:
        o = dict(o, said=[s for s in o["said"] if "--normalize on by default" not in s]) if "said" in o else o
    o = outcome(tool, o, new)
    o["files"] = {k: _written(k, v, new) if isinstance(v, str) else document(tool, v, new) for k, v in o["files"].items()}
    if isinstance(o.get("doc"), dict):
        o["doc"].pop("preview", None)  # with --fast 5.0 says that it is one, 4.x said so of its steps alone: tests/changed.py
        if o["doc"].get("status") == "failed" and isinstance(o["doc"].get("notes"), list):
            o["doc"]["notes"] = [n for n in o["doc"]["notes"] if not str(n).endswith("was written before this went wrong")]
            if not o["doc"]["notes"]:
                del o["doc"]["notes"]
    doc = o.get("doc")
    if isinstance(doc, dict) and str(doc.get("output")).endswith(".json") and isinstance(doc.get("output_identity"), dict):
        doc["output_identity"]["size"] = 0  # a project, which is shorter now
    return o


# what a batch is asked for that 4.x met with a traceback, or that means something else now: tests/changed.py has it
OWN_BATCHES = re.compile(r"nested: three deep, inside|a work directory that is a file|an output_dir that is a file|glob \"\.\"|--timeout that runs out|"
                         r"a project whose clips? (is|are) |a step that names no \{out\}, text|roots: a project outside|a step that is no number")


def batched(o, new, tool="batch"):
    """A batch's outcome, or that of another tool in its place. Its text: 4.x named an output for a file that has none,
    and no reason."""
    if tool == "probe" and isinstance(o.get("doc"), dict):
        o = dict(o, doc=probed(json.dumps(o["doc"]), new))
        tool = "batch"
    o = rendered(o, new, tool)
    for name, rows in o["files"].items():
        if name.endswith(".ffskill_cache.json") and isinstance(rows, list):  # what is kept says what would have been written
            for _, row in (r for r in rows if isinstance(r, list) and len(r) == 2 and isinstance(r[1], dict)):
                if row.get("ok") is not True or row.get("written") is False:
                    row["output"] = None
                if new:
                    row.pop("preview", None)
    if new:  # each row says that it is a preview, 4.x said it of all of them
        for r in (o.get("doc") or {}).get("results") or [] if isinstance(o.get("doc"), dict) else []:
            r.pop("preview", None)
    if isinstance(o.get("stdout"), str):
        text = re.sub(r"^(OK   .*?)(?: ->)? \(no output: the steps only read it\)", r"\1 -> nothing", o["stdout"], flags=re.M)
        if new:
            text = re.sub(r"^FAIL (.*?): .*", r"FAIL \1", re.sub(r"^LEFT (.*) \(.*\)$", r"FAIL \1", text, flags=re.M), flags=re.M)
        else:
            text = re.sub(r"^FAIL (.*) -> .*", r"FAIL \1", text, flags=re.M)
        o["stdout"] = text
    return o


# ---- a document of 4.x as 5.0 gives it ----------------------------------------------------------

_CUT_TWICE = ("duration_error_ms", "requested_duration", "output_duration", "keyframe_snapped", "least_exact_precision")


def _probe(d):
    """A file's description: lists for its tracks, every count in one place."""
    subs = d.pop("subtitle_stream_details", [])
    d["stream_counts"] = dict(d.get("stream_counts") or {}, subtitle=len(subs), data=d.pop("data_streams", 0) or 0)
    d["subtitle_streams"] = subs
    d.setdefault("audio_streams", [])


def _levels(d):
    """loudnorm's own words as numbers."""
    silent, short = bool(d.pop("silent", False)), bool(d.pop("too_short", False))

    def number(key):
        v = d.pop(key, None)
        try:
            v = float(v)
        except (TypeError, ValueError):
            return None
        return None if silent or v in (float("inf"), float("-inf")) or (short and key != "input_tp") else v
    out = {"lufs": number("input_i"), "tp": number("input_tp"), "lra": number("input_lra"), "silent": silent}
    if short:
        out["too_short"] = True
    for k in ("input_thresh", "target_offset"):
        d.pop(k, None)
    d.update(out)


def _step(d):
    reason = d.get("reason") if isinstance(d.get("reason"), str) else ""
    if reason.startswith("not_measured") or reason == "source_alpha_unmeasured":
        d.pop("reason")
        d.pop("attribution", None)
        d.setdefault("measured", None)
        d["ok"] = None
        d["unmeasured"] = "<why>"
    if d.get("step") == "loudness":
        for k in ("lufs", "tp", "target_lufs", "target_tp"):
            d.pop(k, None)
        measured = d.get("measured")
        if isinstance(measured, dict):
            d["measured"] = {k: None if v == "-inf" else v for k, v in measured.items()}


_CARRIED = ("subtitles", "chapters", "cover_art", "audio_channels", "attachments", "video_streams", "creation_time",
            "audio_language", "timecode")


_BY_PLACE = ("duration", "aspect", "resolution", "fps", "video codec", "colour", "file size", "subtitles", "chapters", "loudness", "true peak")


def _rows(d, new):
    """check's rows: what nothing is asked of is shown and not counted."""
    rows = []
    assumed = any(str(n).startswith("no --platform given: youtube's") for n in d.get("notes") or [])
    if assumed:  # none now, and the file is described
        d["platform"], d["failed"] = None, d["failed"] - sum(r["status"] == "FAIL" and r["check"] in _BY_PLACE for r in d["checks"])
        d["notes"] = [n for n in d["notes"] if not n.startswith("no --platform given")]
    no_place = d.get("platform") in (None, "custom")
    for r in d["checks"]:
        name, status = r["check"], r["status"]
        if no_place and name == "audio" and ", silent" not in str(r["value"]):
            continue  # nothing asks for sound there
        if assumed and name in _BY_PLACE:
            continue
        if status == "INFO" or (not new and (r["expected"] == "any" or (name == "subtitles" and r["value"] == "none")
                                             or (name == "chapters") or (name == "colour" and d.get("platform") in ("podcast", "custom")))):
            continue
        r = {k: v for k, v in r.items() if k not in ("kind", "id", "measured", "limit", "unit")}
        if status == "PASS":
            r["fix"] = r["reason"] = ""
        if isinstance(r["value"], str):
            r["value"] = re.sub(r"^-inf (LUFS|dBTP)$", "silent", r["value"])
            r["value"] = re.sub(r", silent \(.*\)$", ", silent", r["value"])
            if name == "colour":
                r["value"] = re.sub(r"^None/None\b", "untagged", r["value"]).replace("None", "untagged")
        rows.append(r)
    d["checks"] = rows
    d["warnings"] = sum(r["status"] == "WARN" for r in rows)
    if no_place:
        d["platform"] = None
        # the loudness is measured and shown there too, and what may be named is said
        d["commands"] = [c for c in d.get("commands", []) if "-f null -" not in c]
        d["notes"] = [n for n in d.get("notes", []) if not n.startswith("no place and no limit")]
        if not d["notes"]:
            del d["notes"]


def _offsets(tool, d):
    """sync and multicam: one shape."""
    if tool == "sync" and "sources" in d:
        for k in ("second", "offset_seconds", "confidence", "meaning", "drift", "drift_skipped_reason"):
            d.pop(k, None)
        d["sources"] = [{"path": s["path"], "offset_seconds": s["offset_s"], "confidence": s["confidence"],
                         **({"ppm": s["drift_ppm"], "why": s["drift_skipped_reason"]} if "drift_ppm" in s else {})}
                        for s in d["sources"]]
    if tool == "multicam" and "offsets_seconds" in d:
        offsets, sure = d.pop("offsets_seconds"), d.pop("confidence")
        ppm, why = d.pop("drift_ppm", None), d.pop("drift_skipped_reason", None)
        d["reference"] = d["inputs"][0]
        d["sources"] = [{"path": p, "offset_seconds": offsets[i], "confidence": max(0.0, min(1.0, sure[i])),
                         **({"ppm": ppm[i], "why": why[i]} if ppm is not None else {})}
                        for i, p in enumerate(d["inputs"]) if i]


def _aligned(d):
    """5.0's sources in the form _offsets() gives those of 4.x."""
    for s in d["sources"]:
        s.pop("meaning", None)
        if "drift" in s:
            drift = s.pop("drift")
            s["ppm"], s["why"] = drift and drift["ppm"], s.pop("unmeasured", {}).get("drift")


def _refusal(text):
    """A line about a call that cannot be read, in neither side's words: what is not known, what is missing."""
    m = re.fullmatch(r"(\s*(?:error: )?)unrecognized arguments: (.*)", text)
    if m:
        words = [w for w in m[2].split() if w != "--"]
        words = [w for before, w in zip([""] + words, words) if w.startswith("-") or not before.startswith("-")]
        return f"{m[1]}not known: {' '.join(sorted(words))}"
    m = re.fullmatch(r"(\s*(?:error: )?)(?:make short|[a-z]+) (?:has no (--?\w[^;]*?))?(?: and )?(?:does not take ([^;]*?))?(?:; .*)?", text)
    if m and (m[2] or m[3]):
        return f"{m[1]}not known: {' '.join(sorted((m[2] or '').replace(',', '').split() + (m[3] or '').split()))}"
    m = re.fullmatch(r"(\s*(?:error: )?)the following arguments are required: (.*)", text)
    if m:
        return f"{m[1]}missing: {m[2]}"
    m = re.fullmatch(r"(\s*(?:error: )?)[a-z]+ needs ((?:a |one file or more|-).*)", text)
    if m:
        for ours, theirs in (("one file or more", "paths" if "verify" in text else "inputs"), ("a reference file", "reference"), ("a second file", "second"), ("a folder", "folder"),
                             ("a file", "input"), (" and ", ", ")):
            text = text.replace(ours, theirs)
        return f"{m[1]}missing: " + text.split(" needs ", 1)[1]
    return text


def _told_offsets(tool, text, new):
    """How far recordings are apart, a line each: 4.x named the reference too, and had three ways to say it."""
    out = []
    for line in text.splitlines():
        m = re.fullmatch(r"(\S+): ([+-][\d.]+)s(?: \(.*starts.*?\))?,? \(?confidence ([\d.]+)\)?(?:, drift (.*))?", line)
        if m and not (tool == "multicam" and not new and m[2] == "+0.000" and m[3] == "1.00" and not out):
            out += [f"{m[2]}s, confidence {m[3]}"] + ([f"drift: {m[4]}"] if m[4] else [])
        elif not m:
            out.append(re.sub(r"^(drift: .*\)), confidence [\d.]+$", r"\1", line))
    return "\n".join(out) + ("\n" if text.endswith("\n") else "")


def _either(text):
    """A sentence of either side: a reason 4.x cut in the middle of a word, and the version each knows."""
    text = re.sub(r"^(\s*)[a-z_]+(?:\.py)?: error: ", r"\1error: ", text)
    text = _refusal(re.sub(r"^(\s*error: )argument ", r"\1", text))
    text = re.sub(r"(the dry run did not complete \(.{100}).*(\); its stages)", r"\1\2", text)
    text = re.sub(r"colour must be six hex digits RRGGBB \(e\.g\. FFD200 or #ffd200\), got ('.*?'); colour names are not accepted here", r"\1 is no colour", text)
    text = re.sub(r"('.*?') is no colour( \(did you mean \w+\?\))?: give a name \(yellow, navy\) or six hex digits \(FFD200, #ffd200\)", r"\1 is no colour", text)
    text = re.sub(r"(nor six or eight hex digits; use a name such as) \w+", r"\1 white", text)
    text = re.sub(r"^(wrote \S+\.html) \(\d+ KB\)", r"\1", text)
    text = re.sub(r"--allow-silent( takes input numbers|'?.*'?: no input of this call).*", "--allow-silent: no such clip", text)
    text = re.sub(r"\b(\d+) of \d+ (\w+ )?checks failed", r"\1 checks failed", text)  # the shown ones do not count
    # Python's reader takes NaN for a number and the project was refused later; JSON has no such word
    text = re.sub(r"cannot read project: NaN is no JSON value: .*", "clips[0]: speed must be a positive number, got nan", text)
    if "invalid choice: " in text:  # a number's choices, which newer Pythons quote and older ones do not
        text = re.sub(r"'(-?\d+)'", r"\1", text)
    return re.sub(r"(plan_version '?)\d('?) is not \d", r"\1N\2 is not M", text)


def ordinary(text):
    """Python's own words (None, True) as 5.0 says them."""
    if re.search("None|True|False", text):
        for was, now_ in (("None NonexNone @ None None", "no picture"), ("audio None Nonech", "no sound"), ("Nones, ", "length unknown, "),
                          ("largest unchanged window None dB", "no unchanged window"), ("plan done: None", "plan done"),
                          ("karaoke=True", "karaoke=yes"), ("karaoke=False", "karaoke=no"), ("got True", "got true"), ("got bool True", "got bool true"),
                          ("got False", "got false"), ("got bool False", "got bool false"), ("transfer=None", "transfer=unknown"),
                          ("primaries=None", "primaries=unknown"), ("dolby_vision=None", "dolby_vision=unknown"), ("dolby_vision=True", "dolby_vision=yes"),
                          ("dolby_vision=False", "dolby_vision=no"), (", None/None, ", ", unknown/unknown, "), ("audio None ", "audio unknown "),
                          ("ffmpeg-skill: None (a", "ffmpeg-skill: nothing (a"), (" x None", " x nothing"), ("got None", "got nothing")):
            text = text.replace(was, now_)
    return text


def _sayings(tool, text):
    """A sentence of 4.x."""
    text = _either(text).replace("an approximate SSIM fit (docs/design-decisions.md)", "an approximate SSIM fit")
    text = ordinary(text)
    if tool in ("join", "render", "batch"):
        text = re.sub(r" at #\d+(?:, #\d+)*", lambda m: f", {m[0].count('#')} times", text)
        text = re.sub(r"(?<![\w.])#\d+ (?=\S)", "", text)
    if tool == "redact":
        text = text.replace("give the rectangle as --rect X:Y:W:H (four whole numbers) or as --x --y --width --height",
                            "give the rectangle: --x --y --width --height, in pixels of the picture as it is shown")
    if tool == "audio":
        text = text.replace("--denoise-strength", "--denoise-floor")
    if "the keys read: " in text:  # of a brand file: the one no tool reads, and an old name
        text = text.replace(" loudness,", "").replace(", styles", "")
    if tool in ("render", "batch"):
        text = re.sub(r"^(\s*→ export .*) --normalize\b", r"\1", text)
        text = re.sub(r"^(\s*)-> ffmpeg-skill (\w+) ", r"\1→ \2 ", text)
        if "unknown key" in text:
            text = text.replace("snap, template, transition)", "snap, transition)").replace("overlays, silence, snap", "overlays, platform, silence, snap")
            text = text.replace("(valid keys: aspect, duration, fit, fps, height, method, smooth, width)", "(valid keys: duration, method, smooth)")
    if tool in ("export", "render", "batch"):
        text = text.replace("non_av_streams lists them", "source_carry lists them")
        text = text.replace("could not be measured after --normalize", "could not be measured after it was levelled")
        text = text.replace("--normalize: loudness failed:", "the sound could not be levelled:")
        text = text.replace("[dry-run] --normalize: ", "[dry-run] ").replace(" (integrated loudness -inf, ", " (")
        text = text.replace("--normalize: the levelled file", "the levelled file")
    text = text.replace("audio is silent (integrated loudness -inf)", "audio is silent")
    return text


def _both(tool, d, new):
    """What both sides are brought to: a dictionary, its children done."""
    if "plan_version" in d or "made_by" in d:  # a plan, a cache's entry: whose they are is in them now
        for k in ("plan_version", "made_by", "supported"):
            d.pop(k, None)
    if "skill" in d and "stage" in d:
        del d["skill"]
    if d.get("exit_code") == 2 and isinstance(d.get("error"), dict):
        d["error"].pop("hint", None)  # each side teaches in its own way
    if d.get("audio_peak") == 0.0 == d.get("audio_rms"):  # what is not there was not measured
        d["audio_peak"] = d["audio_rms"] = None
    if new and tool == "loudness" and "target" in d and isinstance(d.get("result"), dict) and d["result"].get("lufs") is None:
        del d["result"]  # of a version that is only planned
    if new and isinstance(d.get("notes"), list):  # an old key of a brand file is read, and named
        kept = [n for n in d["notes"] if "its one name now" not in str(n)]
        if kept != d["notes"]:
            d["notes"] = kept
            if not kept:
                del d["notes"]
    if isinstance(d.get("diagnostics"), dict) and d["diagnostics"].get("warnings") == []:
        d["diagnostics"] = {k: v for k, v in d["diagnostics"].items() if k != "warnings"}
        if not d["diagnostics"]:
            del d["diagnostics"]
    if "check" not in d and isinstance(d.get("checks"), list) and "failed" in d:
        _rows(d, new)
    if "display_aspect" in d:
        for k in ("display_width", "display_height", "hdr_signal"):
            d.pop(k, None)
        if (d.get("rotation") or 0) % 180:
            d["display_aspect"] = "<as shown>"  # 4.x said the stored picture's
    if "step" in d and "unmeasured" in d:
        d["unmeasured"] = "<why>"
    if tool in ("export", "render", "batch") and isinstance(d.get("verification"), list):  # what a place takes is said, not verified
        d["verification"] = [s for s in d["verification"]
                             if not (isinstance(s, dict) and s.get("step") == "duration" and isinstance(s.get("expected"), dict) and "max" in s["expected"])]
    if new and (tool in ("join", "broll") or tool == "export" and str(d.get("output")).endswith(".gif")):
        d.pop("source_carry", None)  # 4.x did not say what a GIF, several clips in a row or one with a cutaway lose
    carry = d.get("source_carry")
    if isinstance(carry, dict):
        gone = [x["item"] if isinstance(x, dict) else x for x in carry["dropped"]]
        carry = {k: [i for i in v if i in _CARRIED] for k, v in (("kept", carry["kept"]), ("dropped", gone))}
        d["source_carry"] = carry
        if not carry["kept"] and not carry["dropped"]:
            del d["source_carry"]
    if isinstance(d.get("error"), dict):
        e = d["error"]
        part = {"encoder_missing": "encoder", "filter_missing": "filter"}.get(e.get("reason"))
        if part:
            told = e.get("details") or {}
            names = told.get("names") or told.get("encoders") or ([told["name"]] if told.get("name") else [])
            e.update(kind="missing_tool", code="DEPENDENCY_MISSING", details={"component": part, "names": names})


def document(tool, value, new=False):
    """A document (or a part of one) of 4.x in 5.0's form; with `new`, one of 5.0 without what 4.x had no
    word for."""
    if isinstance(value, float):
        return float(f"{value:.9g}")  # a sum of many can differ after that
    if isinstance(value, list):
        return [document(tool, v, new) for v in value]
    if isinstance(value, str):
        if tool in ("sync", "multicam") and ", confidence " in value.replace(" (confidence", ", confidence"):
            value = _told_offsets(tool, value, new)
        if new:
            value = re.sub(r"\d+x\d+ \(stored (\d+x\d+)\)", r"\1", _either(value))  # 4.x said the stored size
            return re.sub(r"('[^']*') is not a time; .* are$", r"invalid float value: \1", value, flags=re.M)
        return _sayings(tool, value)
    if not isinstance(value, dict):
        return value
    d = {k: document(tool, v, new) for k, v in value.items()}
    if not new:
        if isinstance(d.get("warnings"), list):
            _left_out(d, "normalize_on_by_default")
        if "subtitle_streams" in d and "video" in d and "tags" in d:
            _probe(d)
        if "input_i" in d:
            _levels(d)
        elif set(d) == {"input_tp"}:  # the details of a sound too short to measure
            d["tp"] = float(d.pop("input_tp"))
        if "step" in d:
            _step(d)
        if "least_exact_precision" in d:
            for k in _CUT_TWICE:
                d.pop(k)
        if "data_streams" in d and "subtitle_streams" in d:  # a file that is not there yet
            d["audio_streams"] = d.pop("data_streams")
        if d.get("encoder") == "copy":
            d.pop("preview", None)  # nothing was encoded, so nothing in a hurry
        d.pop("dropped_non_av_streams", None)
        d.pop("non_av_streams", None)
        if isinstance(d.get("commands"), int) and "status" in d:
            d["command_count"] = d.pop("commands")
        if "status" in d:
            _offsets(tool, d)
        if tool == "report" and "report" in d:
            d["output"] = d.pop("report")
        if "planned_waveforms" in d:
            d["waveforms"] = d.pop("planned_waveforms")
        if tool == "loudness" and "loudnorm_mode" in d and d.get("dry_run"):
            d["result"] = {"lufs": None, "tp": None, "lra": None, "loudnorm_mode": d.pop("loudnorm_mode")}
        if "target_lufs" in d and "normalized" in d:  # export's loudness
            if d.pop("reason", None) == "not_measured":
                d.pop("measured", None)
                d["unmeasured"] = {"lufs": "too_short" if d.pop("too_short", False) else "unreadable"}
            for k in ("lufs", "tp"):
                d[k] = None if d.get(k) == "-inf" else d.get(k)
        if tool in ("batch", "render") and {"file", "output", "ok"} <= set(d) and (d["ok"] is not True or d.get("written") is False):
            d["output"] = None
    elif tool in ("sync", "multicam") and "sources" in d and "reference" in d:
        _aligned(d)
    if new and tool == "export" and "status" in d:
        _within_length(d)
        if "command_count" in d and isinstance(d.get("summary"), dict):
            d["summary"].pop("lufs", None)  # the brief form says how loud it is as well
    _both(tool, d, new)
    return d


def report_page(html):
    """A report's page without the rows nothing asks for, which 5.0 shows and does not count."""
    if not isinstance(html, str):
        return html

    def held(row):
        status, check, value, expected = re.findall(r"<td[^>]*>(.*?)</td>", row[0])[:4]
        shown = not status or expected == "any" or check == "chapters" or (check == "subtitles" and value == "none")
        if shown or (check == "colour" and "podcast" in html):
            return ""
        return re.sub(r", silent \([^<]*\)", ", silent", re.sub(r"-inf (?:LUFS|dBTP)", "silent", row[0]))
    return re.sub(r"<tr class='(?:pass|warn|fail|info)'>.*?</tr>", held, html)


def _left_out(d, code):
    d["warnings"] = [w for w in d["warnings"] if not (isinstance(w, dict) and w.get("code") == code)]


def _within_length(d):
    """What export says of a place's length, where 4.x cut the video to it."""
    warnings = (d.get("diagnostics") or {}).get("warnings", [])
    over = [w["message"] for w in warnings if w.get("code") == "length_over_limit"]
    if over:
        rest = [w for w in warnings if w.get("code") != "length_over_limit"]
        d["diagnostics"]["warnings"] = rest
        if not rest:
            del d["diagnostics"]["warnings"]
        if not d["diagnostics"]:
            del d["diagnostics"]
        d["notes"] = [n for n in d.get("notes", []) if n not in over]
        if not d["notes"]:
            del d["notes"]


def _table(text):
    """check's table for a reader: the rows held against something."""
    out = []
    no_place = " \u2014 custom" in text
    for line in text.replace(" \u2014 custom", "", 1).splitlines():
        if no_place and re.match(r"  PASS (colour|audio) ", line):
            continue
        if re.match(r"  (PASS|WARN|FAIL) ", line):
            if "(expected any)" in line or re.match(r"  WARN (subtitles +none|chapters) ", line):
                continue
            line = line.replace("  [judgement]", "")
        elif line.startswith("       ") or line.startswith("  note: no place and no limit"):
            continue
        out.append(re.sub(r"  +", "  ", re.sub(r"^  \d+ checks, (\d+) failed, \d+ warnings", r"  \1 failed", line)))
    return "\n".join(out)


_NO_PICTURE = ("audio", "check", "cropdetect", "look", "loudness", "metadata", "probe", "proxy", "report", "scenes", "sync", "verify")


def _shown(v):
    """Sentences 5.0 says otherwise, and a long command, which is shown by what it writes: all of it is in `commands`."""
    if isinstance(v, dict):
        return {k: _shown(x) if k != "said" else [_shown(x) for x in v[k] if not str(x).endswith("was written before this went wrong")] for k, x in v.items()}
    if isinstance(v, list):
        return [_shown(x) for x in v]
    if isinstance(v, str):
        v = re.sub(r" \(\d+ characters, all of them with --json\)$", "", v)
        # on Windows the program is 'C:\\...\\ffmpeg.EXE', in quotes where it is written out
        v = re.sub(r"^(\s*\$ )(?:'[^']*ffmpeg\.exe'|\S*ffmpeg(?:\.exe)?) .* (\S+)$", r"\1ffmpeg ... \2", v, flags=re.IGNORECASE)
        v = re.sub(r"(?:hint: )?(?:--?[\w-]+ is not an option of this tool|ffmpeg-skill [a-z]+ --help lists what it takes)", "<its options>", v)
        v = v.replace(" is past 9007199254740 s, where a time is no longer held to the millisecond", " is more than a thousand hours: no file here is that long")
        return v.replace("the following arguments are required: --dir, --pattern", "sequence needs --dir and --pattern")
    return v


def outcome(tool, o, new=False):
    """Everything one side's run left behind, brought to what the other's can be held against."""
    o = _shown(dict(o))
    for key in ("doc", "said", "stdout"):
        if key in o:
            o[key] = document(tool, o[key], new)
    if tool in _NO_PICTURE and isinstance(o.get("doc"), dict):
        o["doc"].pop("preview", None)
    if tool == "check" and isinstance(o.get("stdout"), str):
        o["stdout"] = _table(o["stdout"])
    if tool == "loudness":
        # a filter's figures: their last digits are the system's own sine
        def short(v):
            if isinstance(v, str):
                return re.sub(r"-?\d+\.\d{9,}(e-?\d+)?", lambda m: f"{float(m[0]):.9g}", v)
            return [short(x) for x in v] if isinstance(v, list) else v
        if isinstance(o.get("doc"), dict) and "commands" in o["doc"]:
            o["doc"]["commands"] = short(o["doc"]["commands"])
        if "said" in o:
            o["said"] = short(o["said"])
    if "sidecars" in o:
        o["sidecars"] = {k: re.sub(r'"sequence_frames_sha256": "[0-9a-f]{64}"', '"sequence_frames_sha256": ""', v)
                         for k, v in o["sidecars"].items()}
        if not new:
            o["sidecars"] = {k: _sayings(tool, v) if '"tool": ' in v else v for k, v in o["sidecars"].items()}
    if tool in ("redact", "audio", "join", "export"):  # a plan holds the call as it was given
        o["sidecars"] = {k: re.sub(r'"argv": \[[^\]]*\]', '"argv": []', v) for k, v in o.get("sidecars", {}).items()}
    if new:  # an option given twice is said now: tests/changed.py
        twice = re.compile(r"--[\w-]+ was given \d+ times: only the last counts")
        if isinstance(o.get("said"), list):
            o["said"] = [x for x in o["said"] if not twice.match(str(x))]
        doc = o.get("doc")
        if isinstance(doc, dict) and isinstance(doc.get("notes"), list):
            rest = [n for n in doc["notes"] if not twice.match(str(n))]
            if len(rest) < len(doc["notes"]):
                doc["notes"] = rest
                if not rest:
                    del doc["notes"]
    if "order" in o:
        o["order"] = ["command_count" if k == "commands" else k for k in o["order"]]
    if new and tool == "export" and "said" in o:
        o["said"] = [s for s in o["said"] if "takes (this tool's table" not in s]
    return o
