#!/usr/bin/env bash
# Downloads the open-licensed fonts the strikes are baked from, each with its license, into fonts/src.
set -euo pipefail
cd "$(dirname "$0")/.."

# The commit of github.com/google/fonts the files are taken at, so that every computer bakes the same outlines.
base=https://raw.githubusercontent.com/google/fonts/99c71a05dd6b9e1224bd42d3ecef52ad91f72f65/ofl
mkdir -p fonts/src

fetch() {
    curl --fail --silent --show-error --location --output "fonts/src/$2" "$base/$1"
}

fetch 'literata/Literata%5Bopsz%2Cwght%5D.ttf' literata.ttf
fetch 'literata/Literata-Italic%5Bopsz%2Cwght%5D.ttf' literata-italic.ttf
fetch literata/OFL.txt literata.OFL.txt
fetch 'newsreader/Newsreader%5Bopsz%2Cwght%5D.ttf' newsreader.ttf
fetch 'newsreader/Newsreader-Italic%5Bopsz%2Cwght%5D.ttf' newsreader-italic.ttf
fetch newsreader/OFL.txt newsreader.OFL.txt
fetch 'playfairdisplay/PlayfairDisplay%5Bwght%5D.ttf' playfair.ttf
fetch playfairdisplay/OFL.txt playfair.OFL.txt
fetch unifrakturcook/UnifrakturCook-Bold.ttf fraktur.ttf
fetch unifrakturcook/OFL.txt fraktur.OFL.txt
fetch ibmplexmono/IBMPlexMono-Regular.ttf plexmono.ttf
fetch ibmplexmono/IBMPlexMono-Italic.ttf plexmono-italic.ttf
fetch ibmplexmono/IBMPlexMono-Bold.ttf plexmono-bold.ttf
fetch ibmplexmono/OFL.txt plexmono.OFL.txt
fetch jersey10/Jersey10-Regular.ttf jersey10.ttf
fetch jersey10/OFL.txt jersey10.OFL.txt
fetch 'inter/Inter%5Bopsz%2Cwght%5D.ttf' inter.ttf
fetch 'inter/Inter-Italic%5Bopsz%2Cwght%5D.ttf' inter-italic.ttf
fetch inter/OFL.txt inter.OFL.txt
fetch 'jost/Jost%5Bwght%5D.ttf' jost.ttf
fetch 'jost/Jost-Italic%5Bwght%5D.ttf' jost-italic.ttf
fetch jost/OFL.txt jost.OFL.txt
fetch limelight/Limelight-Regular.ttf limelight.ttf
fetch limelight/OFL.txt limelight.OFL.txt
fetch balsamiqsans/BalsamiqSans-Regular.ttf balsamiq.ttf
fetch balsamiqsans/BalsamiqSans-Italic.ttf balsamiq-italic.ttf
fetch balsamiqsans/BalsamiqSans-Bold.ttf balsamiq-bold.ttf
fetch balsamiqsans/OFL.txt balsamiq.OFL.txt
fetch bangers/Bangers-Regular.ttf bangers.ttf
fetch bangers/OFL.txt bangers.OFL.txt
fetch stixtwomath/STIXTwoMath-Regular.ttf stixmath.ttf
fetch stixtwomath/OFL.txt stixmath.OFL.txt

# Ark Pixel comes in the archives of a release of github.com/TakWolf/ark-pixel-font.
release=2026.11.10
archive=$(mktemp)
trap 'rm -f "$archive"' EXIT
fetch_pixel() {
    curl --fail --silent --show-error --location --output "$archive" \
        "https://github.com/TakWolf/ark-pixel-font/releases/download/$release/ark-pixel-font-$1-ttf-v$release.zip"
    unzip -p "$archive" "ark-pixel-$1-latin.ttf" > "fonts/src/$2"
    unzip -p "$archive" OFL.txt > fonts/src/arkpixel.OFL.txt
}

fetch_pixel 10px-proportional arkpixel10.ttf
fetch_pixel 12px-proportional arkpixel12.ttf
fetch_pixel 12px-monospaced arkpixel-mono12.ttf
