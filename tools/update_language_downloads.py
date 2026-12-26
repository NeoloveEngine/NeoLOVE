#!/usr/bin/env python3
"""Refresh src/language_downloads.json, the runtimes and compilers that NeoLOVE
downloads for a project language (see src/language_tools.rs).

    python3 tools/update_language_downloads.py          # the pinned versions
    python3 tools/update_language_downloads.py --latest # the newest releases

Every entry pins an address, a size and a checksum published by the project that
makes it. After --latest, install each language and run a game in it before
committing: `neolove language install <language>`.
"""
import json
import sys
import tomllib
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

OUTPUT = Path(__file__).resolve().parent.parent / "src/language_downloads.json"
NODE_MAJOR = 24
PYTHON_MINOR = "3.14"
DOTNET_CHANNEL = "10.0"
PLATFORMS = {
    # key: node, .NET, Python and Rust targets, and the end of Zig's file name
    "linux-x86_64": ("linux-x64.tar.gz", "linux-x64", "x86_64-unknown-linux-gnu", "x86_64-unknown-linux-gnu", "musllinux_1_1_x86_64.whl"),
    "linux-aarch64": ("linux-arm64.tar.gz", "linux-arm64", "aarch64-unknown-linux-gnu", "aarch64-unknown-linux-gnu", "musllinux_1_1_aarch64.whl"),
    "macos-x86_64": ("darwin-x64.tar.gz", "osx-x64", "x86_64-apple-darwin", "x86_64-apple-darwin", "macosx_13_0_x86_64.whl"),
    "macos-aarch64": ("darwin-arm64.tar.gz", "osx-arm64", "aarch64-apple-darwin", "aarch64-apple-darwin", "macosx_13_0_arm64.whl"),
    "windows-x86_64": ("win-x64.zip", "win-x64", "x86_64-pc-windows-msvc", "x86_64-pc-windows-gnu", "win_amd64.whl"),
}


def fetch(url):
    request = urllib.request.Request(url, headers={"User-Agent": "NeoLOVE"})
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read()


def fetch_json(url):
    return json.loads(fetch(url))


def size(url):
    request = urllib.request.Request(url, method="HEAD", headers={"User-Agent": "NeoLOVE"})
    with urllib.request.urlopen(request, timeout=60) as response:
        return int(response.headers["Content-Length"])


def archive(url, checksum, prefix):
    return {"url": url, "checksum": checksum, "size": size(url), "prefix": prefix}


def node(version):
    if not version:
        version = next(r["version"][1:] for r in fetch_json("https://nodejs.org/dist/index.json")
                       if r["version"].startswith(f"v{NODE_MAJOR}."))
    base = f"https://nodejs.org/dist/v{version}/"
    sums = {name: digest for digest, name in
            (line.split() for line in fetch(base + "SHASUMS256.txt").decode().splitlines())}
    result = {"version": version}
    for key, (file, *_) in PLATFORMS.items():
        name = f"node-v{version}-{file}"
        folder = name.removesuffix(".tar.gz").removesuffix(".zip") + "/"
        result[key] = [archive(base + name, sums[name], folder)]
    return result


def dotnet(version):
    channel = fetch_json("https://builds.dotnet.microsoft.com/dotnet/release-metadata/"
                         f"{DOTNET_CHANNEL}/releases.json")
    version = version or channel["latest-sdk"]
    sdk = next(sdk for release in channel["releases"] for sdk in release["sdks"]
               if sdk["version"] == version)
    result = {"version": version}
    for key, (_, rid, *_) in PLATFORMS.items():
        file = next(f for f in sdk["files"]
                    if f["rid"] == rid and f["name"].endswith((".tar.gz", ".zip")))
        result[key] = [archive(file["url"], file["hash"].lower(), "")]
    return result


def python(version):
    # The version is "<Python>+<build date>".
    tag = version.split("+")[1] if version else None
    release = fetch_json("https://api.github.com/repos/astral-sh/python-build-standalone/releases/"
                         + (f"tags/{tag}" if tag else "latest"))
    result = {}
    for key, (_, _, target, *_) in PLATFORMS.items():
        asset = next(a for a in release["assets"]
                     if a["name"].startswith(f"cpython-{PYTHON_MINOR}.")
                     and a["name"].endswith(f"-{target}-install_only_stripped.tar.gz"))
        result["version"] = asset["name"].split("-")[1]
        digest = asset["digest"].removeprefix("sha256:")
        result[key] = [archive(asset["browser_download_url"], digest, "python/")]
    return result


def rust(version):
    channel = tomllib.loads(fetch("https://static.rust-lang.org/dist/channel-rust-"
                                  f"{version or 'stable'}.toml").decode())
    version = channel["pkg"]["rustc"]["version"].split()[0]
    result = {"version": version}
    for key, (*_, target, _) in PLATFORMS.items():
        parts = ["rustc", "cargo", "rust-std"]
        if target.endswith("windows-gnu"):
            parts.append("rust-mingw")
        files = []
        for part in parts:
            package = channel["pkg"][part]["target"][target]
            name = package["url"].rsplit("/", 1)[1].removesuffix(".tar.gz")
            inner = f"rust-std-{target}" if part == "rust-std" else part
            files.append(archive(package["url"], package["hash"], f"{name}/{inner}/"))
        # The source of the standard library, which rust-analyzer needs to know its types.
        source = channel["pkg"]["rust-src"]["target"]["*"]
        name = source["url"].rsplit("/", 1)[1].removesuffix(".tar.gz")
        files.append(archive(source["url"], source["hash"], f"{name}/rust-src/"))
        result[key] = files
    return result


def zig(version):
    # Zig is a complete C and C++ compiler in one archive. Its Python package is
    # a plain ZIP on a host made for automatic downloads.
    package = fetch_json("https://pypi.org/pypi/ziglang/" + (f"{version}/" if version else "") + "json")
    result = {"version": package["info"]["version"]}
    for key, (*_, suffix) in PLATFORMS.items():
        file = next(f for f in package["urls"] if f["filename"].endswith(suffix))
        result[key] = [archive(file["url"], file["digests"]["sha256"], "ziglang/")]
    return result


def main():
    pinned = {} if "--latest" in sys.argv else json.loads(OUTPUT.read_text())
    sources = {"python": python, "node": node, "dotnet": dotnet, "rust": rust, "c": zig}
    with ThreadPoolExecutor() as pool:
        jobs = {tool: pool.submit(find, pinned.get(tool, {}).get("version"))
                for tool, find in sources.items()}
        result = {tool: job.result() for tool, job in jobs.items()}
    OUTPUT.write_text(json.dumps(result, indent=2) + "\n")
    for tool, entry in result.items():
        size_mb = sum(file["size"] for file in entry["linux-x86_64"]) / 1e6
        print(f"{tool} {entry['version']}: {size_mb:.0f} MB on linux-x86_64")


if __name__ == "__main__":
    main()
