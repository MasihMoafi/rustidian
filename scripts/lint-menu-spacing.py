"""Keep menu alignment independent of the interface font."""
from pathlib import Path
import re
import sys

PADDED = re.compile(r'(?:menu_button|Button::new)\s*\(\s*(?:format!\s*\(\s*)?"[ \t]{2,}')
root = Path(__file__).resolve().parents[1]


def violations(path, source):
    for match in PADDED.finditer(source):
        line = source.count("\n", 0, match.start()) + 1
        yield f"{path}:{line}: reserve an icon slot or set a gap instead of padding the label"


if __name__ == "__main__":
    errors = [error for path in (root / "src").rglob("*.rs")
              for error in violations(path.relative_to(root), path.read_text())]
    if errors:
        sys.exit("\n".join(errors))
