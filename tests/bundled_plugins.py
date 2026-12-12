"""Check the actual installed packages against the native build."""
import hashlib
import os


def check_plugins(source, installed):
    plugins = source.parent / 'plugins'
    expected = {'drawing', 'agent', 'dictation', 'read-aloud'}
    assert {p.name for p in (installed / 'plugins').iterdir()} == expected
    for name in expected:
        executable = f'rustidian-{name}-plugin'
        for file in ('plugin.json', 'LICENSES.txt', executable):
            target = installed / 'plugins' / name / file
            with (plugins / name / file).open('rb') as original, target.open('rb') as copy:
                assert hashlib.file_digest(original, 'sha256').digest() == hashlib.file_digest(copy, 'sha256').digest(), target
            if file == executable:
                assert os.access(target, os.X_OK), target
