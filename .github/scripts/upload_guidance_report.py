#!/usr/bin/env python3
"""Report upload-guidance evidence without running media tools or fetching URLs."""

import argparse
import json
from datetime import date, datetime, timezone
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from _platforms import PLATFORMS  # noqa: E402


REVIEW_DAYS = 90
FIELDS = ("max_duration", "max_bytes")


def guidance_report(records, as_of):
    expected = {(name, field) for name, row in PLATFORMS.items()
                if row["check"] == name
                for field in FIELDS if row["spec"][field] is not None}
    actual = {(name, field) for name, entries in records.items() for field in entries}
    if actual != expected:
        raise ValueError(f"missing rows: {sorted(expected - actual)}; extra rows: {sorted(actual - expected)}")
    for name, field in sorted(expected):
        entry = records[name][field]
        source, published, stamp, scope = (entry[key] for key in ("source", "published", "verified_on", "scope"))
        for key, value in (("source", source), ("published", published), ("verified_on", stamp), ("scope", scope)):
            # null is how a field says unknown; any other value has to say something (#937)
            if value is not None and not (isinstance(value, str) and value.strip()):
                raise ValueError(f"{name}/{field}: {key} is {value!r}; write the text, or null for unknown")
        if not scope or (source and not re.match(r"https://[^\s/]", source)):
            raise ValueError(f"{name}/{field}: add the upload scope and use HTTPS for sources")
        if bool(stamp) != bool(published) or (stamp and not source):
            raise ValueError(f"{name}/{field}: verified values need both an official source and a date")
        if stamp:
            verified = date.fromisoformat(stamp)
            if verified > as_of:
                raise ValueError(f"{name}/{field}: verification date {stamp} is after {as_of}")
            status = "stale" if (as_of - verified).days >= REVIEW_DAYS else "fresh"
        else:
            status = "unknown"
        unit = "s" if field == "max_duration" else "bytes"
        yield (f"{name}/{field}: {status}; project guidance: {PLATFORMS[name]['spec'][field]} {unit}; "
               f"provider: {published or 'unknown'}; verified: {stamp or 'unknown'}; "
               f"source: {source or 'unknown'}; scope: {scope}")


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--as-of", type=date.fromisoformat, default=datetime.now(timezone.utc).date(),
                        help="reference date (YYYY-MM-DD; default: current UTC date)")
    args = parser.parse_args(argv)
    try:
        records = json.loads((ROOT / ".github" / "upload-guidance.json").read_text(encoding="utf-8"))
        rows = list(guidance_report(records, args.as_of))
    except (KeyError, OSError, TypeError, ValueError) as exc:
        parser.error(f"invalid upload guidance: {exc}")
    print(f"Upload guidance as of {args.as_of} (review after {REVIEW_DAYS} days; not a media verdict)")
    print("\n".join(rows))


if __name__ == "__main__":
    main()
