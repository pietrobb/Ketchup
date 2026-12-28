"""The macOS jobs run nightly and by hand only (owner 2026-12-28), and "CI passed" lets
nothing else be skipped."""

import json
import os
import shutil
import subprocess
import textwrap
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
WORKFLOW = (ROOT / ".github" / "workflows" / "ci.yml").read_text(encoding="utf-8")
NIGHTLY = "github.event_name == 'schedule' || github.event_name == 'workflow_dispatch'"


def job(name):
    return WORKFLOW.split(f"\n  {name}:\n", 1)[1].split("\n\n  ", 1)[0]


def test_the_macos_jobs_run_nightly_and_by_hand_only():
    assert f"\n    if: {NIGHTLY}\n" in job("macos-app")
    assert f"- os: ${{{{ ({NIGHTLY}) && 'none' || 'macos-latest' }}}}\n" in job("rust-without-occt")


@pytest.mark.skipif(os.name == "nt" or not shutil.which("jq"), reason="the step runs in bash with jq")
@pytest.mark.parametrize(
    ("results", "nightly", "passes"),
    [
        ({"checks": "success", "macos-app": "success"}, True, True),
        ({"checks": "success", "macos-app": "skipped"}, False, True),
        ({"checks": "success", "macos-app": "skipped"}, True, False),
        ({"checks": "success", "macos-app": "failure"}, False, False),
        ({"checks": "success", "macos-app": "cancelled"}, True, False),
        ({"checks": "skipped", "macos-app": "skipped"}, False, False),
        ({"checks": "failure", "macos-app": "skipped"}, False, False),
    ],
)
def test_ci_passes_only_when_every_job_but_a_daytime_macos_app_passed(results, nightly, passes):
    script = textwrap.dedent(job("rust-required").split("        run: |\n", 1)[1])
    needs = json.dumps({name: {"result": result, "outputs": {}} for name, result in results.items()})
    done = subprocess.run(
        ["bash", "-e", "-c", script],
        env=dict(os.environ, NEEDS=needs, NIGHTLY=str(nightly).lower()),
        capture_output=True,
        text=True,
    )
    assert (done.returncode == 0) == passes, done.stdout + done.stderr
