#!/usr/bin/env python3
"""chart.svg out of runs.json: python3 benchmarks/small-models/chart.py"""
import json
from pathlib import Path

HERE = Path(__file__).parent
ROUNDS = json.loads((HERE / "runs.json").read_text(encoding="utf-8"))["rounds"]
PANELS = (("made", "Made, of 16", "more is better", "{}"),
          ("refused_by_ffmpeg_skill", "Calls that were refused", "fewer is better", "{}"),
          ("turns", "Turns until the answer", "fewer is better", "{}"),
          ("seconds", "Time", "less is better", "{} s"),
          ("usd", "Cost", "less is better", "${:.2f}"))
WIDE, ROW, BAR, LEFT, LONG = 860, 26, 16, 300, 440

out, y = [], 64
for key, title, which, form in PANELS:
    values = [r["total"][key] for r in ROUNDS]
    top = 16 if key == "made" else max(values)
    out.append(f'<text x="24" y="{y + 15}" class="t">{title}</text><text x="24" y="{y + 33}" class="m">{which}</text>')
    for i, (r, v) in enumerate(zip(ROUNDS, values)):
        at, long = y + i * ROW, max(LONG * v / top, 3)
        last = i == len(ROUNDS) - 1
        bar = f'<path class="{"now" if last else "was"}" d="M{LEFT} {at}h{long - 4:.1f}a4 4 0 0 1 4 4v{BAR - 8}a4 4 0 0 1 -4 4h-{long - 4:.1f}z"/>'
        out.append(f'<text x="{LEFT - 10}" y="{at + 13}" class="m" text-anchor="end">{r["ffmpeg_skill"]}</text>'
                   f'{bar if long > 4 else ""}'
                   f'<text x="{LEFT + long + 8:.1f}" y="{at + 13}" class="{"v" if last else "m"}">{form.format(v)}</text>')
    y += len(ROUNDS) * ROW + 22
high = y + 22
said = "; ".join(f"{t}: " + ", ".join(f"{r['ffmpeg_skill']} {f.format(r['total'][k])}" for r in ROUNDS) for k, t, _, f in PANELS)
(HERE / "chart.svg").write_text(f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDE} {high}" width="{WIDE}" height="{high}" role="img" aria-label="{said}">
<style>
text{{font:14px system-ui,-apple-system,"Segoe UI",sans-serif;fill:#57606a}}
.h{{font-size:17px;font-weight:600;fill:#1f2328}} .t{{font-weight:600;fill:#1f2328}} .v{{font-weight:600;fill:#1f2328}} .m{{font-size:13px}}
.bg{{fill:#fff}} .was{{fill:#afb8c1}} .now{{fill:#0969da}}
@media (prefers-color-scheme:dark){{text{{fill:#9198a1}} .h,.t,.v{{fill:#f0f6fc}} .bg{{fill:#0d1117}} .was{{fill:#4b535d}} .now{{fill:#4493f8}}}}
</style>
<rect class="bg" width="{WIDE}" height="{high}" rx="8"/>
<text x="24" y="34" class="h">Claude Haiku 4.5, effort medium: the first three requests, one run with each version</text>
{chr(10).join(out)}
<text x="24" y="{high - 14}" class="m">One run each: small differences in time and cost can be chance. Other tests ran beside 5.14.0, which cost it time.</text>
</svg>
''', encoding="utf-8")
