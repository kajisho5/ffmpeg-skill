"""Level per fixed frequency band and stereo width (loudness.py --measure-only --bands/--stereo-width, #805).

One ffmpeg decode: the sound is cut into blocks, every block goes through one 8th-order Butterworth
band-pass per band (biquads whose coefficients are computed here, in double precision) and ffmpeg's
astats reads each block's RMS; the average is taken here over the blocks a gate keeps."""
import cmath
import math
from types import SimpleNamespace

from _common import die, require_tool, run_analysis
from _common.runner import ffmpeg_failure_extra

# ISO 266 nominal centres; the exact centre and edges are base 2 around 1 kHz (IEC 61260)
GRIDS = {"octave": ([31.5, 63, 125, 250, 500, 1000, 2000, 4000, 8000, 16000], 1, 5),
         "third_octave": ([25, 31.5, 40, 50, 63, 80, 100, 125, 160, 200, 250, 315, 400, 500, 630, 800, 1000, 1250,
                           1600, 2000, 2500, 3150, 4000, 5000, 6300, 8000, 10000, 12500, 16000, 20000], 3, 16)}
ABSOLUTE_GATE_DBFS, RELATIVE_GATE_DB = -70.0, -20.0
MIN_BLOCK_SECONDS, MAX_BLOCKS = 0.05, 6000  # the block grows with the window so ffmpeg's text output stays bounded
RATIO_FLOOR_DB = 120.0


