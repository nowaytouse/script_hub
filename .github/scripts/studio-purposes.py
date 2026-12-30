"""Review-only refresh, from the repository root with three files and a reference directory.
Usage: python3 .github/scripts/studio-purposes.py Ads Tracking blockHTTPDNS.module refs

Use rulesets/Studio/purpose-references.sha256 for filenames and integrity.
Malware and Scam come from the ShadowWhisperer revision below. The ag8 and
ag10 files are AdguardTeam/AdguardFilters at 7466521a8f1360c00cd0d2b98819317be009a783,
SpywareFilter/sections/tracking_servers{,_firstparty}.txt. Remaining files
are hagezi/dns-blocklists at 9ea76b5dbb69c14567c75b78fca1119225977b66,
adblock/<name>.txt. See rulesets/Sources/licenses/README.md.


Use Lists/Ads and Lists/Tracking from ShadowWhisperer/BlockLists at
6ba8d9bedf45172f3e39e43eb9dcd1a21606258c and Surge/module/blockHTTPDNS.module
from fmz200/wool_scripts at d9154b4564681bb5de175adf5b9b87dcb18362fe.
Run normal Studio generation afterwards. Rolling updates use the reviewed
intersection only and cannot add reject targets via these files.
"""
import hashlib
import json
from pathlib import Path
import re
import sys

ROOT = Path("rulesets/Studio")
OUT = ROOT / "Purpose"
# Only reviewed public references. No DNS queries or new reject targets.
HASHES = [
    "a6100887cbcfdb8da0c27ba60ad090569dda59b053315c54c920e2d7821d0eb3",
    "9734c91fec12e30f9be23916b0f1ae0217532b3927a55e4a54b463c227c5da61",
    "f33c37480904c800598dc734f1849275a36d20027fbbcef531bee420423931f3",
]


# Append-only order, first three options preserve P2. One inherited bit per old owner.
LAYOUT = [
    ["Delivery", "投放与推送补充", "隐私与补充清单中的广告、横幅、组件和推送。", [9, 10, 3]],
    ["Measurement", "统计与诊断补充", "通用广告与补充清单中的测量、位置和诊断。可能影响故障上报。", [9, 10, 1]],
    ["HTTPDNS", "应用内 HTTPDNS", "已核对的解析端点和路径。通用路径与共享父域仍可能匹配，不改系统 DNS。", [5, 9, 10, 1]],
    ["Threat", "威胁情报交集", "广告等清单中也被安全源收录的条目。含诈骗、恶意软件、垃圾信息和部分弹窗。", [1, 3, 5, 9, 10]],
    ["Popup", "弹窗广告", "弹出窗口与跳转广告。与威胁情报重叠的部分由情报交集控制。", [1, 3, 5, 10]],
    ["Device", "设备与应用追踪", "厂商设备和应用内置追踪服务。可能影响个性化推荐。", [1, 3, 9, 10]],
    ["Analytics", "网站统计服务", "AdGuard 核对的第一方和第三方跟踪服务器。", [1, 3, 10]],
    ["GamePeer", "游戏更新分发", "腾讯游戏的两个 P2P 更新域，可能影响补丁下载。", [2]],
    ["Stun", "视频联机探测", "斗鱼与芒果 TV 的指定 STUN 域，可能影响连麦。", [2]],
]


def read(path, digest):
    data = Path(path).read_bytes()
    if hashlib.sha256(data).hexdigest() != digest:
        raise ValueError(f"Review changed source before refreshing {path}")
    return data.decode().splitlines()


def rows(path):
    return [s for s in path.read_text().splitlines() if s and not s.startswith("#")]


