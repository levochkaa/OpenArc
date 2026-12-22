#!/bin/sh
# Stands in for chrome-engine/chrome, which `openarc` starts (apply_extra.sh): Zypak has to start the engine itself,
# since it keeps out of the programs its own program runs.
exec zypak-wrapper /app/extra/openarc/chrome-engine/chrome.bin "$@"
