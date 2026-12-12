"""Compare externally observable paths, never internal implementation details."""
import json
from pathlib import Path
import sys

root = Path(sys.argv[1])
reference = json.loads((root / "javascript.json").read_text())
candidate = json.loads((root / "rust.json").read_text())
rows = []
for expected, actual in zip(reference, candidate, strict=True):
    assert expected["case"] == actual["case"]
    errors = []
    def compare(a, b, path="sets"):
        if isinstance(a, (int, float)) and isinstance(b, (int, float)):
            if abs(a-b) > 1e-5:
                errors.append({"path":path,"expected":a,"actual":b,"difference":abs(a-b)})
        elif isinstance(a, dict) and isinstance(b, dict) and a.keys()==b.keys():
            for key in a: compare(a[key],b[key],path+"."+key)
        elif isinstance(a, list) and isinstance(b, list) and len(a)==len(b):
            for i, (left,right) in enumerate(zip(a,b)): compare(left,right,path+f"[{i}]")
        elif a != b:
            errors.append({"path":path,"structure":"different operation sequence"})
    compare(expected["sets"], actual["sets"])
    rows.append({"case":expected["case"],"passed":not errors,"differences":len(errors),"sample":errors[:3]})
(root/"comparison.json").write_text(json.dumps(rows,indent=2)+"\n")
print(json.dumps({"passed":sum(row["passed"] for row in rows),"total":len(rows)}))
sys.exit(not all(row["passed"] for row in rows))
