"""tools/port_audits.py [repo]: write dev/port_audits.csv from the port run's records (%LOCALAPPDATA%/paragon-chain/port/
<addr>/record.json): one row per function audited, its outcome, whether code changed, whether the two porters agreed,
its batch, cost and agent minutes. Sorted by address."""
import csv
import glob
import json
import os
import sys

repo = sys.argv[1] if len(sys.argv) > 1 else os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
recs = os.path.join(os.environ["LOCALAPPDATA"], "paragon-chain", "port")
names = {r["gog"].upper().replace("0X", "0x"): r["name"]
         for r in csv.DictReader(open(os.path.join(repo, "dev", "exe_ledger.csv"), encoding="utf-8"))}
rows = []
for p in glob.glob(os.path.join(recs, "0x*", "record.json")):
    d = json.load(open(p, encoding="utf-8"))
    a = d["address"]
    rows.append([a, names.get(a, ""), d.get("outcome", ""), d.get("code_changed", ""), d.get("agreed", ""),
                 d.get("batch", ""), d.get("cost", ""), d.get("minutes", "")])
rows.sort()
out = os.path.join(repo, "dev", "port_audits.csv")
with open(out + ".tmp", "w", encoding="utf-8", newline="") as f:
    w = csv.writer(f)
    w.writerow(["gog", "name", "outcome", "code_changed", "agreed", "batch", "cost", "minutes"])
    w.writerows(rows)
os.replace(out + ".tmp", out)
print(len(rows), "rows")
