# PR assets

Screenshots and other images referenced from pull request descriptions.
This branch shares no history with `master` and is never merged.

- One folder per pull request: `pr-<number>/`.
- UI screenshots come from the simulator: `make sim-shots PROFILE=<profile>`
  writes `<profile>-<page>.png` for every page.
- Link images by commit SHA, not by branch name, so a PR description keeps
  showing what was reviewed after the folder is updated:
  `https://raw.githubusercontent.com/trevorflahardy/baro-rs/<sha>/pr-13/round-240-dial-temperature.png`
