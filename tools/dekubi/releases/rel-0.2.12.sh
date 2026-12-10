#!/usr/bin/env bash
# Owner runs: creates the v0.2.12 pre-release on Dekubi/Dekubi-Ally-X with the zip and SHA256SUMS.txt.
D="../dist/Dekubi-Larp-0.2.12"
gh release create v0.2.12 --repo Dekubi/Dekubi-Ally-X --target dekubi-larp/0.2.12 --prerelease \
  --title "Dekubi X 0.2.12" --notes-file docs/release-notes/0.2.12.md \
  "$D/Dekubi-Larp-0.2.12-portable.zip" "$D/SHA256SUMS.txt"
