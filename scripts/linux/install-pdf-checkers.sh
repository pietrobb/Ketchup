#!/usr/bin/env bash
# Installs what the permit WP-1.10 tests check sheet PDFs with, under $RUNNER_TEMP:
# veraPDF, the PDF/A validator, headless from its pinned release (launcher
# $RUNNER_TEMP/verapdf/verapdf), and pyHanko, which signs a copy as a KEP is added,
# from its pinned requirements in a venv (python $RUNNER_TEMP/pdfsign/bin/python).
set -euo pipefail

VERAPDF_SHA256=04415ef3f149526a3048b9889723e81320ddf013bd891bcc7f0f297f3eadcc23
root=$(cd "$(dirname "$0")/../.." && pwd)

python3 -m venv "$RUNNER_TEMP/pdfsign"
"$RUNNER_TEMP/pdfsign/bin/python" -m pip install --quiet --require-hashes -r "$root/tests/requirements-pdf-sign.txt"
curl --fail --silent --show-error --location --output "$RUNNER_TEMP/verapdf.zip" \
  https://software.verapdf.org/releases/1.30/verapdf-greenfield-1.30.4-installer.zip
echo "$VERAPDF_SHA256  $RUNNER_TEMP/verapdf.zip" | sha256sum --check --strict
unzip -q "$RUNNER_TEMP/verapdf.zip" -d "$RUNNER_TEMP/verapdf-installer"
printf 'INSTALL_PATH=%s\nverapdf_validation=true\npdf_features=false\ndocumentation=false\nsample_plugins=false\n' \
  "$RUNNER_TEMP/verapdf" > "$RUNNER_TEMP/verapdf.properties"
java -jar "$RUNNER_TEMP"/verapdf-installer/verapdf-greenfield-1.30.4/verapdf-izpack-installer-1.30.4.jar \
  -options "$RUNNER_TEMP/verapdf.properties"