def bandpass_biquads(f_lo: float, f_hi: float, sr: float, order: int = 4) -> list:
    """(b0, b1, b2, a0, a1, a2) per section of a Butterworth band-pass: -3 dB at f_lo and f_hi, 0 dB at
    their geometric mean, 2 x `order` poles (low-pass prototype poles through the band-pass
    transform, then the bilinear transform with the edges pre-warped)."""
    k = 2 * sr
    wl, wh = (k * math.tan(math.pi * f / sr) for f in (f_lo, f_hi))
    w0, bw = math.sqrt(wl * wh), wh - wl
    e = cmath.exp(-1j * 2 * math.atan(w0 / k))
    out = []
    for i in range(order // 2):
        p = cmath.exp(1j * math.pi * (2 * i + order + 1) / (2 * order))
        d = cmath.sqrt((p * bw) ** 2 - 4 * w0 ** 2)
        for q in ((p * bw + d) / 2, (p * bw - d) / 2):
            z = (k + q) / (k - q)
            a1, a2 = -2 * z.real, abs(z) ** 2
            g = abs(1 + a1 * e + a2 * e * e) / abs(1 - e * e)  # unity at the centre
            out.append((g, 0.0, -g, 1.0, a1, a2))
    return out


def grid_bands(grid: str, sr: float) -> "tuple":
    """([(nominal centre, low, high)], [nominal centres left out]): a band whose upper edge is not
    below Nyquist is left out."""
    nominal, per_octave, first = GRIDS[grid]
    half = 2 ** (1 / (2 * per_octave))
    bands, left_out = [], []
    for i, c in enumerate(nominal):
        centre = 1000 * 2 ** ((i - first) / per_octave)
        (bands if centre * half < sr / 2 else left_out).append((c, centre / half, centre * half))
    return bands, [c for c, _, _ in left_out]


def _db(p: float) -> float:
    return 10 * math.log10(p) if p > 0 else -math.inf


def _powers(block: dict, key: str) -> float:
    v = float(block.get(key, "nan"))
    return 0.0 if v == -math.inf else 10 ** (v / 10)


def _graph(bands: list, sr: float, n: int, window: str, per_channel: bool, stereo: bool) -> str:
    """Branch 0 is the whole sound (the gate; L and R), 1 and 2 are mid and side, then the bands."""
    pc = "RMS_level" if per_channel else "none"
    branches = [("", "RMS_level")]  # branch 0 also counts its samples: ffmpeg emits a short last block
    if stereo:
        branches += [("pan=mono|c0=0.5*c0+0.5*c1,", "none"), ("pan=mono|c0=0.5*c0-0.5*c1,", "none")]
    branches += [(",".join("biquad=b0=%.17g:b1=%.17g:b2=%.17g:a0=%.17g:a1=%.17g:a2=%.17g" % s
                           for s in bandpass_biquads(lo, hi, sr)) + ",", pc) for _, lo, hi in bands]
    parts = [f"[0:a:0]{window}aformat=sample_fmts=dblp,asetnsamples=n={n}:p=0,asplit={len(branches)}" + "".join(f"[s{i}]" for i in range(len(branches)))]
    for i, (chain, perch) in enumerate(branches):
        parts.append(f"[s{i}]{chain}astats=metadata=1:reset=1:measure_perchannel={perch}:measure_overall=RMS_level{'+Number_of_samples' if not i else ''},"
                     f"ametadata=mode=add:key=lavfi.b:value={i},ametadata=mode=print:file=-:direct=1," + ("anullsink" if i else "aformat=sample_fmts=s16[o]"))
    return ";".join(parts)


def measure(path: str, grid: "str | None", stereo: bool, per_channel: bool, start: float, end: "float | None", meta: dict) -> dict:
    """{"bands": {...}, "stereo_width": {...}} for the keys asked for; a level that could not be
    measured is null with the reason in `notes`, never a number."""
    audio = meta["audio"]
    sr = float(audio.get("sample_rate") or 0)
    channels = int(audio.get("channels") or 0)
    if sr <= 0:
        die(f"{path}: the sample rate could not be read, so no band can be placed", kind="input")
    bands, left_out = grid_bands(grid, sr) if grid else ([], [])
    notes = [f"{c:g} Hz band left out: its upper edge is not below Nyquist ({sr / 2:g} Hz)" for c in left_out]
    duration = float(audio.get("duration") or meta.get("duration") or 0)
    stop = min(end, duration) if end is not None and duration > 0 else end  # blocks are sized from the sound, not from a request that reaches past it
    length = (stop if stop is not None else duration) - start
    block = max(MIN_BLOCK_SECONDS, length / MAX_BLOCKS)
    n = max(1, round(block * sr))
    whole = max(0, round(length * sr) // n)  # whole blocks only: a short last frame stalls the graph on FFmpeg 7.1
    window = f"asetpts=PTS-STARTPTS,atrim=start={start:.6f}" + (f":end={end:.6f}" if end is not None else "") + ","
    window += f"atrim=end_sample={whole * n}," if whole else ""
    ffmpeg = require_tool("ffmpeg")
    proc = run_analysis([ffmpeg, "-hide_banner", "-nostdin", "-i", path, "-filter_complex", _graph(bands, sr, n, window, per_channel, stereo and channels == 2),
                         "-map", "[o]", "-f", "null", "-"], check=False, record=True) if whole else SimpleNamespace(returncode=0, stdout="", stderr="")
    if proc.returncode != 0:
        die(f"band measurement failed:\n{proc.stderr.strip()[-1500:]}", kind="ffmpeg", **ffmpeg_failure_extra(proc.stderr))
    rows: dict = {}  # branch -> [{key: value}] in time order
    for chunk in proc.stdout.split("frame:")[1:]:
        kv = dict(line.partition("=")[::2] for line in chunk.splitlines()[1:] if "=" in line)
        rows.setdefault(int(kv["lavfi.b"]), []).append(kv)
    whole = rows.get(0, [])
    first = 3 if stereo and channels == 2 else 1
    if rows and (any(len(r) != len(whole) for r in rows.values()) or len(rows) != first + len(bands)):
        die("band measurement returned blocks that do not line up", kind="ffmpeg")
    # the gate (whole blocks only): the whole sound's power per block; absolute, then relative to the mean of what passed it
    full = [i for i, b in enumerate(rows.get(0, [])) if float(b.get("lavfi.astats.Overall.Number_of_samples", 0)) == n]
    power = [_powers(rows[0][i], "lavfi.astats.Overall.RMS_level") for i in full]
    loud = [p for p in power if _db(p) > ABSOLUTE_GATE_DBFS]
    threshold = max(ABSOLUTE_GATE_DBFS, _db(sum(loud) / len(loud)) + RELATIVE_GATE_DB) if loud else ABSOLUTE_GATE_DBFS
    kept = [full[j] for j, p in enumerate(power) if _db(p) > threshold]
    gate = {"kind": "relative", "absolute_dbfs": ABSOLUTE_GATE_DBFS, "relative_db": RELATIVE_GATE_DB, "threshold_dbfs": round(threshold, 2),
            "block_seconds": round(n / sr, 4), "blocks_used": len(kept), "blocks_total": len(full)}
    why = None if kept else ("the window starts at or after the end of the sound" if length <= 0 else "the window is shorter than one block" if not full
                              else "every block is below the gate (silent)")
    if why:
        notes.append(f"not measured: {why}")
    window_doc = {"start": start, "end": round(start + len(full) * n / sr, 4)}
    mean = lambda branch, key: sum(_powers(rows[branch][i], key) for i in kept) / len(kept)
    method = ("ffmpeg astats on the blocks of one decode: an 8th-order Butterworth band-pass per band (-3 dB at the band's edges, "
              "unity at its centre), mean power of the blocks the gate keeps")
    out: dict = {}
    if grid:
        levels = [{"centre_hz": c, "low_hz": round(lo, 2), "high_hz": round(hi, 2),
                   "level_db": None if why else round(_db(mean(first + j, "lavfi.astats.Overall.RMS_level")), 2)} for j, (c, lo, hi) in enumerate(bands)]
        per = None
        if per_channel:
            per = [{"channel": ch + 1, "levels": [None if why else round(_db(mean(first + j, f"lavfi.astats.{ch + 1}.RMS_level")), 2)
                                                  for j in range(len(bands))]} for ch in range(channels)]
        out["bands"] = {"grid": grid, "weighting": "none", "unit": "dBFS (RMS of the band; a full-scale sine is -3.01)", "window": window_doc, "gate": gate,
                        "levels": levels, "per_channel": per, "method": method, "decode_passes": 1, "notes": notes}
    if stereo:
        sw = {"correlation": None, "side_to_mid_db": None, "gate_threshold_dbfs": gate["threshold_dbfs"], "window": window_doc, "method": method, "decode_passes": 1}
        if channels != 2:
            sw["note"] = f"stereo width needs two channels; this sound has {channels}"
        elif why:
            sw["note"] = f"not measured: {why}"
        else:
            left, right, mid, side = (mean(0, "lavfi.astats.1.RMS_level"), mean(0, "lavfi.astats.2.RMS_level"),
                                      mean(1, "lavfi.astats.Overall.RMS_level"), mean(2, "lavfi.astats.Overall.RMS_level"))
            if left > 0 and right > 0:
                sw["correlation"] = round((mid - side) / math.sqrt(left * right), 3)  # E[LR] = P(mid) - P(side)
            else:
                sw["note"] = "a channel is silent over the window, so the correlation is undefined"
            if mid + side > 0:
                tiny = 10 ** (-RATIO_FLOOR_DB / 10) * (mid + side)  # a ratio of 0 or infinity is held at the floor
                sw["side_to_mid_db"] = round(_db((side + tiny) / (mid + tiny)), 2)
                if abs(sw["side_to_mid_db"]) >= RATIO_FLOOR_DB - 0.01:
                    sw["note"] = f"one of mid and side is at or below {-RATIO_FLOOR_DB:g} dB of the other: reported as that floor"
        out["stereo_width"] = sw
    return out
