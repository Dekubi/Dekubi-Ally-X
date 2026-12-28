"""Summarize local host logs. Durations of concurrent waits must not be added."""
import argparse
import csv
import datetime
import re
import sys
from pathlib import Path

STAMP = re.compile(r"(\d{4}-\d\d-\d\dT[\d:.]+Z)")
SETUP = ("pipeline ready ms=", "optical-flow frame generation: shader compiled ms=")
PRESENT = re.compile(r"times between presents over (\d+) frames:.*total interval (\d+) us")
FIELD = re.compile(r'\b(\w+)=("[^"]*"|[^\s,]+)')


def union_ms(windows):
    """Measure elapsed wall time covered by one or more wait intervals."""
    total = 0
    end = float("-inf")
    for left, right in sorted(windows):
        total += max(0, right - max(left, end))
        end = max(end, right)
    return round(total, 2)


def report(lines, label):
    frames = elapsed = 0
    waits, hitches, setups, drivers, reads = [], [], [], [], []
    ram, card, pacer = [], [], {}
    for line in lines:
        if match := PRESENT.search(line):
            frames += int(match[1])
            elapsed += int(match[2])
        if not any(word in line for word in (
            "threshold dt_ms=", "stall on draw/dispatch", *SETUP,
            "card memory summary", "layer pacer cumulative", "slow driver creation",
            "slow cache read and validation", "idle read exceeded"
        )):
            continue
        stamp = STAMP.search(line)
        if not stamp:
            continue
        at = datetime.datetime.fromisoformat(stamp[1].replace("Z", "+00:00")).timestamp() * 1000
        fields = dict(FIELD.findall(line))
        if "threshold dt_ms=" in line:
            hitches.append((float(fields["dt_ms"]), at, fields))
        elif "stall on draw/dispatch" in line and "ms" in fields:
            waits.append((at - float(fields["ms"]), at, fields.get("key")))
        elif any(tag in line for tag in SETUP):
            setups.append(fields)
        elif "slow driver creation" in line:
            drivers.append(float(fields["driver_ms"]))
        elif "read_validate_ms" in fields:
            reads.append(float(fields["read_validate_ms"]))
        elif "card memory summary" in line:
            if "ram_mb" in fields:
                ram.append(int(fields["ram_mb"]))
            if "card_mb" in fields:
                card.append(int(fields["card_mb"]))
        elif "layer pacer cumulative" in line:
            pacer = fields
    worst, when, data = max(hitches, key=lambda h: h[0], default=(0, 0, {}))
    # Wait reports arrive at completion. Clip to the reported frame span,
    # retaining only the overlapping portion of late-arriving reports.
    overlap = [(max(a, when-worst), min(b, when), key) for a, b, key in waits
               if b > when-worst and a < when]
    init = max(setups, key=lambda v: float(v["ms"]), default={})
    return dict(
        run=label, frames=frames, seconds=round(elapsed / 1e6, 2),
        present_fps=round(frames * 1e6 / elapsed, 2) if elapsed else None,
        hitches_gt65=sum(h[0] > 65 for h in hitches), hitches_gt250=sum(h[0] > 250 for h in hitches),
        worst_logged_ms=worst or None, thin_ms=data.get("thin_wait_ms"), pso_counter_ms=data.get("pso_wait_ms"),
        waits=len(waits), overlapping=len(overlap), keys=len({k for _, _, k in overlap if k}),
        wait_union_ms=union_ms((a, b) for a, b, _ in overlap) if overlap else None,
        flow=init.get("mode", "").strip('"'), setup_ms=init.get("ms"), cached=init.get("cached"),
        dxbc_us=init.get("dxbc_read_us"), setup_pso_us=init.get("pso_us"),
        slowest_logged_driver_ms=max(drivers, default=None), slowest_logged_read_ms=max(reads, default=None),
        peak_ram_mb=max(ram, default=None), peak_card_mb=max(card, default=None),
        generated=pacer.get("generated"), dropped=pacer.get("dropped"), undelivered=pacer.get("undelivered"),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("logs", nargs="+", type=Path)
    parser.add_argument("--first-line", type=int, default=1)
    args = parser.parse_args()
    writer = None
    for path in args.logs:
        with path.open(encoding="utf-8-sig", errors="replace") as stream:
            row = report((s for i, s in enumerate(stream, 1) if i >= args.first_line),
                         path.parent.name if path.name == "stderr.log" else path.stem)
        if writer is None:
            writer = csv.DictWriter(sys.stdout, fieldnames=row.keys(), lineterminator="\n")
            writer.writeheader()
        writer.writerow(row)
