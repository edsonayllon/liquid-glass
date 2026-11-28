#!/usr/bin/env python3
"""Tests tag_release.sh against throwaway repositories.

Each case builds a `release` branch the way release PRs land on it, a bare
"origin" to push tags to, and, where needed, a .crate file like the one
crates.io serves, then runs the real script and checks which commit
`vVERSION` ends up on. Runs on any Python 3; needs git, curl, tar and jq.
Run with: python3 .github/scripts/test_tag_release.py
"""

import io
import json
import os
import subprocess
import tarfile
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("tag_release.sh")
NAME = "liquid-glass"

# Isolated from the user's and the system's git config (signing, hooks, ...).
GIT_ENV = dict(
    os.environ,
    GIT_CONFIG_GLOBAL=os.devnull,
    GIT_CONFIG_NOSYSTEM="1",
    GIT_AUTHOR_NAME="test",
    GIT_AUTHOR_EMAIL="test@example.com",
    GIT_COMMITTER_NAME="test",
    GIT_COMMITTER_EMAIL="test@example.com",
)


class Release(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        root = Path(self.tmp.name)
        self.origin = root / "origin.git"
        self.repo = root / "repo"
        self.git(root, "init", "-q", "--bare", str(self.origin))
        self.git(root, "init", "-q", "-b", "release", str(self.repo))
        self.git(self.repo, "remote", "add", "origin", str(self.origin))
        self.commit_file("README.md", "liquid-glass\n", "Initial commit")
        self.git(self.repo, "checkout", "-q", "-b", "main")

    def tearDown(self):
        self.tmp.cleanup()

    # -- helpers -------------------------------------------------------------

    def git(self, cwd, *args):
        return subprocess.run(
            ["git", *args], cwd=cwd, env=GIT_ENV, capture_output=True, text=True, check=True
        ).stdout.strip()

    def commit_file(self, name, text, message):
        (self.repo / name).write_text(text)
        self.git(self.repo, "add", "-A")
        self.git(self.repo, "commit", "-q", "-m", message)
        return self.git(self.repo, "rev-parse", "HEAD")

    def on_main(self, name, text, message):
        self.git(self.repo, "checkout", "-q", "main")
        return self.commit_file(name, text, message)

    def merge_into_release(self, message):
        self.git(self.repo, "checkout", "-q", "release")
        self.git(self.repo, "merge", "-q", "--no-ff", "-m", message, "main")
        return self.git(self.repo, "rev-parse", "HEAD")

    def crate(self, version, vcs_info):
        """A .crate (gzipped tar) as cargo packages it, with `vcs_info` as
        its .cargo_vcs_info.json (None leaves the file out; bytes are
        written as they are)."""
        path = Path(self.tmp.name) / f"{NAME}-{version}.crate"
        with tarfile.open(path, "w:gz") as tar:
            files = {"Cargo.toml": b'[package]\nname = "liquid-glass"\n'}
            if vcs_info is not None:
                files[".cargo_vcs_info.json"] = (
                    vcs_info if isinstance(vcs_info, bytes) else json.dumps(vcs_info).encode()
                )
            for name, data in files.items():
                entry = tarfile.TarInfo(f"{NAME}-{version}/{name}")
                entry.size = len(data)
                tar.addfile(entry, io.BytesIO(data))
        return path.as_uri()

    def run_script(self, version, published, crate_url=None):
        env = dict(GIT_ENV, NAME=NAME, VERSION=version, PUBLISHED="true" if published else "false")
        if crate_url:
            env["CRATE_URL"] = crate_url
        return subprocess.run(
            ["bash", str(SCRIPT)], cwd=self.repo, env=env, capture_output=True, text=True
        )

    def tagged(self, version):
        """The commit `vVERSION` points at on origin, or None."""
        out = self.git(self.origin, "tag", "--list", f"v{version}", "--format=%(objectname)")
        return out or None

    def release_0_1(self):
        self.on_main("Cargo.toml", 'version = "0.1.0"\n', "feat: 0.1.0")
        return self.merge_into_release("Merge PR #1 (0.1.0)")

    # -- cases ---------------------------------------------------------------

    def test_published_in_this_run_tags_head(self):
        published = self.release_0_1()
        result = self.run_script("0.1.0", published=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.tagged("0.1.0"), published)

    def test_later_run_tags_the_commit_the_crate_was_published_from(self):
        # A re-run after a failed tag push, or a later push without a bump:
        # HEAD has moved on, but the crate says which commit was published.
        published = self.release_0_1()
        self.on_main("src.rs", "// fix\n", "fix: something")
        self.merge_into_release("Merge PR #2 (no bump)")
        url = self.crate("0.1.0", {"git": {"sha1": published}, "path_in_vcs": ""})
        result = self.run_script("0.1.0", published=False, crate_url=url)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.tagged("0.1.0"), published)

    def test_rebase_merged_release_tags_the_published_tip(self):
        # Commits land on release one by one (no merge commit); the version
        # was bumped in an earlier one, but the tip is what was published.
        self.git(self.repo, "checkout", "-q", "release")
        self.commit_file("Cargo.toml", 'version = "0.1.0"\n', "chore: 0.1.0")
        tip = self.commit_file("src.rs", "// feature\n", "feat: more")
        url = self.crate("0.1.0", {"git": {"sha1": tip}, "path_in_vcs": ""})
        result = self.run_script("0.1.0", published=False, crate_url=url)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.tagged("0.1.0"), tip)

    def test_an_existing_tag_is_left_alone(self):
        first = self.release_0_1()
        self.git(self.repo, "tag", "v0.1.0", first)
        self.git(self.repo, "push", "-q", "origin", "v0.1.0")
        self.on_main("src.rs", "// fix\n", "fix: something")
        self.merge_into_release("Merge PR #2")
        result = self.run_script("0.1.0", published=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.tagged("0.1.0"), first)

    def test_crate_without_vcs_info_tags_nothing(self):
        self.release_0_1()
        result = self.run_script("0.1.0", published=False, crate_url=self.crate("0.1.0", None))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("doesn't record the commit", result.stdout)
        self.assertIsNone(self.tagged("0.1.0"))

    def test_crate_from_a_dirty_tree_tags_nothing(self):
        published = self.release_0_1()
        url = self.crate("0.1.0", {"git": {"sha1": published, "dirty": True}})
        result = self.run_script("0.1.0", published=False, crate_url=url)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("uncommitted changes", result.stdout)
        self.assertIsNone(self.tagged("0.1.0"))

    def test_crate_from_an_unknown_commit_tags_nothing(self):
        self.release_0_1()
        url = self.crate("0.1.0", {"git": {"sha1": "1234567890123456789012345678901234567890"}})
        result = self.run_script("0.1.0", published=False, crate_url=url)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("isn't in this repository", result.stdout)
        self.assertIsNone(self.tagged("0.1.0"))

    def test_failed_download_fails_the_step(self):
        self.release_0_1()
        missing = (Path(self.tmp.name) / "missing.crate").as_uri()
        result = self.run_script("0.1.0", published=False, crate_url=missing)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Couldn't download", result.stdout)
        self.assertIsNone(self.tagged("0.1.0"))

    def test_dirty_crate_without_a_commit_says_no_commit_is_recorded(self):
        self.release_0_1()
        url = self.crate("0.1.0", {"git": {"dirty": True}})
        result = self.run_script("0.1.0", published=False, crate_url=url)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("doesn't record the commit", result.stdout)
        self.assertIsNone(self.tagged("0.1.0"))

    def test_unreadable_vcs_info_tags_nothing_and_says_why(self):
        self.release_0_1()
        url = self.crate("0.1.0", b'{"git": {"sha1": ')
        result = self.run_script("0.1.0", published=False, crate_url=url)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("couldn't be read", result.stdout)
        self.assertIsNone(self.tagged("0.1.0"))

    def test_corrupt_download_fails_the_step(self):
        self.release_0_1()
        corrupt = Path(self.tmp.name) / "corrupt.crate"
        corrupt.write_bytes(b"<html>Service Unavailable</html>")
        result = self.run_script("0.1.0", published=False, crate_url=corrupt.as_uri())
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("isn't a readable crate", result.stdout)
        self.assertIsNone(self.tagged("0.1.0"))

    def test_unreachable_origin_fails_the_step(self):
        # A network or auth error must not pass for "not tagged yet".
        self.release_0_1()
        self.git(self.repo, "remote", "set-url", "origin", str(Path(self.tmp.name) / "gone.git"))
        result = self.run_script("0.1.0", published=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Couldn't check", result.stdout)
        self.assertIsNone(self.tagged("0.1.0"))


if __name__ == "__main__":
    unittest.main()
