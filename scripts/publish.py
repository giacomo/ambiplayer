"""Creates the GitHub release of a tag from the files in target/dist. Run by the release workflow.

Usage: python scripts/publish.py v1.2.3 [--signed]
"""

import argparse
import sys

sys.dont_write_bytecode = True
import package  # noqa: E402  (the scripts next to this one)
import release  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description="Publish the built files of a tag.")
    parser.add_argument("tag")
    parser.add_argument("--signed", action="store_true", help="the files carry a signature")
    args = parser.parse_args()

    version = args.tag.removeprefix("v")
    names = (f"AmbiPlayer-{version}-setup.exe", f"AmbiPlayer-{version}-windows-x64.zip")
    files = [(package.DIST / name, package.sha256(package.DIST / name)) for name in names]
    notes_file = package.DIST / "release-notes.md"
    notes = release.notes(release.changes(args.tag), files, args.signed)
    notes_file.write_text(notes, encoding="utf-8")
    release.run(
        "gh", "release", "create", args.tag, *(str(path) for path, _ in files),
        "--verify-tag", "--title", f"AmbiPlayer {version}", "--notes-file", str(notes_file),
    )


if __name__ == "__main__":
    main()
