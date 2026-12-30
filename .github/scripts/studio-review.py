"""Run from root after the P3 review and generation.
python3 .github/scripts/studio-review.py refs easylist anti-AD [pending.tsv]
refs contains the flat ShadowWhisperer and HaGeZi files (see studio-purposes.py).
Use the four revisions below. No downloaded rule is an input to blocking.
"""
from collections import Counter, defaultdict
import hashlib
import json
from pathlib import Path
import re
import sys

root = Path("rulesets/Studio/Purpose")
refs, easy, anti = map(Path, sys.argv[1:4])
# Source paths, not domains, identify the evidence in review.tsv.
sources = {
    "Delivery": ["Ads", "easylist/easylist_adservers.txt"],
    "Measurement": ["Tracking"],
    "Analytics": ["easyprivacy/easyprivacy_trackingservers" + suffix + ".txt"
                  for suffix in ["", "_general", "_international"]],
    "Device": ["native." + name for name in ["amazon", "lgwebos", "roku", "winoffice"]],
    "Popup": ["popupads"],
    "Scam": ["fake", "Scam"],
    "Short": ["urlshortener", "UrlShortener"],
    "Betting": ["gambling", "Gambling"],
    "Dynamic": ["dyndns", "Dynamic"],
    "Encrypted": ["doh", "discretion/dns.txt"],
    "Number": ["discretion/anv.txt"],
}
titles = {
    "Scam": ["仿冒与诈骗", "假商店、订阅陷阱和虚假服务，可能包含误报。"],
    "Short": ["短链接", "可能影响消息和分享链接跳转。"],
    "Betting": ["博彩站点", "涉及博彩服务和相关页面。"],
    "Dynamic": ["动态域名服务", "可能影响自建服务和远程访问。"],
    "Encrypted": ["加密解析服务", "可能影响应用自选解析，不修改 DNS 配置。"],
    "Number": ["运营商号码认证", "关闭可减少对本机号码一键登录的影响。"],
}
hashes = root.parent / "review.sha256"
expected = {line.split()[1]: line.split()[0] for line in hashes.read_text().splitlines()
            if not line.startswith("#")}
tags = defaultdict(lambda: defaultdict(list))
for key, files in sources.items():
    for name in files:
        plain = name[0].isupper() or name.startswith("discretion/")
        file = (anti if name.startswith("discretion/") else easy if "/" in name else refs) / name
        data = file.read_bytes()
        assert hashlib.sha256(data).hexdigest() == expected[name], name
        for row in data.decode().splitlines():
            m = re.fullmatch(r"([a-z0-9.-]+)" if plain else r"\|\|([a-z0-9.-]+)\^", row.strip())
            if m and not re.fullmatch("[0-9.]+", m[1]):
                tags[m[1]][key].append(Path(name).stem)

owners = {1:"Advertising", 3:"Privacy", 5:"Security", 9:"AntiAD", 10:"ThreatIntel_Ultimate"}
keys = {1:"ads", 3:"privacy", 5:"security", 9:"anti", 10:"ultimate"}
catalog = json.loads((root / "catalog.json").read_text())
parents = catalog["options"][3][3]
assert parents == list(owners)
counts = {}
# Optional offline audit only. The published P4Pending files (or an untouched
# P3 provider for a zero-hit shard) already store the complete pending set.
ledger = Path(sys.argv[4]).open("x") if len(sys.argv)==5 else None
if ledger:
    ledger.write("provider\tmatcher\treason\tsources\n")
evidence = []
used = defaultdict(set)
for parent in ["Other", "Threat"]:
    for p in sorted(root.glob(parent + "_AdBlock_*.list")):
        index, = [i for i in owners if p.name.startswith(parent+"_AdBlock_"+owners[i])]
        bit = index if parent == "Other" else 21 + parents.index(index)
        tally = Counter()
        for row in p.read_text().splitlines()[2:]:
            match = re.fullmatch("DOMAIN(?:-SUFFIX)?,([a-z0-9.-]+)", row)
            hit = tags.get(match[1], {}) if match else {}
            # Only accept a single purpose. Aligned tracking evidence takes
            # the more specific server tag. Never project evidence upwards.
            if set(hit) == {"Measurement", "Analytics"}:
                hit = {"Analytics": hit["Analytics"]}
            if len(hit) != 1:
                reason = "Conflict" if hit else "Unknown"
                tally[reason] += 1
                if ledger:
                    detail = ",".join(sorted(f for values in hit.values() for f in values))
                    ledger.write(f"{p.name}\t{row}\t{reason}\t{detail}\n")
                continue
            key, = hit
            used[key].add(bit)
            evidence.append("\t".join([keys[index],parent,key,row,",".join(sorted(set(hit[key])))]))
            tally[key] += 1
        counts[p.name] = dict(sorted(tally.items()))
if ledger:
    ledger.close()
assert len(evidence) == len(set(line.split("\t")[3] for line in evidence))
(root/"review.tsv").write_text("# owner\tP3\tid\tmatcher\tevidence\n"+"\n".join(sorted(evidence))+"\n")
layout = []
for key in sources:
    if not used[key]:
        continue
    n = sum(t.get(key,0) for t in counts.values())
    layout.append([key,sorted(used[key]),n,*titles.get(key,[])])
# Append a new version for new owners. Never silently reorder saved bits.
previous = root / "review.json"
if previous.exists():
    prior = json.loads(previous.read_text())["layout"]
    if [r[:2] for r in prior] != [r[:2] for r in layout]:
        raise ValueError("Review and version the P4 snapshot layout before changing bits")
(root/"review.json").write_text(json.dumps({"version":4,"layout":layout,"providers":counts},
                                          ensure_ascii=False,indent=2)+"\n")
page = Path("modules/source/scripts/promax-studio.js")
js = re.sub(r"^const slices = .*;$", "const slices = "+json.dumps(layout,ensure_ascii=False)+";",
            page.read_text(),flags=re.M)
page.write_text(js)
