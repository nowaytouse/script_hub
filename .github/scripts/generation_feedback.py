"""Record public generation outcomes from Git, Actions step outcomes and updater events."""
import base64
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from datetime import datetime, timezone

ENV = os.environ
PRODUCTS = {
    "rulesets/Sources/dns/": "DNS sources and mappings",
    "rulesets/Sources/compiled/geoip/": "GeoIP inputs",
    "modules/surge/": "Surge modules",
    "modules/flclash-rs/": "FlClash modules",
    "modules/shadowrocket/": "Shadowrocket modules",
    "modules/source/": "Module sources and scripts",
    "rulesets/AdBlock/": "AdBlock",
    "rulesets/Studio/": "Studio rules",
    "rulesets/AdBlockHelper/": "Helper rules",
    "rulesets/ThreatIntel/": "Threat intelligence",
    "rulesets/GeoData/": "Geo databases",
    "rulesets/Mihomo/": "Mihomo providers",
    "rulesets/Manual/": "Manual routing",
    "rulesets/FlClash/": "FlClash overrides",
    "rulesets/Surge/": "Surge linked profiles",
    "rulesets/RULE-SET/": "Routing rules",
    "rulesets/SingBox/": "Sing-box",
    "rulesets/Sources/": "Ruleset sources",
    "dns/": "DNS",
}
SCOPES = {"tree": "Modules, rulesets and DNS", "geosite": "GeoSite release", "desktop": "Desktop packages"}
FROZEN_PATHS = [
    ":(exclude)modules/shadowrocket/**",
    ":(exclude)rulesets/SingBox/**",
    ":(exclude)rulesets/AdBlockHelper/SingBox/**",
    ":(exclude,glob)rulesets/Manual/*.json",
    ":(exclude,glob)rulesets/**/*.srs",
    ":(exclude)rulesets/Sources/compiled/geoip/**",
]


def git(*args):
    return subprocess.check_output(["git", *args])


def summarize_paths(paths):
    counts = dict.fromkeys([*PRODUCTS.values(), "Other generated files"], 0)
    for path in paths:
        group = next((name for prefix, name in PRODUCTS.items() if path.startswith(prefix)), "Other generated files")
        counts[group] += 1
    return counts


