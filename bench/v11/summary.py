import csv
from pathlib import Path
from statistics import median
root = Path(__file__).resolve().parent
with (root / "memory.csv").open(encoding="utf-8-sig") as f:
    rows = list(csv.DictReader(f))
assert len(rows) == 10
for field in list(rows[0])[1:]:
    factor = 1 if field.endswith("_ms") else 1048576
    values = [float(row[field]) / factor for row in rows]
    print(field, "median %.3f  min %.3f  max %.3f" % (median(values), min(values), max(values)))
with (root / "size.csv").open(encoding="utf-8-sig") as f:
    for row in csv.DictReader(f):
        print(row["file"], "%.4f MiB" % (int(row["bytes"]) / 1048576))
