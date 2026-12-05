# Releasing a new version

From an up-to-date `main` with a clean working tree, run one of:

```bash
npm run release:patch   # 0.2.1 -> 0.2.2
npm run release:minor   # 0.2.1 -> 0.3.0
npm run release:major   # 0.2.1 -> 1.0.0
```

That's it. The command:

1. Bumps the version in `package.json` and syncs it to `src-tauri/Cargo.toml` and
   `Cargo.lock` (`tauri.conf.json` reads it from `package.json`).
2. Commits `chore: release X.Y.Z` and tags it `crosszones-vX.Y.Z`.
3. Pushes the commit and the tag.

Pushing the tag starts the `release` workflow. It creates a GitHub release with
notes generated from the merged PRs and commits, builds macOS (Apple Silicon and
Intel), Windows and Linux, and publishes the release once every build succeeds.
If a build fails, the release stays a draft. Fix the problem, then re-run the
failed jobs, or re-run the workflow from the Actions tab with the tag as input.

## Where the version lives

`package.json` holds the version. Don't edit the version in `Cargo.toml` or
`tauri.conf.json` by hand.
