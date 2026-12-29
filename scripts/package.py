"""Builds the release zip: program, license and the notices of all linked libraries.

Usage: python scripts/package.py
Writes target/dist/AmbiPlayer-<version>-windows-x64.zip.
"""

import hashlib
import json
import os
import subprocess
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DIST = ROOT / "target" / "dist"
TARGET = "x86_64-pc-windows-msvc"
NOTICE_PREFIXES = ("LICENSE", "LICENCE", "COPYING", "COPYRIGHT", "NOTICE", "UNLICENSE", "OFL", "UFL")


def cargo(*args, **kwargs):
    return subprocess.run(["cargo", *args], cwd=ROOT, check=True, **kwargs)


def cargo_output(*args):
    return cargo(*args, stdout=subprocess.PIPE, encoding="utf-8").stdout


def build():
    """A self-contained executable without paths of the building machine."""
    home = Path.home()
    flags = [
        # Link the C runtime statically, so that no redistributable has to be installed.
        "-Ctarget-feature=+crt-static",
        # Later entries win, so the more specific folders come last.
        f"--remap-path-prefix={home}=~",
        f"--remap-path-prefix={os.environ.get('CARGO_HOME', home / '.cargo')}=cargo",
        f"--remap-path-prefix={os.environ.get('RUSTUP_HOME', home / '.rustup')}=rustup",
        f"--remap-path-prefix={ROOT}=.",
    ]
    # The encoded variant also works with spaces in paths.
    env = dict(os.environ, CARGO_ENCODED_RUSTFLAGS="\x1f".join(flags))
    cargo("build", "--release", "--locked", "--target", TARGET, "--target-dir", str(DIST), env=env)

    exe = DIST / TARGET / "release" / "ambiplayer.exe"
    content = exe.read_bytes()
    if str(home).encode() in content:
        raise SystemExit(f"{exe} still contains paths below {home}")
    if b"vcruntime" in content.lower():
        raise SystemExit(f"{exe} still needs the Visual C++ runtime")
    return exe


def notices():
    """The license texts of every library that ends up in the program."""
    metadata = json.loads(
        cargo_output("metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET)
    )
    tree = cargo_output(
        "tree", "--locked", "--target", TARGET, "-e", "normal", "--prefix", "none", "-f", "{p}"
    )
    used = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    own = next(p for p in metadata["packages"] if p["name"] == "ambiplayer")
    packages = sorted(
        (p for p in metadata["packages"] if p is not own and (p["name"], "v" + p["version"]) in used),
        key=lambda p: (p["name"], p["version"]),
    )

    texts, without = {}, []
    for package in packages:
        folder = Path(package["manifest_path"]).parent
        files = sorted(
            f
            for f in folder.rglob("*")
            if f.is_file()
            and (
                f.name.upper().startswith(NOTICE_PREFIXES)
                or (f.parent.name == "fonts" and f.suffix == ".txt")
            )
        )
        label = f'{package["name"]} {package["version"]} ({package["license"] or "see files"})'
        if not files:
            authors = ", ".join(package["authors"]) or "the authors"
            without.append(f"{label}\n  by {authors}\n  {package['repository'] or ''}")
        for f in files:
            text = f.read_text(encoding="utf-8", errors="replace").replace("\r\n", "\n").strip()
            texts.setdefault(text, []).append(f"{label}: {f.name}")

    out = ["AmbiPlayer uses the following libraries. Their license texts follow.", ""]
    out += [f'- {p["name"]} {p["version"]} ({p["license"] or "see files"})' for p in packages]
    if without:
        out += [
            "",
            "Published without a license file of their own; the standard text of the named",
            "license applies (copies of MIT and Apache-2.0 appear below):",
            "",
            *without,
        ]
    for text, owners in texts.items():
        out += ["", "=" * 78, *owners, "=" * 78, "", text]
    # Microsoft's loader is linked into the program, and its crate ships without this notice.
    loader = (ROOT / "assets" / "WebView2-LICENSE.txt").read_text(encoding="utf-8-sig")
    out += ["", "=" * 78, "Microsoft Edge WebView2 SDK (WebView2Loader)", "=" * 78, ""]
    out.append(loader.replace("\r\n", "\n").strip())
    print(f"{len(packages)} libraries, {len(without)} without a license file of their own")
    return own["version"], "\n".join(out) + "\n"


def main():
    exe = build()
    version, third_party = notices()
    name = f"AmbiPlayer-{version}-windows-x64"
    archive = DIST / f"{name}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        z.write(exe, f"{name}/AmbiPlayer.exe")
        z.write(ROOT / "LICENSE", f"{name}/LICENSE.txt")
        z.write(ROOT / "README.md", f"{name}/README.md")
        z.writestr(f"{name}/THIRD-PARTY-LICENSES.txt", third_party)
    digest = hashlib.sha256(archive.read_bytes()).hexdigest()
    print(archive)
    print("sha256", digest)
    return archive, digest


if __name__ == "__main__":
    main()
