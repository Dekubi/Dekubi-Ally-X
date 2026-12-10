#!/usr/bin/env bash
# Owner runs: creates the v0.2.8 pre-release on Dekubi/Dekubi-Ally-X with the zip and SHA256SUMS.txt.
D="../dist/Dekubi-Larp-0.2.8"
gh release create v0.2.8 --repo Dekubi/Dekubi-Ally-X --target dekubi-larp/0.2.8 --prerelease \
  --title "Dekubi X 0.2.8" --notes-file docs/release-notes/0.2.8.md \
  "$D/Dekubi-Larp-0.2.8-portable.zip" "$D/SHA256SUMS.txt"
