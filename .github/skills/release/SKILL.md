---
name: release
description: Release a new version of Flausch. Use when the user asks to release, publish or ship a version, or to finish the release PR. Writes the user-facing F-Droid changelogs (English and German) in the open release PR, waits for CI and merges after the user agrees.
---

# Releasing Flausch

The Release workflow keeps the PR `chore: release vX.Y.Z` (branch `release/next`) up to date on every push to
`main`: version bump, `CHANGELOG.md` and drafts of the F-Droid changelogs. Merging it creates a draft
release, attaches the signed APK and publishes it, which creates the tag. Your job is to turn the drafts into texts for users and merge.
See "Workflow" in `AGENTS.md` for the background.

## 1. Find the release PR

```sh
gh pr list --head release/next --state open --json number,title,url
```

No PR means there is no `feat` or `fix` since the last tag: tell the user and stop. Otherwise note the version
from the title and check out the branch:

```sh
git fetch origin release/next && git switch -C release/next origin/release/next
```

## 2. Golden backup for a new data version

```sh
git diff vLAST..origin/main -- src/model.rs | grep -E '^[-+]pub const (LIBRARY|SETTINGS)_VERSION'
```

(`vLAST` is the latest tag.) If a version changed, the release needs a golden backup (see "Rules for data
changes" in `AGENTS.md`). The release PR is rebuilt on every push and keeps only the changelogs, so add it to
`main` instead, in its own PR: on a branch from `main`, make sure `write_golden_backup` in `src/storage.rs` writes
every kind of data the release knows, then

```sh
GOLDEN_OUT=tests/fixtures/backups/vX.Y.Z.zip cargo test --lib write_golden_backup -- --ignored
```

and add a check for it to `golden_backups_restore` (like `check_v1_0_1`). Open the PR as
`test: golden backup for vX.Y.Z`, merge it after CI, and continue with the release PR once it has been rebuilt.

## 3. Write the changelogs

Read the new section of `CHANGELOG.md` and the drafts in
`fastlane/metadata/android/{en-US,de-DE}/changelogs/<versionCode>.txt` (the only new files there). Rewrite both:

- For users, not developers: what they can do now or what works better. Merge related points, drop internal
  changes (CI, refactoring, tooling) and PR numbers.
- One point per line, each starting with `• `. The app shows them as a list.
- At most 500 characters per file (F-Droid's limit), the shorter the better.
- German: a translation of the English text, without the `TODO` line. Use the app's own words from
  `lang/de/LC_MESSAGES/flausch.po` (e.g. Projekt, Teil, Reihe, Anleitung).
- Look at earlier files in the same directories for tone and length.

Show both texts to the user and wait for their OK or changes. Don't push before that.

## 4. Push

```sh
cargo test changes        # every release has both changelogs, no TODO, max. 500 characters
git add fastlane/metadata/android && git commit -m "docs: changelog for vX.Y.Z"
git push origin release/next
```

If the push is rejected, `main` moved and the workflow rebuilt the branch. It keeps edited changelogs and appends
new points (German gets `TODO` again). Fetch, check out again and repeat step 3 for the new points.

## 5. Merge after the user agrees

```sh
gh pr checks <number> --watch
```

Report the result. Merge only when CI is green and the user says so; keep the title, it starts the release jobs (draft, build, sign):

```sh
gh pr merge <number> --squash
```

Then watch the run (`gh run list --workflow release.yml --limit 1`, `gh run watch <id>`) and report the release
URL (`gh release view vX.Y.Z --json url,assets`). If the job failed, the release is still a draft without a tag:
report the error; once it is fixed, `gh workflow run release.yml -f attach=X.Y.Z` builds the APK and publishes.
F-Droid picks up the tag by itself.
