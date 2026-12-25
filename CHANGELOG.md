# Changelog

All notable changes to this crate are documented here. The project follows semantic versioning;
before 1.0, a minor bump (0.x to 0.y) signals a breaking change.

New entries go under `## Unreleased`. A release renames that section to `## X.Y.Z (YYYY-MM-DD)` and
opens a new, empty `## Unreleased` above it. `ci/changelog.sh` checks this structure on every pull
request, and `release.yml` publishes the released section as the GitHub Release notes.

## Unreleased

- `Cursor`: a strict reader of RFC 8259 over spans of a text, with `Text`, `Digits`, `Checked`,
  `Limits`, `Error`, and `Names` and `Word` for the names that a reader expects.
- `escaped`: the pieces of an escaped text.
- `is_template`: whether the constant parts of a message balance, for a constant beside them.
