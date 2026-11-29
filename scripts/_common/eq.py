"""Typed parametric EQ for audio.py (#804): `--eq` bands and an `--eq-file` curve, checked before ffmpeg runs.

A band is {type, freq_hz, gain_db, q[, order]}: `peak` is ffmpeg's `equalizer`, `lowshelf` / `highshelf` and
`highpass` / `lowpass` are the filters of those names, all IIR biquads, so the sound is not delayed. A curve
on a fixed grid (`octave`, `third_octave`) is one peaking band per grid centre whose gains are solved here so
that the cascade's response at every centre is the gain asked for: neighbouring bands overlap and would add."""
import cmath
import math
import os
import re
from typing import Any, Dict, List, Optional, Tuple

from _common import require_tool, run
from _common.bands import GRIDS
from _common.emit import refuse
from _common.runner import JsonTooDeep, absent_word, read_json

GAIN_RANGE, Q_RANGE, MIN_FREQ, MAX_FREQ, MAX_BANDS = (-24.0, 24.0), (0.1, 20.0), 20.0, 20000.0, 31
NYQUIST_SHARE = 0.45  # a band centred nearer Nyquist than this is bent by the bilinear transform
DEFAULT_Q = {"peak": 1.0, "lowshelf": 0.7071, "highshelf": 0.7071, "highpass": 0.7071, "lowpass": 0.7071}
FILTER = {"peak": "equalizer", "lowshelf": "lowshelf", "highshelf": "highshelf", "highpass": "highpass", "lowpass": "lowpass"}
GRID_Q = {"octave": 0.8, "third_octave": 2.0}  # wide enough that the curve between two centres is not a ripple
FIT_ITERATIONS, FIT_STEP, NEGLIGIBLE_DB = 40, 0.7, 0.005
FILE_MAX_BYTES = 1 << 20
FULL_SCALE_DBFS = -0.01  # a 16-bit sample at the rail is -0.0003 dBFS: from here on a boost has clipped
BAND_HINT = "TYPE:FREQ[:GAIN][:q=Q][:order=1|2], e.g. peak:1000:+3:q=1.0, lowshelf:120:-2, highshelf:8000:+1.5, highpass:40:order=1"


def peak_response_db(f: float, centre: float, gain: float, q: float, rate: float) -> float:
    """The magnitude in dB at `f` of ffmpeg's peaking biquad (RBJ cookbook) centred on `centre`."""
    w0 = 2 * math.pi * centre / rate
    amp, alpha = 10 ** (gain / 40), math.sin(w0) / (2 * q)
    e = cmath.exp(-2j * math.pi * f / rate)
    top = 1 + alpha * amp - 2 * math.cos(w0) * e + (1 - alpha * amp) * e * e
    bottom = 1 + alpha / amp - 2 * math.cos(w0) * e + (1 - alpha / amp) * e * e
    return 20 * math.log10(abs(top / bottom))


def make_band(label: str, kind: Any, freq: Any, gain: Any, q: Any, order: Any, rate: float) -> Dict[str, Any]:
    """One validated band; `label` names it in a refusal. A pass band has no gain; `order` (1 or 2 poles) is its."""
    passes = kind in ("highpass", "lowpass")
    if not isinstance(kind, str) or kind not in DEFAULT_Q or (gain is None) != passes or (order is not None and not passes) or (order == 1 and q is not None):
        refuse("input", "eq_band_invalid", f"{label}: " + (f"type {kind!r} is none of {', '.join(DEFAULT_Q)}" if not isinstance(kind, str) or kind not in DEFAULT_Q else
               "a pass band takes no gain, a peak or shelf band needs one, only a pass band has an order, and order 1 has no q"), hint=BAND_HINT, band=label)
    isnum = lambda v: isinstance(v, (int, float)) and not isinstance(v, bool) and math.isfinite(v)  # noqa: E731
    if not isnum(freq) or not all(v is None or isnum(v) for v in (gain, q)) or order not in (None, 1, 2):
        refuse("input", "eq_band_invalid", f"{label}: frequency, gain and q are finite numbers and order is 1 or 2", hint=BAND_HINT, band=label)
    order = (int(order) if order is not None else 2) if passes else None
    values = {"freq_hz": freq, "gain_db": gain, "q": DEFAULT_Q[kind] if q is None else q}
    top = min(MAX_FREQ, NYQUIST_SHARE * rate)
    for key, (lo, hi) in (("freq_hz", (MIN_FREQ, top)), ("gain_db", GAIN_RANGE), ("q", Q_RANGE)):
        if values[key] is not None and not lo <= values[key] <= hi and not (key == "q" and order == 1):
            refuse("input", "eq_out_of_range", f"{label}: {key} {values[key]:g} is outside {lo:g}..{hi:g}"
                   + (f" (0.45 x the {rate:g} Hz sample rate, or 20 kHz)" if key == "freq_hz" else ""),
                   band=label, field=key, value=values[key], minimum=lo, maximum=hi)
    return {"type": kind, "freq_hz": float(freq), "gain_db": None if passes else float(gain),
            "q": None if order == 1 else float(values["q"]), **({"order": order} if passes else {})}


