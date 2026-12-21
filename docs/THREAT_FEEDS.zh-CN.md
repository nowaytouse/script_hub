# 威胁情报源与 Surge 通知

[English](THREAT_FEEDS.md) · [简体中文](THREAT_FEEDS.zh-CN.md)

威胁规则默认静默拦截。命中表示目标地址在清单中，不代表设备已经感染。各个来源的用途不同：

| 来源 | Script Hub 的使用范围 |
| --- | --- |
| [Spamhaus DROP](https://www.spamhaus.org/blocklists/do-not-route-or-peer/) | [独立的 IPv4 和 IPv6 目标网段表](../rulesets/ThreatIntel/Spamhaus_DROP_ip.list)，不包含 Spamhaus 邮件黑名单或 ASN-DROP。排查误报时可查看文件中记录的日期。 |
| HaGeZi TIF Medium | 域名威胁规则见 [PROMAX 已发布的分片](../rulesets/AdBlock/README.md)。另外的 Multi ULTIMATE 分片也收录广告和追踪域名，不适合用作只针对威胁的通知来源。 |
| DurableNapkin / HaGeZi TIF Full / Phishing Database | 反诈骗清单通过校验后，可精确拦截支持平台上的租户。后两份清单要求注册域名同时匹配品牌和诱饵词。只允许精确主机覆盖关键词豁免，明确保护优先。每次更新重新审核。 |
| [Feodo Tracker](https://feodotracker.abuse.ch/blocklist/) | 未直接接入：短名单中的控制服务器地址变化较快，本订阅的刷新频率跟不上。改用 30 天名单或历史全集，可能误拦已重新分配的 IP。 |
| [URLhaus](https://urlhaus.abuse.ch/api/) 和 [ThreatFox](https://threatfox.abuse.ch/api/) | 仅离线导入供个人使用的精确域名。不公开镜像，不需要向本工具提供密钥，不查询目标。 |

更新器通常每个 UTC 自然日从官方读取一次两份 DROP 数据。两份文件的元数据均通过校验后，才会排除受保护网段、发布完整快照；上游撤下的网段也随之移除。刷新失败会报错，保留上次发布版。文件上的日期是上游变更时间；最近一次更新是否成功，可查[运行记录](https://github.com/nowaytouse/script_hub/actions/workflows/update_rulesets.yml)。

只刷新此清单：`cargo run --locked --bin promax -- --root . --refresh-drop`。数据保留原署名和变更日期，遵循 [Spamhaus DROP 原条款](https://www.spamhaus.org/blocklists/drop-fair-use-policy/)，不因转换而改用仓库的 GPL 许可。

## 自用离线导入

依照[上游条款](https://abuse.ch/terms-of-use/)，自行取得 URLhaus 官方 **hosts 文件**，或 ThreatFox **`get_iocs` 近期 JSON 响应**，在仓库根目录运行：

```sh
cargo run --locked --bin promax -- --root . --private-feed urlhaus-hosts /path/to/hosts.txt /personal/urlhaus.list
cargo run --locked --bin promax -- --root . --private-feed threatfox-recent /path/to/recent.json /personal/threatfox.list
```

输出选在 Git 仓库外、已有的个人目录中，必须是**新文件**；Windows 请使用只有自己可访问的目录。生成后按本地 RULE-SET 引用，自行指定策略。URLhaus 文件更新时间不能超过 48 小时；ThreatFox 只取首次出现在近 7 天、置信度至少 90、且明确标为非受侵主机的 C2 域名。有些官方响应缺少该字段，此时可能没有可导出的规则。不会将 URL、端口、文件哈希扩大成整站或整机封锁。这是一次性导出，旧的本地清单须自行更新或移除。

## 在 Surge 中按需开启通知

如果你使用规则模式，并自行管理配置，将下面一行放入现有的 `[Rule]`，置于**可能先命中的规则和 `FINAL` 之前**。如果已有这份清单的拦截规则，只需在原规则末尾加上两个 `notification-` 参数，不要再添加一条相同规则。

```ini
RULE-SET,https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/ThreatIntel/Spamhaus_DROP_ip.list,REJECT,no-resolve,pre-matching,update-interval=86400,notification-text=Threat feed match,notification-interval=3600
```

Surge 仍会拒绝匹配的目标；**整条规则每小时最多通知一次**，不是每个 IP 各通知一次。`update-interval=86400` 是客户端每天刷新清单的间隔，与通知频率无关。`no-resolve` 不主动触发 DNS 查询，因此尚未解析的域名可能跳过这条 IP 规则。无需抓包、脚本或 MITM；如需显示通知，请允许 Surge 发送系统通知。恢复静默时，只删除两个通知参数，保留原拦截规则。[规则参数](https://manual.nssurge.com/rules/overview.html) · [外部规则集](https://manual.nssurge.com/rules/ruleset.html)

示例加上 `pre-matching`，让通知规则先于 PROMAX 的普通 DROP 规则匹配。若只使用独立清单且希望遵守原有规则顺序，可以省略它。其他预匹配规则或 [IP Rewrite](https://manual.nssurge.com/features/ip-rewrite.html) 仍可能先行拦截，不必为了弹窗关闭已有防护。

可以用临时配置和只含文档保留地址的本地规则集运行 `surge-cli --check /path/to/test.conf`。通过仅证明该配置可解析，不证明系统已显示通知，也不证明它能在实际配置里最先命中；未知规则参数甚至可能被静默忽略。此示例不代表 Shadowrocket 或其他客户端支持相同的通知参数。