def refine(directory, masks, counts):
    # Exact host equality only. No substring, descendant or wildcard inference.
    # The original Studio matcher, including its kind, is the unit of ownership.
    evidence = {}
    for line in (ROOT / "purpose-references.sha256").read_text().splitlines():
        digest, name = line.split()
        source = read(directory / name, digest)
        category = ("Device" if name.startswith("native.") else
                    "Analytics" if name.startswith("ag") else
                    "Popup" if name == "popupads" else "Threat")
        syntax = r"([a-z0-9.-]+)" if name in ("Malware", "Scam") else r"\|\|([a-z0-9.-]+)\^"
        for text in source:
            if m := re.fullmatch(syntax, text.strip()):
                evidence.setdefault(m[1], set()).add(category)

    assigned = set.union(*masks.values())
    for category in ("Threat", "Popup", "Device", "Analytics"):
        masks[category] = set()
    for shard, tally in counts.items():
        if shard.endswith("other_extra"):
            continue
        folder = Path("rulesets/AdBlock") if shard.startswith(("Security", "Privacy")) else ROOT
        for row in rows(folder / f"AdBlock_{shard}.list"):
            if row in assigned or not re.fullmatch(r"DOMAIN(-SUFFIX)?,[a-z0-9.-]+", row):
                continue
            tags = evidence.get(row.split(",")[1], set())
            # Preserve security visibility when a popup also appears in TIF.
            # Other ambiguous matches stay under their original owner.
            if "Threat" in tags:
                key = "Threat"
            elif len(tags) == 1:
                key = next(iter(tags))
            else:
                continue
            masks[key].add(row)
            tally[key] = tally.get(key, 0) + 1
            tally["Other"] -= 1

    peer = set(rows(ROOT / "peer-sources.txt"))
    for kind, names in [
        ("GamePeer", {"p2pupdate.gamedl.qq.com", "p2pupgrade.gamedl.qq.com"}),
        ("Stun", {"stun.douyucdn.cn", "stun1.douyucdn.cn", "stun.hitv.com"}),
    ]:
        # Only reviewed Anti-AD peer identities with current positive leaves.
        masks[kind] = set()
        for row in rows(Path("modules/surge/studio/github/PROMAX-pcdn.sgmodule")):
            fields = row.split(",")
            if fields[0] in ("DOMAIN", "DOMAIN-SUFFIX") and fields[1] in peer & names:
                masks[kind].add(",".join(fields[:2]))
    counts["PeerLeaves"] = {k: len(masks[k]) for k in ("GamePeer", "Stun")}



