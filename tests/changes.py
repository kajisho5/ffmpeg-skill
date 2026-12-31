"""What is brought to one form before two versions of the program are held against each other, and where they differ on
purpose. compare.py, compare_render.py, compare_batch.py and compare_words.py run the version that is out and this one
on the same calls: whatever differs and is not in tests/meant.txt is a defect."""
import json
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


# What this version says and the one that is out does not, where it stands in too many answers for tests/meant.txt: keys of
# a result, and lines. Both are emptied when that version is out.
ADDED = ()
SAID = re.compile(r"(?!)")


def alike(v):
    """What differs between two versions that do the same: their number, and the last digits a filter was given, which are
    those of the sine of the system the program was built for."""
    if isinstance(v, dict):
        return {k: "<version>" if k == "made_by" else alike(x) for k, x in v.items() if k not in ADDED}
    if isinstance(v, list):
        return [alike(x) for x in v]
    if isinstance(v, float):
        return float(f"{v:.9g}")
    if isinstance(v, str):
        v = SAID.sub("", v)
        v = re.sub(r'(\\*"made_by\\*": \\*")[\d.]+', r"\1<version>", v)
        return re.sub(r"-?\d+\.\d{9,}(e-?\d+)?", lambda m: f"{float(m[0]):.9g}", v)
    return v


def number(text):
    return tuple(int(n) for n in re.search(r"(\d+)\.(\d+)\.(\d+)", text).groups())


# [(tool, a part of the case's name)] of what the version that is out does another way than this one, on purpose
MEANT = []
MET = []


def read_meant(before, path=ROOT / "tests" / "meant.txt"):
    """The lines of meant.txt that speak of a version after the one that is out: the others are out already."""
    out = number(subprocess.run([str(before), "--version"], capture_output=True, text=True, check=True).stdout)
    for line in path.read_text(encoding="utf-8").splitlines():
        if line.strip() and not line.startswith("#"):
            version, tool, case, why = (w.strip() for w in line.split(" | ", 3))
            assert why, line
            if number(version) > out:
                MEANT.extend((tool, c) for c in (["=" + c.strip() for c in case[1:].split(" ; ")] if case.startswith("=") else [case]))


def meant(tool, name):
    """Whether this difference is one of those; which are met is told at the end."""
    hit = next((m for m in MEANT if m[0] == tool and (m[1][1:] == name if m[1].startswith("=") else m[1] in name)), None)
    if hit:
        MET.append(f"{tool} {name}")
    return hit is not None


# A word of Python in a sentence: something was printed that is no text. {the line: the first call that said it}
OF_PYTHON = {}


def listen(cmd, stdout, stderr):
    """Keep what a run says in Python's words: None, True, False."""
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


def call(tool, argv):
    """A case as it is written now. Many were written for 4.x, which took some of them in other words."""
    new = list(argv)
    if any(re.match(r"-\.?\d", a) and not re.fullmatch(r"-(\d+(\.\d+)?|\.\d+)", a) for a in argv):
        return new
    if tool == "redact" and (at := _value(new, "--rect")):
        i, value, joined = at
        numbers = re.fullmatch(r"(\d+)[:,x](\d+)[:,x](\d+)[:,x](\d+)", value)
        if numbers and not {"--x", "--y", "--width", "--height"} & set(new) and max(map(len, numbers.groups())) <= 9:
            new[i if joined else i - 1:i + 1] = [w for pair in zip(("--x", "--y", "--width", "--height"), numbers.groups()) for w in pair]
    if tool == "audio" and (at := _value(new, "--denoise-strength")) and not at[2] and 20 <= float(at[1]) <= 60:
        new[at[0] - 1:at[0] + 1] = ["--denoise-floor", "-" + at[1]]
    if tool == "check" and not any(a.startswith("--platform") for a in argv):
        new += ["--platform", "youtube"]  # no place means none
    if tool == "join" and (at := _value(new, "--allow-silent")) and not at[2] and re.fullmatch(r"[1-9]\d*(,[1-9]\d*)*", at[1]):
        new[at[0]] = ",".join(str(int(n) - 1) for n in at[1].split(","))  # counted from 0, as in the result
    return new


def plan(text):
    """A case's own plan (or project), in the version that is written now."""
    return re.sub(r'("plan_version": "?)(\d)', lambda m: m[1] + str(int(m[2]) + 1), text)
