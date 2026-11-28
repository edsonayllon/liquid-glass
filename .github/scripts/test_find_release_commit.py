#!/usr/bin/env python3
"""Tests find_release_commit.py against throwaway repositories.

Each case builds a `release` branch the way release PRs are merged into it
(merge commits off `main`) and checks which commit the publish workflow
would tag. Run with: python3 .github/scripts/test_find_release_commit.py
"""

import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("find_release_commit.py")

# Isolated from the user's and the system's git config (signing, hooks, ...).
GIT_ENV = {
    **os.environ,
    "GIT_CONFIG_GLOBAL": os.devnull,
    "GIT_CONFIG_NOSYSTEM": "1",
    "GIT_AUTHOR_NAME": "test",
    "GIT_AUTHOR_EMAIL": "test@example.com",
    "GIT_COMMITTER_NAME": "test",
    "GIT_COMMITTER_EMAIL": "test@example.com",
}

CARGO_TOML = """[package]
name = "liquid-glass"
version = "{version}"
edition = "2021"

[dependencies]
raw-window-handle = {{ version = "0.6" }}
"""


class Repo:
    """A repository with `release` (starting from a commit without
    Cargo.toml, like the real one) and `main`."""

    def __init__(self, path: Path):
        self.path = path
        self.git("init", "-q", "-b", "release")
        self.write("README.md", "liquid-glass\n")
        self.commit("Initial commit")
        self.git("checkout", "-q", "-b", "main")

    def git(self, *args: str) -> str:
        return subprocess.run(
            ["git", *args],
            cwd=self.path,
            env=GIT_ENV,
            capture_output=True,
            text=True,
            check=True,
        ).stdout.strip()

    def write(self, name: str, text: str, newline: str = "\n") -> None:
        with open(self.path / name, "w", newline=newline) as f:
            f.write(text)

    def commit(self, message: str) -> str:
        self.git("add", "-A")
        self.git("commit", "-q", "-m", message)
        return self.git("rev-parse", "HEAD")

    def on_main(self, name: str, text: str, message: str, newline: str = "\n") -> None:
        self.git("checkout", "-q", "main")
        self.write(name, text, newline)
        self.commit(message)

    def merge_into_release(self, message: str) -> str:
        self.git("checkout", "-q", "release")
        self.git("merge", "-q", "--no-ff", "-m", message, "main")
        return self.git("rev-parse", "HEAD")

    def find(self, version: str) -> str:
        return subprocess.run(
            [sys.executable, str(SCRIPT), version],
            cwd=self.path,
            env=GIT_ENV,
            capture_output=True,
            text=True,
            check=True,
        ).stdout.strip()


class FindReleaseCommit(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.repo = Repo(Path(self.tmp.name))
        self.repo.on_main("Cargo.toml", CARGO_TOML.format(version="0.1.0"), "feat: 0.1.0")
        self.release_0_1 = self.repo.merge_into_release("Merge PR #1 (0.1.0)")

    def tearDown(self):
        self.tmp.cleanup()

    def test_first_release_tags_its_merge(self):
        self.assertEqual(self.repo.find("0.1.0"), self.release_0_1)

    def test_later_merge_without_a_bump_still_tags_the_release_merge(self):
        self.repo.on_main("src.rs", "// fix\n", "fix: something")
        self.repo.merge_into_release("Merge PR #2 (no bump)")
        self.assertEqual(self.repo.find("0.1.0"), self.release_0_1)

    def test_a_bump_tags_the_new_merge(self):
        self.repo.on_main("Cargo.toml", CARGO_TOML.format(version="0.2.0"), "chore: 0.2.0")
        release_0_2 = self.repo.merge_into_release("Merge PR #3 (0.2.0)")
        self.assertEqual(self.repo.find("0.2.0"), release_0_2)

    def test_same_version_in_a_dependency_table_or_a_moved_line_is_ignored(self):
        # A text match on `version = "0.1.0"` would take this merge for the
        # release: it adds that exact line and moves the package's own.
        moved = CARGO_TOML.format(version="0.1.0").replace(
            'name = "liquid-glass"\nversion = "0.1.0"\n',
            'version = "0.1.0"\nname = "liquid-glass"\n',
        )
        moved += '\n[dependencies.other]\nversion = "0.1.0"\npath = "other"\n'
        self.repo.on_main("Cargo.toml", moved, "chore: dependency table, reordered keys")
        self.repo.merge_into_release("Merge PR #2 (no bump)")
        self.assertEqual(self.repo.find("0.1.0"), self.release_0_1)

    def test_reformatting_and_crlf_are_ignored(self):
        reformatted = CARGO_TOML.format(version="0.1.0").replace(
            'version = "0.1.0"', 'version="0.1.0"'
        )
        self.repo.on_main("Cargo.toml", reformatted, "style: reformat", newline="\r\n")
        self.repo.merge_into_release("Merge PR #2 (no bump)")
        self.assertEqual(self.repo.find("0.1.0"), self.release_0_1)

    def test_a_version_not_on_head_finds_nothing(self):
        self.assertEqual(self.repo.find("0.9.9"), "")
        # And an older version that HEAD has moved on from.
        self.repo.on_main("Cargo.toml", CARGO_TOML.format(version="0.2.0"), "chore: 0.2.0")
        self.repo.merge_into_release("Merge PR #3 (0.2.0)")
        self.assertEqual(self.repo.find("0.1.0"), "")

    def test_a_version_cargo_toml_does_not_state_finds_nothing(self):
        workspace = CARGO_TOML.format(version="0.1.0").replace(
            'version = "0.1.0"', "version.workspace = true"
        )
        self.repo.on_main("Cargo.toml", workspace, "chore: workspace version")
        self.repo.merge_into_release("Merge PR #2")
        self.assertEqual(self.repo.find("0.1.0"), "")


if __name__ == "__main__":
    unittest.main()
