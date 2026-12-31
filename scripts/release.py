"""Starts a new version: raises the version number, tests, builds, tags and pushes. The release
workflow on GitHub then builds the files from the tag and publishes them.

Usage: release patch|minor|major|x.y.z [--dry-run]

A dry run does everything locally and then puts the version number back. Nothing is committed,
pushed or published.
"""

import argparse
import re
import subprocess
import sys

sys.dont_write_bytecode = True
import package  # noqa: E402  (the script next to this one)

ROOT = package.ROOT
MANIFEST = ROOT / "Cargo.toml"
LOCK = ROOT / "Cargo.lock"
BRANCH = "main"
VERSION_LINE = re.compile(r'^version = "(\d+)\.(\d+)\.(\d+)"$', re.MULTILINE)
EXACT_VERSION = re.compile(r"(\d+)\.(\d+)\.(\d+)")


def version_part(text):
    if text in ("patch", "minor", "major") or EXACT_VERSION.fullmatch(text):
        return text
    raise argparse.ArgumentTypeError("expected patch, minor, major or a version like 1.2.3")


def run(*command):
    subprocess.run(command, cwd=ROOT, check=True)


def output(*command):
    done = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE, encoding="utf-8")
    return done.stdout.strip()


def next_version(manifest, part):
    found = VERSION_LINE.search(manifest)
    if not found:
        raise SystemExit("No version line found in Cargo.toml")
    major, minor, patch = map(int, found.groups())
    if exact := EXACT_VERSION.fullmatch(part):
        wanted = tuple(map(int, exact.groups()))
        if wanted <= (major, minor, patch):
            raise SystemExit(f"{part} is not newer than {major}.{minor}.{patch}")
        return ".".join(map(str, wanted))
    if part == "major":
        return f"{major + 1}.0.0"
    if part == "minor":
        return f"{major}.{minor + 1}.0"
    return f"{major}.{minor}.{patch + 1}"


def check_ready(tag):
    """Fails before anything is changed."""
    if output("git", "branch", "--show-current") != BRANCH:
        raise SystemExit(f"Releases are made from the {BRANCH} branch")
    if output("git", "status", "--porcelain"):
        raise SystemExit("There are uncommitted changes; commit them first")
    run("git", "fetch", "--quiet", "--tags", "origin")
    if output("git", "rev-list", "--count", f"HEAD..origin/{BRANCH}") != "0":
        raise SystemExit(f"origin/{BRANCH} has commits you do not have; pull first")
    if output("git", "tag", "--list", tag):
        raise SystemExit(f"The tag {tag} already exists")


def changes(current=None):
    """The commit subjects since the release before `current`."""
    tags = output("git", "tag", "--list", "v*", "--merged", "HEAD", "--sort=-v:refname").split()
    tags = [tag for tag in tags if tag != current]
    since = [f"{tags[0]}..HEAD"] if tags else ["HEAD"]
    return output("git", "log", "--reverse", "--pretty=- %s", *since)


def notes(log, files, signed=False):
    signature = (
        "Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by "
        "[SignPath Foundation](https://signpath.org/)."
        if signed
        else "Neither is code signed, so Windows SmartScreen may warn on first start."
    )
    digests = "\n".join(f"- `{path.name}`: `{digest}`" for path, digest in files)
    return f"""## Changes

{log or "- No changes besides the version number"}

## Requirements

- Windows with a DirectX 12 graphics card
- [VLC media player](https://www.videolan.org/) 3.x, **64-bit**

## Installation

Run the setup, which adds AmbiPlayer to "Open with", or unzip the zip and run `AmbiPlayer.exe`.

{signature}

## License

GPL-3.0-or-later. The source code of this version is attached below. Notices of the libraries used
are in `THIRD-PARTY-LICENSES.txt`.

SHA-256:

{digests}
"""


def main():
    parser = argparse.ArgumentParser(prog="release", description="Publish a new version.")
    parser.add_argument("part", type=version_part, help="patch, minor, major or x.y.z")
    parser.add_argument("--dry-run", action="store_true", help="build only, publish nothing")
    args = parser.parse_args()

    before = {path: path.read_bytes() for path in (MANIFEST, LOCK)}
    manifest = before[MANIFEST].decode("utf-8")
    version = next_version(manifest.replace("\r\n", "\n"), args.part)
    tag = f"v{version}"
    if not args.dry_run:
        check_ready(tag)
    log = changes()

    committed = False
    try:
        line = VERSION_LINE.pattern.rstrip("$")
        updated = re.sub(line, f'version = "{version}"', manifest, count=1, flags=re.MULTILINE)
        MANIFEST.write_bytes(updated.encode("utf-8"))
        # Only brings our own entry in Cargo.lock up to date.
        run("cargo", "update", "--workspace", "--offline")
        run("cargo", "test", "--release", "--locked")
        files = package.main()

        if args.dry_run:
            print(f"\nDry run for {tag}. The release notes would be:\n\n{notes(log, files)}")
            return
        run("git", "add", "Cargo.toml", "Cargo.lock")
        run("git", "commit", "--quiet", "-m", f"Release {version}")
        committed = True
    finally:
        # A dry run or a failed build leaves no trace.
        if not committed:
            for path, content in before.items():
                path.write_bytes(content)

    run("git", "tag", "--annotate", tag, "-m", f"AmbiPlayer {version}")
    # Branch and tag together, or neither.
    run("git", "push", "--atomic", "origin", BRANCH, tag)
    print(f"\n{tag} is pushed. GitHub now builds and publishes the release: gh run watch")


if __name__ == "__main__":
    main()
