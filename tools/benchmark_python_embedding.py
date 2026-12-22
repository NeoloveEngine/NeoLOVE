"""Build and run the standalone CPython embedding feasibility probe (POSIX).

Requires a C compiler and matching python3-config with embedding headers/libs.
No game-engine backend is installed or selected by this command.
"""
import hashlib
import json
import os
from pathlib import Path
import platform
import shlex
import subprocess
import tempfile

source = Path(__file__).with_suffix('.c').resolve()
config = os.environ.get('PYTHON_CONFIG', 'python3-config')
compiler = shlex.split(os.environ.get('CC', 'cc'))
flags = shlex.split(subprocess.check_output(
    [config, '--embed', '--cflags', '--ldflags'], text=True))
with tempfile.TemporaryDirectory(prefix='neolove-embedding-') as directory:
    binary = Path(directory) / 'probe'
    subprocess.run([*compiler, str(source), '-o', str(binary), *flags], check=True)
    result = json.loads(subprocess.check_output([str(binary)], text=True))
result.update({
    'platform': platform.platform(),
    'compiler': compiler,
    'flags': flags,
    'source_sha256': hashlib.sha256(source.read_bytes()).hexdigest(),
    'native_calls_per_trial': 10000,
    'callbacks_per_trial': 2000,
    'scope': 'Standalone CPython C API; excludes mlua dispatch and engine proxies',
})
print(json.dumps(result, indent=2))
