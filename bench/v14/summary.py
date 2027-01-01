import csv
from pathlib import Path
from statistics import median

folder = Path(__file__).resolve().parent
for filename in ("baseline.csv", "current.csv"):
    with (folder / filename).open(encoding="utf-8-sig") as file:
        rows = list(csv.DictReader(file))
    assert len(rows) == 10, filename
    print(filename)
    for key in list(rows[0])[1:]:
        factor = 1048576 if key.endswith("_bytes") else 1
        values = [float(row[key]) / factor for row in rows]
        print(f"{key:20} p50={median(values):.3f}  range={min(values):.3f}–{max(values):.3f}")
