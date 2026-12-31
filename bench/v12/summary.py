import csv
from pathlib import Path
from statistics import median

directory = Path(__file__).resolve().parent
for filename in ("baseline.csv", "orix.csv"):
    with (directory / filename).open(encoding="utf-8-sig") as file:
        rows = list(csv.DictReader(file))
    assert len(rows) == 10
    print(filename)
    for name in list(rows[0])[1:]:
        scale = 1 if name.endswith("_ms") else 1024 ** 2
        values = [float(row[name]) / scale for row in rows]
        print(f"{name:25} {median(values):8.3f}  {min(values):8.3f}–{max(values):.3f}")
