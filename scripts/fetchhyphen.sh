#!/usr/bin/env bash
# Downloads the TeX hyphenation patterns for American English, with the file that holds their license, into hyphen/.
set -euo pipefail
cd "$(dirname "$0")/.."

# The commit of github.com/hyphenation/tex-hyphen the files are taken at.
base=https://raw.githubusercontent.com/hyphenation/tex-hyphen/5684c0f51c0b81133db2efbe60a408b4155a3ff5/hyph-utf8/tex/generic/hyph-utf8/patterns
mkdir -p hyphen

for file in txt/hyph-en-us.pat.txt txt/hyph-en-us.hyp.txt tex/hyph-en-us.tex; do
    curl --fail --silent --show-error --location --output "hyphen/$(basename "$file")" "$base/$file"
done
