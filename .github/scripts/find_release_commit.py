#!/usr/bin/env python3
"""Prints the commit on the current branch that brought a version in.

Usage: find_release_commit.py VERSION  (run inside the repository)

Walks the branch's own history (first parents, so a merge is one step) back
from HEAD while Cargo.toml's package version is still VERSION. The oldest
such commit is the one that brought the version in, i.e. the `release`
commit that was published. Prints its SHA, or nothing if HEAD's version
isn't VERSION or Cargo.toml can't be read.

Cargo.toml is parsed with tomllib, so formatting, line endings, dependency
tables or a moved `version` line can't mislead it. Used by the publish
workflow to tag releases; tested by test_find_release_commit.py.
"""

import subprocess
import sys
import tomllib


def package_version(sha: str) -> str | None:
    shown = subprocess.run(
        ["git", "show", f"{sha}:Cargo.toml"], capture_output=True, text=True
    )
    if shown.returncode != 0:
        return None
    try:
        version = tomllib.loads(shown.stdout)["package"]["version"]
    except (tomllib.TOMLDecodeError, KeyError, TypeError):
        return None
    return version if isinstance(version, str) else None


def find_release_commit(want: str) -> str:
    history = subprocess.run(
        ["git", "rev-list", "--first-parent", "HEAD"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout.split()
    found = ""
    for sha in history:
        if package_version(sha) != want:
            break
        found = sha
    return found


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("usage: find_release_commit.py VERSION")
    print(find_release_commit(sys.argv[1]))
