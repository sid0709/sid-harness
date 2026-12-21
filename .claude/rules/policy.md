# Policy

Always applied; mirrors AGENTS.md and .cursor/rules/policy.mdc.

## File size

- Code files must stay at or under 500 lines. This covers Rust and other
  source code. Markdown, JSON, TOML, lock files and other data or docs are
  exempt.
- Exempt from the limit: generated code and vendored third-party source.
  Keep these as upstream provides them.
- When a file passes 500 lines, split it before adding more code to it. Split
  into the smallest pieces that each still own one clear responsibility, so
  later growth has room.
- A split must not change behavior, logic or context. Move code as it is:
  do not rewrite, simplify or rename functions during the move. Re-export
  moved items from their old module path where other code uses them.
- Changing file and folder structure is allowed. Create subfolders and group
  the pieces under one module, for example `act/mod.rs` with
  `act/ledger.rs` and `act/review.rs`.
- Prove a split is behavior-neutral: it must build, and the existing tests
  must pass unchanged except for import paths.

## Module layout

- Give each file one responsibility that fits in a sentence. Name modules
  after the behavior they own.
- Keep `lib.rs` focused on the crate API and `main.rs` (if any) on startup.
- Start with private functions and types. Use `pub(crate)` for internal
  sharing and `pub` for intentional cross-crate APIs.

## Releases

- CI (`.github/workflows/ci.yml`) compiles the crate. When a merge into
  `main` brings a version that crates.io does not have, CI publishes it and
  tags it `v<version>`. A published version cannot be taken back.
- So raise `version` in `Cargo.toml` and `Cargo.lock` only in a change that
  is meant to be released, and merge it only with the owner's yes.
