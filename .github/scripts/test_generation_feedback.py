"""Exercise production reporting against an isolated Git remote."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).with_name("generation_feedback.py").resolve()


class GenerationFeedbackTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.remote = self.root / "remote.git"
        self.repo = self.root / "work"
        self.git("init", "--bare", "-b", "master", self.remote, cwd=self.root)
        self.git("init", "-b", "master", self.repo, cwd=self.root)
        self.git("config", "user.name", "Fixture")
        self.git("config", "user.email", "fixture@example.test")
        self.git("remote", "add", "origin", self.remote)
        for name in ("modules/surge/base.sgmodule", "rulesets/RULE-SET/base.list"):
            path = self.repo / name
            path.parent.mkdir(parents=True)
            path.write_text("baseline\n")
        self.git("add", ".")
        self.git("commit", "-m", "baseline")
        self.git("push", "origin", "master")
        self.env = dict(os.environ, GITHUB_SHA=self.git("rev-parse", "HEAD"),
                        GITHUB_REF="refs/heads/master", GITHUB_REPOSITORY="example/project",
                        GITHUB_SERVER_URL="https://github.com", GITHUB_RUN_ID="12", GITHUB_RUN_ATTEMPT="2",
                        GITHUB_STEP_SUMMARY=str(self.root / "summary"), GITHUB_OUTPUT=str(self.root / "outputs"),
                        RUNNER_OS="Linux", RUNNER_TEMP=str(self.root), REFRESH_WARNINGS="0", GH_TOKEN="")

    def git(self, *args, cwd=None):
        return subprocess.check_output(["git", *args], cwd=cwd or self.repo, text=True,
                                       stderr=subprocess.PIPE).strip()

    def report(self, command, ok=True, **env):
        run = subprocess.run([sys.executable, SCRIPT, command], cwd=self.repo, env=self.env | env,
                             capture_output=True, text=True)
        self.assertEqual(run.returncode == 0, ok, run.stdout + run.stderr)
        return run

    def latest(self, fmt):
        return self.git("log", "-1", f"--format={fmt}", cwd=self.remote)

    def test_status_and_noop_can_precede_publication_but_new_content_blocks_it(self):
        base_tree = self.latest("%T")
        self.report("receipt", SCOPE="geosite", RESULT="unchanged")
        self.assertIn("GeoSite release | unchanged", self.latest("%s"))
        self.report("tree")
        self.assertIn("Modules, rulesets and DNS | unchanged", self.latest("%s"))
        self.assertEqual(base_tree, self.latest("%T"))
        self.report("receipt", SCOPE="desktop", RESULT="published")
        self.assertIn("Desktop packages | published", self.latest("%s"))
        (self.repo / "modules/surge/base.sgmodule").unlink()
        (self.repo / "rulesets/RULE-SET/base.list").write_text("new\n")
        self.report("tree", REFRESH_WARNINGS="2")
        body = self.latest("%B")
        for text in ("changed (2 paths)", "partial upstream refresh", "Surge modules: 1",
                     "Routing rules: 1", "Geo databases: 0", "/runs/12/attempts/2"):
            self.assertIn(text, body)
        self.git("reset", "--quiet", "HEAD", "--", ".")
        tip = self.latest("%H")
        failure = self.report("tree", ok=False)
        self.assertIn("refusing stale publication", failure.stderr)
        self.assertIn("changed (2 paths)", failure.stdout)
        self.assertNotIn("Validated changes published.", failure.stdout)
        self.assertEqual(tip, self.latest("%H"))
        tree = self.latest("%T")
        self.report("receipt", SCOPE="tree", RESULT="failure", PHASE="update/geo")
        self.assertEqual(tree, self.latest("%T"))
        self.assertIn("failure | update/geo", self.latest("%s"))

    def test_abandoned_runner_is_not_a_publication(self):
        tree = self.latest("%T")
        self.report("receipt", SCOPE="desktop", RESULT="abandoned")
        self.assertIn("Desktop packages | abandoned", self.latest("%s"))
        self.assertEqual(self.latest("%T"), tree)
        self.report("receipt", SCOPE="desktop", RESULT="unrecognized", ok=False)

    def test_frozen_outputs_are_excluded_but_shared_outputs_publish(self):
        frozen = ("modules/shadowrocket/a.module", "rulesets/SingBox/a.srs",
                  "rulesets/AdBlockHelper/SingBox/a.json", "rulesets/Manual/a.json",
                  "rulesets/AdBlock/a_Singbox.srs", "rulesets/Sources/compiled/geoip/GeoIP_CN.list")
        for name in frozen:
            path = self.repo / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text("original\n")
        self.git("add", ".")
        self.git("commit", "-m", "frozen baseline")
        self.git("push", "origin", "master")
        for name in frozen:
            (self.repo / name).write_text("changed\n")
        (self.repo / "rulesets/Manual/new.json").write_text("new\n")
        (self.repo / frozen[1]).unlink()
        (self.repo / "rulesets/RULE-SET/base.list").write_text("updated\n")
        self.report("tree")
        for name in frozen:
            self.assertEqual(self.git("show", f"master:{name}", cwd=self.remote), "original")
        self.assertEqual(self.git("show", "master:rulesets/RULE-SET/base.list", cwd=self.remote), "updated")
        self.assertNotIn("rulesets/Manual/new.json", self.git("ls-tree", "-r", "--name-only", "master", cwd=self.remote))

    def test_no_change_report_preserves_concurrently_published_content(self):
        other = self.root / "other"
        self.git("clone", self.remote, other, cwd=self.root)
        (other / "rulesets/RULE-SET/base.list").write_text("other run\n")
        self.git("-c", "user.name=Fixture", "-c", "user.email=fixture@example.test",
                 "commit", "-am", "other update", cwd=other)
        self.git("push", "origin", "master", cwd=other)
        tree = self.latest("%T")
        report = self.report("tree")
        self.assertIn("No generated files republished", report.stdout)
        self.assertEqual(tree, self.latest("%T"))
        self.assertIn(self.env["GITHUB_SHA"], self.latest("%B"))

    def test_audit_reports_counts_even_when_unchanged(self):
        path = self.repo / "rulesets/AdBlock/audit.json"
        path.parent.mkdir()
        path.write_text(json.dumps({"applied": [], "reviewed_blocked": {"example.test": {}},
                                    "review_only": {}, "redundant_by_category": {"Advertising": 23}}))
        self.git("add", ".")
        self.git("commit", "-m", "fixture")
        self.git("push", "origin", "master")
        self.report("tree")
        self.assertIn("1 reviewed blocks, 0 pending reviews, 23 redundant rules removed", self.latest("%B"))
        self.assertNotIn("example.test", self.latest("%B"))

    def test_validation_only_and_unrelated_staged_files(self):
        tip = self.latest("%H")
        self.report("tree", GITHUB_REF="refs/heads/test")
        self.assertIn("validation only", (self.root / "summary").read_text())
        path = self.repo / "outside.txt"
        path.write_text("fixture")
        self.git("add", "outside.txt")
        self.assertIn("unexpected staged", self.report("tree", ok=False).stderr)
        self.assertEqual(tip, self.latest("%H"))

    def test_failure_summary_includes_only_stage_and_outcome(self):
        steps = {"baseline": {"outcome": "success"}, "update": {"outcome": "failure",
                 "outputs": {"private": "fixture-only"}}, "publication": {"outcome": "skipped"}}
        log = self.root / "ruleset-update.log"
        log.write_text('@@script-hub-event:{"stage":"geo"}\n@@script-hub-event:not-json\n')
        self.report("stages", SCOPE="tree", STEP_RESULTS=json.dumps(steps))
        self.assertEqual((self.root / "outputs").read_text().strip(), "phase=update/geo")
        summary = (self.root / "summary").read_text()
        self.assertIn("| publication | skipped |", summary)
        self.assertNotIn("fixture-only", summary)


if __name__ == "__main__":
    unittest.main()