def generate(args):
    ads, metrics, dns = [read(p, h) for p, h in zip(args[:3], HASHES, strict=True)]
    ads, metrics = set(ads), set(metrics)
    # Other entries in the resolver feed include shared endpoints. Move
    # only the reviewed DNS suffix rules, never a parent covering siblings.
    resolvers = {"apidns.kwd.inkuai.com", "hdns.ksyun.com", "doh.iqiyi.com",
                 "httpdns1.cc.cdnhwc5.com"}
    assert all(any(row.startswith(f"DOMAIN,{h},") for row in dns) for h in resolvers)
    counts = {}
    masks = {"Delivery": set(), "Measurement": set(), "HTTPDNS": set()}
    for category in ["AntiAD", "ThreatIntel_Ultimate_01", "ThreatIntel_Ultimate_02"]:
        entries = rows(ROOT / f"AdBlock_{category}.list")
        tally = dict(Delivery=0, Measurement=0, Other=0)
        for entry in entries:
            kind, host = entry.split(",")
            assert kind == "DOMAIN-SUFFIX"
            # Keep ambiguous entries with their previous owner.
            if host in resolvers:
                masks["HTTPDNS"].add(entry)
                tally["HTTPDNS"] = tally.get("HTTPDNS", 0) + 1
                continue
            if (host in ads) == (host in metrics):
                tally["Other"] += 1
                continue
            purpose = "Delivery" if host in ads else "Measurement"
            masks[purpose].add(entry)
            tally[purpose] += 1
        counts[category] = tally
    # A second category source must disagree with the current owner.
    # Never project keywords, option-bearing rows, exceptions or paths.
    for category, width, wanted, other, purpose in [
        ("Advertising", 4, metrics, ads, "Measurement"),
        ("Privacy", 2, ads, metrics, "Delivery"),
    ]:
        folder = ROOT if category == "Advertising" else Path("rulesets/AdBlock")
        for i in range(1, width + 1):
            shard = f"{category}_{i:02d}"
            entries = rows(folder / f"AdBlock_{shard}.list")
            moved = set()
            for entry in entries:
                fields = entry.split(",")
                if len(fields) != 2 or fields[0] not in ("DOMAIN", "DOMAIN-SUFFIX"):
                    continue
                if fields[1] in wanted and fields[1] not in other:
                    moved.add(entry)
            masks[purpose].update(moved)
            counts[shard] = {purpose: len(moved), "Other": len(entries)-len(moved)}

    # Match reviewed URL patterns themselves, never their underlying IPs.
    ref = {",".join(line.split(",")[:2]) for line in dns if line.startswith("DOMAIN")}
    ref.update(rows(Path("rulesets/AdBlock/HTTPDNS_Hijack.list")))
    urls = {line.split('"')[1] for line in dns if line.startswith('URL-REGEX,"')}
    security = set(rows(Path("rulesets/AdBlock/AdBlock_Security.list")))
    extra = rows(Path("rulesets/AdBlock/AdBlock_Security_other_extra.list"))
    masks["HTTPDNS"].update(row for row in extra if row.removeprefix("URL-REGEX,") in urls)
    masks["HTTPDNS"].update(security & ref)
    # Explicit DROP and moved inline decisions were reviewed in the published
    # Security module. Require an exact match, including the original kind.
    reviewed = set(rows(ROOT / "reviewed-resolvers.txt"))
    for line in rows(Path("modules/surge/studio/github/PROMAX-security.sgmodule")):
        if line.startswith(("DOMAIN,", "DOMAIN-SUFFIX,")):
            key = ",".join(line.split(",")[:2])
            if key in reviewed:
                masks["HTTPDNS"].add(key)
    counts["Security"] = {"HTTPDNS": len(masks["HTTPDNS"])-len(resolvers),
                          "Other": len((security | set(extra)) - masks["HTTPDNS"])}
    # The anchored Huya variant is a subset of the reviewed Security path.
    extra_ads = rows(ROOT / "AdBlock_Advertising_other_extra.list")
    anchored = {row for row in extra_ads if row.endswith("$,extended-matching")
                and row.removesuffix("$,extended-matching") in masks["HTTPDNS"]}
    assert len(anchored) == 1
    masks["HTTPDNS"].update(anchored)
    counts["Advertising_other_extra"] = {"HTTPDNS": len(anchored),
                                         "Other": len(extra_ads) - len(anchored)}
    refine(Path(args[3]), masks, counts)
    # Disallow competing exact/suffix owners including ancestor collisions.
    domains, suffixes = {}, {}
    for key, entries in masks.items():
        for entry in entries:
            if entry.startswith("DOMAIN"):
                host = entry.split(",")[1]
                assert domains.setdefault(host, key) == key
                if entry.startswith("DOMAIN-SUFFIX,"):
                    suffixes[host] = key
    for host, key in domains.items():
        labels = host.split(".")
        for i in range(1, len(labels)):
            parent = ".".join(labels[i:])
            assert suffixes.get(parent, key) == key, (host,parent)
    OUT.mkdir(exist_ok=True)
    for key, entries in masks.items():
        assert entries
        (OUT / (key + ".list")).write_text(
            f"# Studio v2 selector only: {key}\n# Total Rules: {len(entries)}\n"
            + "\n".join(sorted(entries)) + "\n")
    options = [[key.lower(), title, f"{len(masks[key]):,} 条 · {desc}", parents, key]
               for key, title, desc, parents in LAYOUT]
    page = Path("modules/source/scripts/promax-studio.js")
    generated = ",\n".join("  " + json.dumps(o, ensure_ascii=False) for o in options)
    script, n = re.subn(r"const purposes = \[.*?\n\];",
                        lambda _: "const purposes = [\n" + generated + "\n];",
                        page.read_text(), flags=re.S)
    assert n == 1
    page.write_text(script)
    (OUT / "catalog.json").write_text(json.dumps(
        {"version": 3, "options": options, "owners": counts}, indent=2) + "\n")


if __name__ == "__main__":
    generate(sys.argv[1:])
