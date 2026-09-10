#!/usr/bin/env python3
"""Measure the complete desktop export, including both embedded trailers.

Exits 1 when the complete executable is not strictly under the budget.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('executable', type=Path)
parser.add_argument('--max-bytes', type=int, default=512_000)
args = parser.parse_args()
if args.max_bytes <= 0:
    parser.error('--max-bytes must be positive')
data = args.executable.read_bytes()
if len(data) < 48 or data[-16:] != b'NEOLOVE_EMBED_V1':
    parser.error('not a NeoLOVE desktop export (missing game trailer)')
payload_size = struct.unpack_from('<Q', data, len(data)-24)[0]
wrapper_end = len(data)-24-payload_size
if wrapper_end < 24 or data[wrapper_end-16:wrapper_end] != b'NEOLOVE_WRAPPED1':
    parser.error('missing or invalid compressed runtime trailer')
runtime_size = struct.unpack_from('<Q', data, wrapper_end-24)[0]
launcher_size = wrapper_end-24-runtime_size
if launcher_size < 0:
    parser.error('invalid runtime length')
report = {
    'executable': str(args.executable.resolve()),
    'bytes': len(data),
    'launcher_bytes': launcher_size,
    'compressed_runtime_bytes': runtime_size,
    'game_payload_bytes': payload_size,
    'trailer_bytes': 48,
    'budget_bytes': args.max_bytes,
    'under_budget': len(data) < args.max_bytes,
    'sha256': hashlib.sha256(data).hexdigest(),
}
print(json.dumps(report, indent=2))
raise SystemExit(0 if report['under_budget'] else 1)
