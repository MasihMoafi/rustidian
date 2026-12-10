#!/usr/bin/env python3
"""Exercise the installed CLI and executable packages in a disposable profile."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

binary, original = (Path(arg).resolve() for arg in sys.argv[1:])
with tempfile.TemporaryDirectory(prefix='rustidian-package-') as temporary:
    base = Path(temporary)
    environment = dict(os.environ, HOME=str(base / 'home'), XDG_DATA_HOME=str(base / 'data'),
                       XDG_STATE_HOME=str(base / 'state'), XDG_CONFIG_HOME=str(base / 'config'))
    source = base / 'package'
    shutil.copytree(original, source)
    manifest = json.loads((source / 'plugin.json').read_text())
    protocol = manifest['protocol']
    installed = base / 'data/rustidian/plugins' / manifest['id']
    def install(success):
        result = subprocess.run([str(binary), '--install-plugin', str(source)], env=environment,
                                capture_output=True, text=True, timeout=10)
        assert (result.returncode == 0) == success, result.stderr
    def update(**changes):
        manifest.update(changes)
        (source / 'plugin.json').write_text(json.dumps(manifest))
    install(True)
    first = (installed / 'active').read_text()
    executable = installed / 'versions' / first / manifest['executable']
    digest = hashlib.sha256(executable.read_bytes()).hexdigest()
    assert executable.is_file() and os.access(executable, os.X_OK)
    if (source / 'LICENSES.txt').is_file():
        assert (executable.parent / 'LICENSES.txt').read_bytes() == (source / 'LICENSES.txt').read_bytes()
    install(True)
    assert (installed / 'active').read_text() == first
    update(version='0.1.1', protocol=999)
    install(False)
    assert (installed / 'active').read_text() == first
    assert not (installed / 'versions/0.1.1').exists()
    update(protocol=protocol)
    (source / manifest['executable']).write_bytes(b'not an executable\n')
    install(False)
    assert (installed / 'active').read_text() == first
    assert hashlib.sha256(executable.read_bytes()).hexdigest() == digest
    shutil.copy2(original / manifest['executable'], source / manifest['executable'])
    install(True)
    assert (installed / 'active').read_text() == '0.1.1'
    assert executable.is_file(), 'An update must retain the previous version for rollback'
    update(version=first)
    install(True)
    assert (installed / 'active').read_text() == first
    state = base / 'state/rustidian/plugins.json'
    previous_state = state.read_bytes()
    state.write_bytes(b'{invalid settings')
    update(version='0.1.2')
    install(False)
    assert state.read_bytes() == b'{invalid settings'
    assert (installed / 'active').read_text() == first, 'Failed settings write activated the update'
    state.write_bytes(previous_state)
    update(executable='../outside')
    install(False)
    assert (installed / 'active').read_text() == first
print('Actual package install, reinstall, incompatible update, failed activation, update and rollback passed')
