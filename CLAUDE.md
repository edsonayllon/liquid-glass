# Working notes for agents

## GitHub Actions, tests and releases

- GitHub Actions minutes are kept for semantic release and the deploy that ships with it. Never add or start a
  workflow that tests, lints, checks or takes screenshots, on any branch.
- Before any push or pull request, check what it would start: read `on:` in `.github/workflows` on the branch being
  pushed and on the pull request's base. If it would start anything but a release Edson asked for, don't.
- Tests run on our own machines, never on GitHub. `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings`, `python3 .github/scripts/test_tag_release.py -v`.
- While reviewing or fixing, run only the tests that cover the code that changed. Run the full suite once, after the
  last review's fixes.
- Releases here are cut by release-plz (README.md, Releasing), not semantic release.
