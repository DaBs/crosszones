# Releasing a new version

Releases run entirely in GitHub Actions:

1. Go to **Actions → release → Run workflow**.
2. Pick the branch (normally `main`) and the bump: `patch`, `minor` or `major`.
   You can also type an exact version, e.g. `1.0.0`.
3. Click **Run workflow**.

From the command line, this does the same:

```bash
gh workflow run release.yml -f bump=patch
```

The workflow then:

1. Works out the next version from the latest `crosszones-vX.Y.Z` tag.
2. Tags the commit and creates a draft GitHub release with notes generated from
   the merged PRs since the last release.
3. Builds macOS (Apple Silicon and Intel), Windows and Linux, and uploads the
   installers to the release.
4. Publishes the release once every build succeeds.

If a build fails, the release stays a draft. Fix the problem in a new commit,
then delete the draft release and its tag, and run the workflow again. For a
flaky failure, just use **Re-run failed jobs**.

## Where the version lives

The git tags hold the version. `package.json` on `main` stays at `0.0.0`; the
workflow writes the real version into `package.json`, `Cargo.toml` and
`Cargo.lock` during the build (`tauri.conf.json` reads it from `package.json`).
Nothing needs to be committed to release.