def parse_band(spec: str, rate: float) -> Dict[str, Any]:
    """`TYPE:FREQ[:GAIN][:q=Q][:order=N]` as a band."""
    kind, *rest = spec.strip().lower().split(":")
    fields = [r for r in rest if "=" not in r]
    opts = dict(r.split("=", 1) for r in rest if "=" in r)
    try:
        numbers = [float(x) for x in fields]
        opts = {k: float(v) for k, v in opts.items()}
        if set(opts) - {"q", "order"} or len(numbers) != (1 if kind in ("highpass", "lowpass") else 2):
            raise ValueError(spec)
    except ValueError:
        refuse("input", "eq_band_invalid", f"--eq {spec!r}: expected {BAND_HINT.split(',')[0]}", hint=BAND_HINT, band=spec)
    return make_band(f"--eq {spec}", kind, numbers[0], numbers[1] if len(numbers) > 1 else None, opts.get("q"), opts.get("order"), rate)


def fit_gains(centres: List[float], targets: List[float], q: float, rate: float, half_width: float) -> Tuple[List[float], float]:
    """The peaking gains whose summed response, averaged in power over each band (`half_width` octaves
    either side of its centre: what a band level measures in noise with equal energy per octave), is `targets`
    (each band's tails add to its neighbours'), by repeated correction, and the largest error left in dB."""
    gains = list(targets)
    spots = [2 ** (half_width * k) for k in (-0.8, -0.4, 0.0, 0.4, 0.8)]

    def error(i: int) -> float:
        power = sum(10 ** (sum(peak_response_db(centres[i] * s, c, g, q, rate) for c, g in zip(centres, gains)) / 10) for s in spots)
        return targets[i] - 10 * math.log10(power / len(spots))
    for _ in range(FIT_ITERATIONS):
        for i in range(len(centres)):
            gains[i] += FIT_STEP * error(i)
    return gains, max(abs(error(i)) for i in range(len(centres)))


def curve_bands(doc: Dict[str, Any], label: str, rate: float) -> Tuple[List[Dict[str, Any]], Dict[str, Any], List[Tuple[str, float]]]:
    """(bands, curve info, requested gains) of `{"grid": ..., "gains_db": {centre: dB}}`: a centre left out is 0 dB,
    one the grid does not have is refused, and a centre above 0.45 x the rate is skipped at 0 dB and refused otherwise."""
    grid, gains = doc.get("grid"), doc.get("gains_db")
    if not isinstance(grid, str) or grid not in GRIDS or not isinstance(gains, dict) or not gains:
        refuse("input", "eq_file_invalid", f"{label}: `grid` is octave or third_octave and `gains_db` maps centre Hz to dB", band=label)
    nominal, asked = GRIDS[grid][0], {}
    for key, gain in gains.items():
        try:
            centre = next(c for c in nominal if abs(c - float(key)) < 1e-6)
        except (StopIteration, ValueError):
            refuse("input", "eq_grid_centre", f"{label}: {key!r} is no centre of the {grid} grid ({', '.join(f'{c:g}' for c in nominal)})", centre=key, grid=grid)
        asked[centre] = gain
    centres = [c for c in nominal if c <= NYQUIST_SHARE * rate or asked.get(c)]
    asked = {c: asked.get(c, 0.0) for c in centres}
    for c in centres:
        make_band(f"{label} centre {c:g}", "peak", c, asked[c], None, None, rate)  # the requested gain and centre, as written
    q = GRID_Q[grid]
    fitted, worst = fit_gains(centres, [asked[c] for c in centres], q, rate, 0.5 / GRIDS[grid][1])
    bands = [dict(make_band(f"{label} centre {c:g} (fitted)", "peak", c, g, q, None, rate), target_db=asked[c])
             for c, g in zip(centres, fitted) if abs(g) >= NEGLIGIBLE_DB]
    return bands, {"grid": grid, "q": q, "max_fit_error_db": round(worst, 3)}, [(f"{label} centre {c:g}", asked[c]) for c in centres]


