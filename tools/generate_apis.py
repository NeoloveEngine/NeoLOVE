#!/usr/bin/env python3
"""Regenerate every language binding from the canonical Luau declarations.

    python3 tools/generate_apis.py          # write all generated files
    python3 tools/generate_apis.py --check  # fail if any generated file is stale

Source: src/project_template/neolove_engine_api.d.luau (the repository-root
copy is kept identical for editor tooling in this repository).
Outputs: Python stubs, C# Engine.cs, TypeScript/JavaScript declarations,
Rust native_sdk/rust/api.rs, C native_sdk/neolove_api.h, and C++ native_sdk/neolove_api.hpp.
"""
from __future__ import annotations

import os
import shutil
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

import api_ir  # noqa: E402
import generate_c_api  # noqa: E402
import generate_cpp_api  # noqa: E402
import generate_csharp_api  # noqa: E402
import generate_python_api  # noqa: E402
import generate_rust_api  # noqa: E402
import generate_typescript_api  # noqa: E402

ROOT = api_ir.ROOT
OUTPUTS = [
    generate_python_api.OUT,
    generate_csharp_api.OUT,
    ROOT / "src/project_template/neolove.d.ts",
    generate_rust_api.OUT,
    generate_cpp_api.OUT,
    generate_c_api.OUT,
    ROOT / "neolove_engine_api.d.luau",
]


def main() -> int:
    check = "--check" in sys.argv
    before = {path: path.read_text(encoding="utf-8") if path.exists() else None for path in OUTPUTS}
    times = {path: path.stat() for path in OUTPUTS if path.exists()}
    shutil.copyfile(api_ir.SOURCE, ROOT / "neolove_engine_api.d.luau")
    generate_python_api.generate()
    generate_csharp_api.generate()
    generate_typescript_api.generate()
    generate_rust_api.generate()
    generate_cpp_api.generate()
    generate_c_api.generate()
    stale = [path for path in OUTPUTS if before[path] != path.read_text(encoding="utf-8")]
    if check:
        for path in stale:
            path.write_text(before[path], encoding="utf-8", newline="\n") if before[path] is not None else path.unlink()
    # Cargo compiles the engine again when a file is newer, even with the same contents.
    for path, time in times.items():
        if check or path not in stale:
            os.utime(path, ns=(time.st_atime_ns, time.st_mtime_ns))
    if check and stale:
        for path in stale:
            print(f"stale: {path.relative_to(ROOT)}", file=sys.stderr)
        print("Run `python3 tools/generate_apis.py` and commit the result.", file=sys.stderr)
        return 1
    for path in stale:
        print(f"updated {path.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
