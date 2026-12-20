#!/usr/bin/env python3
"""Turns the line coverage of the Mac app's unit tests into SonarCloud's generic coverage XML.

Reads macos-app/build/sonar/Tests.xcresult (xcodebuild test -enableCodeCoverage YES -resultBundlePath ...) and
writes macos-app/build/sonar/coverage.xml, with the paths of the app's files relative to macos-app/. Fixed paths,
no arguments: nothing from outside picks what is read, run or written.
"""

import json
import os
import subprocess
import sys
from xml.sax.saxutils import quoteattr

APP = os.path.realpath(os.path.join(os.path.dirname(__file__), ".."))
RESULT = os.path.join(APP, "build", "sonar", "Tests.xcresult")
OUT = os.path.join(APP, "build", "sonar", "coverage.xml")


def main() -> None:
    report = subprocess.run(
        ["xcrun", "xccov", "view", "--archive", "--json", RESULT],
        check=True,
        capture_output=True,
    ).stdout
    base = APP + os.sep
    files = 0
    with open(OUT, "w", encoding="utf-8") as xml:
        xml.write('<coverage version="1">\n')
        for path, lines in sorted(json.loads(report).items()):
            real = os.path.realpath(path)
            # Only the app's own sources (sonar.sources), not the generated client or the test bundle.
            if not real.startswith(base + "Dedupd" + os.sep):
                continue
            files += 1
            xml.write(f"  <file path={quoteattr(real[len(base):])}>\n")
            for line in lines:
                if line.get("isExecutable"):
                    covered = "true" if line.get("executionCount", 0) > 0 else "false"
                    xml.write(f'    <lineToCover lineNumber="{line["line"]}" covered="{covered}"/>\n')
            xml.write("  </file>\n")
        xml.write("</coverage>\n")
    if files == 0:
        sys.exit(f"no coverage for any file under {base}Dedupd")
    print(f"coverage of {files} files written to {OUT}")


if __name__ == "__main__":
    main()
