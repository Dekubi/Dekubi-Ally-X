#!/usr/bin/env bash
# Owner runs: creates the v0.2.9 pre-release on Dekubi/Dekubi-Ally-X with the zip and SHA256SUMS.txt.
D="../dist/Dekubi-Larp-0.2.9"
gh release create v0.2.9 --repo Dekubi/Dekubi-Ally-X --target dekubi-larp/0.2.9 --prerelease \
  --title "Dekubi X 0.2.9" --notes-file docs/release-notes/0.2.9.md \
  "$D/Dekubi-Larp-0.2.9-portable.zip" "$D/SHA256SUMS.txt"
