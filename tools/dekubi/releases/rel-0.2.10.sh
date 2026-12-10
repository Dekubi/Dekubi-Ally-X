#!/usr/bin/env bash
# Owner runs: creates the v0.2.10 pre-release on Dekubi/Dekubi-Ally-X with the zip and SHA256SUMS.txt.
D="../dist/Dekubi-Larp-0.2.10"
gh release create v0.2.10 --repo Dekubi/Dekubi-Ally-X --target dekubi-larp/0.2.10 --prerelease \
  --title "Dekubi X 0.2.10" --notes-file docs/release-notes/0.2.10.md \
  "$D/Dekubi-Larp-0.2.10-portable.zip" "$D/SHA256SUMS.txt"
