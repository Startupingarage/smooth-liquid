"""Пересчитать опубликованные медианы из CSV. Нужен только Python 3."""
import csv
from pathlib import Path
from statistics import median

if not __debug__:
    raise SystemExit("Run without -O so validation checks are enabled.")

samples = Path(__file__).with_name("0.5.22.csv")
with samples.open(encoding="utf-8", newline="") as stream:
    rows = list(csv.DictReader(stream))

expected = {"List": 0, "Hundred": 0, "Many": 2000, "Large": 1}
assert len(rows) == len(expected) * 18
for task, files in expected.items():
    measurements = [row for row in rows if row["case"] == task]
    assert len(measurements) == 18
    pairs = []
    for trial in range(9):
        pair = measurements[trial * 2:trial * 2 + 2]
        order = ["rf", "ex"] if trial % 2 else ["ex", "rf"]
        assert [row["app"] for row in pair] == order
        for row in pair:
            assert int(row["round"]) == trial and int(row["ms"]) > 0
            if files:
                assert int(row["verified_files"]) == files
            else:
                assert 960 <= int(row["match_permille"]) <= 1000
                assert 0 <= int(row["before_permille"]) <= 250
        if trial:
            pairs.append({row["app"]: int(row["ms"]) for row in pair})
    rf = median(p["rf"] for p in pairs)
    ex = median(p["ex"] for p in pairs)
    wins = sum(p["rf"] < p["ex"] for p in pairs)
    print(f"{task:<8} RustyFiles {rf:.1f} ms  Explorer {ex:.1f} ms  "
          f"time change {(rf - ex) / ex:+.1%}  RustyFiles first {wins}/{len(pairs)}")