def summary(message):
    print(message, flush=True)
    with open(ENV["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as file:
        print(message, file=file)


def record(title, details, generated_tree=None):
    # A status record uses the latest remote tree. Generated content can follow
    # status-only commits, but never a different source tree.
    base = git("rev-parse", "HEAD^{tree}").strip().decode()
    date = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
    subject = f"chore(generation): {date} | {title}"
    run = f"{ENV['GITHUB_SERVER_URL']}/{ENV['GITHUB_REPOSITORY']}/actions/runs/{ENV['GITHUB_RUN_ID']}/attempts/{ENV['GITHUB_RUN_ATTEMPT']}"
    body = f"{details}\n\nTested revision: {ENV['GITHUB_SHA']}\nActions: {run}"
    push_env = dict(ENV)
    if token := ENV.get("GH_TOKEN"):
        header = base64.b64encode(f"x-access-token:{token}".encode()).decode()
        push_env.update(GIT_CONFIG_COUNT="1", GIT_CONFIG_KEY_0="http.https://github.com/.extraheader",
                        GIT_CONFIG_VALUE_0=f"AUTHORIZATION: basic {header}")
    previous = None
    for attempt in range(3):
        git("fetch", "--quiet", "origin", "refs/heads/master")
        parent = git("rev-parse", "FETCH_HEAD").strip().decode()
        tree = git("rev-parse", "FETCH_HEAD^{tree}").strip().decode()
        if previous and subprocess.run(["git", "merge-base", "--is-ancestor", previous, parent]).returncode == 0:
            return
        if generated_tree and tree != base:
            raise SystemExit("master content changed during generation; refusing stale publication")
        commit = git("-c", "user.name=github-actions[bot]", "-c",
                     "user.email=41898282+github-actions[bot]@users.noreply.github.com",
                     "commit-tree", generated_tree or tree, "-p", parent, "-m", subject, "-m", body).strip().decode()
        push = subprocess.run(["git", "push", "origin", f"{commit}:refs/heads/master"], env=push_env, check=False)
        if push.returncode == 0:
            return
        previous = commit
        remote = git("ls-remote", "--exit-code", "origin", "refs/heads/master").split()[0].decode()
        if remote == commit:
            return
        if remote == parent or attempt == 2:
            raise SystemExit("generation record push failed")


def tree_report():
    roots = ["modules", "rulesets"]
    if Path("dns").exists() or git("ls-files", "--", "dns"):
        roots.append("dns")
    if git("diff", "--cached", "--name-only", "-z"):
        raise SystemExit("unexpected staged files before generation publication")
    git("add", "-A", "--", *roots, *FROZEN_PATHS)
    paths = git("diff", "--cached", "--no-renames", "--name-only", "-z").decode("utf-8", "surrogateescape").split("\0")[:-1]
    counts = summarize_paths(paths)
    total = sum(counts.values())
    result = f"changed ({total} paths)" if total else "unchanged"
    warnings = int(ENV["REFRESH_WARNINGS"])
    if warnings:
        result += f" | partial upstream refresh ({warnings} warnings)"
    title = f"{SCOPES['tree']} | {result}"
    details = "\n".join(f"- {name}: {count}" for name, count in counts.items())
    promax = sum(path.startswith(("modules/surge/", "modules/shadowrocket/"))
                 and "promax" in Path(path).name.lower() for path in paths)
    details += f"\n\nPROMAX module paths changed (included above): {promax}"
    audit = Path("rulesets/AdBlock/audit.json")
    if audit.is_file():
        report = json.loads(audit.read_text(encoding="utf-8"))
        counts = [len(report[key]) for key in ("applied", "reviewed_blocked", "review_only")]
        removed = sum(report["redundant_by_category"].values())
        details += (f"\nPROMAX audit: {counts[0]} exceptions applied, {counts[1]} reviewed blocks, "
                    f"{counts[2]} pending reviews, {removed} redundant rules removed")
    publish = ENV["GITHUB_REF"] == "refs/heads/master"
    if not publish:
        title += " | validation only"
    checked_at = datetime.now(timezone.utc).strftime("%Y-%m-%d %H:%M UTC")
    summary(f"### {title}\n\nChecked {checked_at} at `{ENV['GITHUB_SHA']}`.\n\nChanged paths by output family\n\n{details}")
    if publish:
        # A no-change report describes the tested revision; it has no tree to publish.
        record(title, details, git("write-tree").decode().strip() if total else None)
        summary("Validated changes published." if total else "Check recorded. No generated files republished.")


def stages():
    steps = json.loads(ENV["STEP_RESULTS"])
    scope = SCOPES[ENV["SCOPE"]]
    rows = []
    failed = ""
    for name, step in steps.items():
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", name):
            continue
        outcome = step["outcome"]
        if outcome not in {"success", "failure", "skipped", "cancelled"}:
            continue
        rows.append(f"| {name} | {outcome} |")
        if not failed and outcome in {"failure", "cancelled"}:
            failed = name
    if failed == "update":
        log = Path(ENV["RUNNER_TEMP"]) / "ruleset-update.log"
        phase = ""
        if log.is_file():
            with log.open(encoding="utf-8", errors="replace") as file:
                for line in file:
                    if line.startswith("@@script-hub-event:"):
                        try:
                            candidate = json.loads(line.split(":", 1)[1])["stage"]
                        except (ValueError, KeyError, TypeError):
                            continue
                        if isinstance(candidate, str) and re.fullmatch("[a-z_]{1,32}", candidate):
                            phase = candidate
        if phase:
            failed += "/" + phase
    with open(ENV["GITHUB_OUTPUT"], "a", encoding="utf-8") as file:
        print("phase=" + failed, file=file)
    heading = f"### {scope} · {ENV['RUNNER_OS']}"
    if failed:
        heading += f" · {failed}"
    summary(heading + "\n\n| Stage | Outcome |\n| --- | --- |\n" + "\n".join(rows))


def receipt():
    scope, outcome = SCOPES[ENV["SCOPE"]], ENV["RESULT"]
    if outcome not in {"changed", "unchanged", "published", "failure", "cancelled", "skipped", "abandoned"}:
        raise SystemExit("invalid generation result")
    phase = ENV.get("PHASE", "")
    if phase and not re.fullmatch(r"[a-zA-Z0-9_/-]{1,90}", phase):
        raise SystemExit("invalid generation phase")
    title = f"{scope} | {outcome}" + (f" | {phase}" if phase else "")
    record(title, "Generation status only. See the run for per-stage outcomes.")
    summary(f"### {title}")


if __name__ == "__main__":
    {"tree": tree_report, "stages": stages, "receipt": receipt}[sys.argv[1]]()