def load_file(path: str, rate: float) -> Tuple[List[Dict[str, Any]], Optional[Dict[str, Any]], List[Tuple[str, float]]]:
    """--eq-file: a curve (`grid` + `gains_db`) or `{"bands": [{type, freq_hz, gain_db, q, order}]}`."""
    label = f"--eq-file {path}"
    try:
        if not os.path.isfile(path) or os.path.getsize(path) > FILE_MAX_BYTES:
            refuse("input", "eq_file_invalid", f"{label}: " + (f"larger than {FILE_MAX_BYTES >> 20} MB, which is more than a curve needs" if os.path.isfile(path)
                                                               else "not a regular file" if os.path.exists(path) else absent_word(path)), path=path)
        doc = read_json(path)
    except (OSError, ValueError, JsonTooDeep) as exc:
        refuse("input", "eq_file_invalid", f"{label}: cannot be read as JSON: {exc}", path=path)
    rows, curve = (doc.get("bands"), "grid" in doc) if isinstance(doc, dict) else (None, False)
    if curve and rows is None:
        return curve_bands(doc, label, rate)
    if curve or not isinstance(rows, list) or not rows or not all(isinstance(r, dict) for r in rows):
        refuse("input", "eq_file_invalid", f"{label}: expected {{\"grid\": ..., \"gains_db\": {{...}}}} or {{\"bands\": [{{type, freq_hz, gain_db, q}}, ...]}}", path=path)
    bands = [make_band(f"{label} band {i}", r.get("type"), r.get("freq_hz"), r.get("gain_db"), r.get("q"), r.get("order"), rate) for i, r in enumerate(rows)]
    return bands, None, []


def build(specs: Optional[List[str]], path: Optional[str], max_gain: Optional[float], rate: float) -> Tuple[List[Dict[str, Any]], Optional[Dict[str, Any]]]:
    """(bands as applied, curve info or None) for --eq / --eq-file, refused before ffmpeg runs: out of range,
    a band over `max_gain` (refused, never clamped: a curve's requested gains and the gains fitted for them
    both count), more than MAX_BANDS."""
    bands, curve, asked = ([parse_band(s, rate) for s in specs], None, []) if specs else load_file(path, rate)
    if len(bands) > MAX_BANDS:
        refuse("input", "eq_out_of_range", f"{len(bands)} bands: at most {MAX_BANDS}", band="--eq", field="bands", value=len(bands), minimum=1, maximum=MAX_BANDS)
    for label, gain in asked + [(f"{b['type']} {b['freq_hz']:g} Hz" + (" (fitted)" if curve else ""), b["gain_db"]) for b in bands]:
        if max_gain is not None and gain is not None and abs(gain) > max_gain + 1e-9:
            refuse("input", "eq_over_max_gain", f"{label}: {gain:+g} dB is beyond --eq-max-gain {max_gain:g}", hint="lower the gain or raise --eq-max-gain; nothing is clamped",
                   band=label, gain_db=gain, max_gain_db=max_gain)
    return bands, curve


def ffmpeg_filter(b: Dict[str, Any]) -> str:
    """The ffmpeg filter of one band."""
    opts = [f"f={b['freq_hz']:g}"] + ([f"t=q:w={b['q']:g}"] if b["q"] is not None else []) + ([f"g={b['gain_db']:g}"] if b["gain_db"] is not None else []) \
        + ([f"p={b['order']}"] if "order" in b else [])
    return f"{FILTER[b['type']]}=" + ":".join(opts)


def chain(bands: List[Dict[str, Any]]) -> str:
    """The stage for audio.py's graph: double-precision samples through the bands in the order given (the
    biquads of 16-bit input would round after each band); '' for no bands (a curve of zeros)."""
    return ("aformat=sample_fmts=dblp," + ",".join(ffmpeg_filter(b) for b in bands)) if bands else ""


def boosts(bands: List[Dict[str, Any]]) -> bool:
    """True when a band can raise the level: a gain over 0, or a pass band whose Q is over Butterworth's (it peaks at the corner)."""
    return any((b["gain_db"] or 0) > 0 or (b["gain_db"] is None and (b["q"] or 0) > DEFAULT_Q["highpass"] + 1e-3) for b in bands)


def peak_step(path: str) -> Dict[str, Any]:
    """The `eq_peak` verification step: the written audio's sample peak against full scale. After a boost a
    peak at the rail is a clip (16-bit PCM rounds a sample over 0 dBFS to it); `reason: not_measured` when unreadable."""
    proc = run([require_tool("ffmpeg"), "-hide_banner", "-nostats", "-i", path, "-map", "0:a:0", "-af",
                "astats=measure_perchannel=none:measure_overall=Peak_level", "-f", "null", "-"], quiet=True, check=False)
    found = re.findall(r"Peak level dB:\s*(-?[\d.]+|-inf)", proc.stderr or "")
    step: Dict[str, Any] = {"step": "eq_peak", "expected": f"below {FULL_SCALE_DBFS:g} dBFS"}
    if proc.returncode != 0 or not found:
        return dict(step, measured=None, ok=False, reason="not_measured")
    if found[-1] == "-inf":
        return dict(step, measured=None, ok=True, reason="silent")
    peak = float(found[-1])
    return dict(step, measured=peak, ok=peak < FULL_SCALE_DBFS, **({} if peak < FULL_SCALE_DBFS else {"reason": "clipped"}))
