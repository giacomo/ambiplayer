"""Builds what a release offers: a zip and an installer, both with program, license and the
notices of all linked libraries.

Usage: python scripts/package.py [--exe-only | --exe PATH]
Writes target/dist/AmbiPlayer-<version>-windows-x64.zip and AmbiPlayer-<version>-setup.exe.
The installer needs Inno Setup 6 (winget install JRSoftware.InnoSetup).

The release workflow builds in two steps, so that the program can be signed in between: first
--exe-only, then --exe with the signed program.
"""

import argparse
import hashlib
import json
import os
import re
import shutil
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


def inno_compiler():
    folders = [("LOCALAPPDATA", "Programs/Inno Setup 6"), ("ProgramFiles(x86)", "Inno Setup 6")]
    places = [Path(os.environ[name]) / rest / "ISCC.exe" for name, rest in folders if name in os.environ]
    found = shutil.which("ISCC") or next((str(p) for p in places if p.is_file()), None)
    if not found:
        raise SystemExit("Inno Setup 6 is missing: winget install JRSoftware.InnoSetup")
    return found


def extensions(source, name):
    """A list of file name extensions from the program, so that there is only one of each."""
    text = (ROOT / "src" / source).read_text(encoding="utf-8")
    found = re.search(rf"const {name}: &\[&str\] = &\[(.*?)\];", text, re.DOTALL)
    if not found:
        raise SystemExit(f"const {name} not found in src/{source}")
    return re.findall(r'"([^"]+)"', found.group(1))


def file_types():
    """The registry entries of the installer for every file type."""
    classes = {
        "Video": extensions("app.rs", "VIDEO"),
        "Audio": extensions("visualizer.rs", "AUDIO"),
        "Playlist": ["m3u", "m3u8"],
    }
    lines = []

    def entry(key, *rest):
        lines.append(f'Root: HKA; Subkey: "{key}"; ' + "; ".join(rest))

    for kind, endings in classes.items():
        for ending in endings:
            prog = f"AmbiPlayer.{kind}"
            entry(f"Software\\Classes\\.{ending}\\OpenWithProgids",
                  f'ValueType: string; ValueName: "{prog}"; ValueData: ""', "Flags: uninsdeletevalue")
            entry("Software\\Classes\\Applications\\{#Exe}\\SupportedTypes",
                  f'ValueType: string; ValueName: ".{ending}"; ValueData: ""')
            entry("Software\\AmbiPlayer\\Capabilities\\FileAssociations",
                  f'ValueType: string; ValueName: ".{ending}"; ValueData: "{prog}"')
            if kind == "Playlist":
                continue
            verb = f"Software\\Classes\\SystemFileAssociations\\.{ending}\\shell\\AmbiPlayer"
            entry(verb, 'ValueType: string; ValueData: "{cm:PlayWith}"',
                  "Flags: uninsdeletekey", "Tasks: contextmenu")
            entry(verb, 'ValueType: string; ValueName: "Icon"; ValueData: "{app}\\{#Exe},0"',
                  "Tasks: contextmenu")
            entry(verb, 'ValueType: string; ValueName: "MultiSelectModel"; ValueData: "Player"',
                  "Tasks: contextmenu")
            entry(verb + "\\command",
                  'ValueType: string; ValueData: """{app}\\{#Exe}"" --open ""%1"""', "Tasks: contextmenu")
    return "\n".join(lines) + "\n"


def installer(exe, version, third_party):
    notices_file = DIST / "THIRD-PARTY-LICENSES.txt"
    notices_file.write_text(third_party, encoding="utf-8")
    types_file = DIST / "file-types.iss"
    types_file.write_text(file_types(), encoding="utf-8-sig")
    defines = {
        "Version": version,
        "Program": exe,
        "Notices": notices_file,
        "FileTypes": types_file,
        "OutputDir": DIST,
    }
    command = [inno_compiler(), "/Qp", *(f"/D{name}={value}" for name, value in defines.items())]
    subprocess.run([*command, str(ROOT / "installer" / "AmbiPlayer.iss")], cwd=ROOT, check=True)
    return DIST / f"AmbiPlayer-{version}-setup.exe"


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main(program=None):
    """Returns every file of the release with its SHA-256. Builds the program unless given one."""
    inno_compiler()  # fails before the long build
    exe = program or build()
    version, third_party = notices()
    name = f"AmbiPlayer-{version}-windows-x64"
    archive = DIST / f"{name}.zip"
    with zipfile.ZipFile(archive, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        z.write(exe, f"{name}/AmbiPlayer.exe")
        z.write(ROOT / "LICENSE", f"{name}/LICENSE.txt")
        z.write(ROOT / "README.md", f"{name}/README.md")
        z.writestr(f"{name}/THIRD-PARTY-LICENSES.txt", third_party)
    files = [(path, sha256(path)) for path in (installer(exe, version, third_party), archive)]
    for path, digest in files:
        print(path)
        print("sha256", digest)
    return files


def command_line():
    parser = argparse.ArgumentParser(description="Build the zip and the setup.")
    step = parser.add_mutually_exclusive_group()
    step.add_argument("--exe-only", action="store_true", help="only build the program")
    step.add_argument("--exe", type=Path, help="package this program instead of building one")
    args = parser.parse_args()
    if args.exe_only:
        print(build())
    else:
        main(args.exe.resolve() if args.exe else None)


if __name__ == "__main__":
    command_line()
