#!/usr/bin/env python3
"""Stage an independently installable native plugin, without modifying the host."""
import argparse
import json
from pathlib import Path
import shutil

parser = argparse.ArgumentParser()
parser.add_argument('--binary', type=Path, required=True)
parser.add_argument('--output', type=Path, required=True)
parser.add_argument('--id', required=True)
parser.add_argument('--version', required=True)
parser.add_argument('--notices', type=Path)
args = parser.parse_args()
args.output.mkdir(parents=True, exist_ok=True)
shutil.copy2(args.binary, args.output / args.binary.name)
(args.output / 'plugin.json').write_text(json.dumps({
    'id': args.id, 'version': args.version, 'protocol': 3,
    'platform': 'linux-x86_64', 'executable': args.binary.name,
}, indent=2) + '\n')

root = Path(__file__).resolve().parent.parent
licenses = [root / 'LICENSE', args.notices or root / 'THIRD_PARTY_NOTICES.txt',
            *sorted((root / 'docs/licenses').glob('*.txt')),
            *sorted((root / 'assets/fonts').glob('LICENSE-*.txt'))]
(args.output / 'LICENSES.txt').write_text('\n\n'.join(
    path.name + '\n' + path.read_text() for path in licenses))
