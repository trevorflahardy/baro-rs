# Releasing

Firmware and hardware are released separately, each with its own version and tag namespace.

| What | Version lives in | Tag | Workflow |
| --- | --- | --- | --- |
| Firmware and software (`baro-firmware`, `baro-core`, `baro-simulator`) | `[workspace.package] version` in the root `Cargo.toml` | `vX.Y.Z` | `release_please.yml`, then `firmware_release.yml` |
| Hardware (main board) | the tag | `hw-<board>-<revision>`, e.g. `hw-main-1` | `hardware_release.yml` |

`v*` and `hw-*` tags cannot be moved or deleted, and a published release cannot be changed. A bad release is fixed by releasing a new version. Never push a `v*` tag by hand. Only the release pull request creates them, and a tag pushed by hand builds nothing yet can never be removed.

## Versions

**Firmware** follows semantic versioning, computed by [release-please](https://github.com/googleapis/release-please) from conventional commits. Pull requests are squash-merged, so the pull request title is the commit that counts:

| Title | Below 1.0.0 | From 1.0.0 |
| --- | --- | --- |
| `fix: …`, `perf: …` | patch | patch |
| `feat: …` | minor | minor |
| `feat!: …` or a `BREAKING CHANGE:` footer | minor | major |

Other types (`docs`, `ci`, `chore`, `refactor`, `test`) do not trigger a release and stay out of the changelog. Commits that only touch `hardware/` are ignored. `.release-please-manifest.json` records the last released version; release-please keeps it in step with `Cargo.toml`.

The firmware logs its version at boot (`baro-firmware X.Y.Z`), and the same version is in the image's app descriptor.

**Hardware** revisions are whole numbers per board, raised by one for every revision sent to fabrication, independent of the firmware version.

## Cut a firmware release

1. Merge pull requests into `master` as usual. release-please keeps one pull request titled `chore: release vX.Y.Z` open and updates it on every merge. It bumps the version in `Cargo.toml`, `Cargo.lock` and `.release-please-manifest.json`, and adds the new section to `CHANGELOG.md`.
2. When you want to release, open that pull request and check the version and changelog.
3. Wait for **CI passed** and **Hardware passed**, then squash-merge it.
4. On the merge, the **Release Please** workflow tags `vX.Y.Z` and opens a draft release with the changelog section. Its **Firmware release** job then:
   - checks that the tag matches the version in `Cargo.toml`
   - builds the firmware with no Wi-Fi credentials and no build cache
   - writes the full-flash image, the application image, the ELF and `SHA256SUMS`
   - attaches them to the draft and publishes it
5. Check the release page. It should list the three images and `SHA256SUMS`.

If the firmware job fails, the tag and the draft release already exist:

- **Transient failure** (network, runner): re-run the failed jobs, or run **Firmware Release** from the Actions tab with the tag as input. It finishes only a release that is still a draft.
- **Needs a code change**: delete the draft release; the tag stays. Merge the fix, and it ships in the next release pull request.

Published images carry no Wi-Fi credentials. To join a network, build from source with your own `.env`.

## Cut a hardware release

1. Confirm the board may be fabricated: on an up-to-date `master`, `make hw-release-gate` must pass. It passes only when `BOARD_ORDERABLE` in `hardware/src/orderable.ts` is `true`, and that is set in the change that makes the board orderable. Do not push a tag while the gate fails. The tag cannot be deleted, so it would stay without a release and use up that revision number.
2. Pick the next revision: `git tag --list 'hw-main-*'` shows the ones used.
3. Tag `master` and push the tag:

   ```bash
   git switch master && git pull
   git tag -a hw-main-N -m "Main board revision N"
   git push origin hw-main-N
   ```

4. The **Hardware Release** workflow:
   - runs the orderable gate first
   - checks the tag name, the board and the export
   - builds `baro-hw-main-N.zip` with the Gerbers, KiCad board and schematic, netlist, BOM, pick-and-place, PCB image and a `SHA256SUMS` of its contents
   - publishes the zip and its `SHA256SUMS`, with notes listing the `hardware/` commits since the previous `hw-*` tag

## One-time setup

The **Release Please** workflow needs a repository secret named `RELEASE_PLEASE_TOKEN`. It is a fine-grained personal access token for this repository only, with read and write access to **Contents**, **Pull requests** and **Issues**. Renew it before it expires. While the secret is absent the workflow passes with a warning and keeps no release pull request.

`GITHUB_TOKEN` cannot be used for this:

- GitHub Actions is not allowed to open pull requests in this repository.
- A pull request opened with `GITHUB_TOKEN` never starts the required checks, so it could not be merged.
