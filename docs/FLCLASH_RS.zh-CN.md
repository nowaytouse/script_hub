# FlClash RS 专用模块

请替换已有的 Surge 链接。专用模块会移除排除项和跨模块可能覆盖排除项的主机模式，部分宽泛的 HTTPS 重写将不再生效。

Surge 的 Helper 用 %INSERT% 优先排除系统、加密 DNS 和游戏服务。PROMAX 另有独立的排除表。FlClash RS 导出时会跨模块过滤可能覆盖这些服务的主机模式。请同时检查其他订阅和手动加入的通配符，导出器无法移除外部配置中的匹配。路由到 DIRECT 或 Gaming_Play 不会关闭 HTTPS 解密。 [Concord hostname matching](https://github.com/concord-net/concord/blob/597a1daa411e65fbe7f4f1d2610ea8c276a20956/crates/mitm/src/hostlist.rs#L443-L471)

[English](FLCLASH_RS.md) · [简体中文](FLCLASH_RS.zh-CN.md)

## Helper DNS

Surge 修改 `DNSMode`。FlClash RS 只启用一份 Helper：原链接为 Unified，另有 [Vendor](../modules/flclash-rs/head_expanse/github/🌟%20AdBlock%20Helper%20%28Vendor%29.sgmodule) 和 [18bit](../modules/flclash-rs/head_expanse/github/🌟%20AdBlock%20Helper%20%2818bit%29.sgmodule)。

- **Unified**：清单内域名使用 `DirectDoH`，默认为 AdGuard。可填完整 HTTPS 地址。
- **Vendor**：阿里、腾讯和 360 使用各自解析器，其余清单内域名使用 `DirectDoH`。
- **18bit**：使用 18Bit，微博登录、淘宝闪购和小米的[指定主机](../crates/processor/src/pipeline/firewall_sync.rs)（`BIT18_COMPAT_HOSTS`）改用 AliDNS。Surge 在 Unified 或 Vendor 下将 `DirectDoH` 填为 `https://doh.18bit.cn/dns-query` 也会启用这些例外。FlClash RS 请选独立的 18bit 版 Helper。

每日的 Update Rulesets 摘要会列出待复核的解析冲突。本地可运行 `cargo run --locked --bin validate -- --dns-audit .`，审计不会自动修改白名单。

每天轮查一份 Potterli20 清单。追加 `--potter foreign` 可单独比对国外分流表，不发起 DNS 探测。可选 `pro`、`lite`、`youtube`、`allow`、`curated`、`domestic`、`foreign`。Pro 和 Lite 单次下载均超过 200 MB。同名只提示复查，不代表分流错误。AliDNS 只作对照，添加例外前应复现实际功能故障。

三种模式下，Apple、B 站 MCDN 和图片主机（`i0.hdslb.com`、`i1.hdslb.com`、`i2.hdslb.com`）使用 AliDNS。本地解析和引导优先，不对拦截结果再查询。RS 只展开常用主机，完整清单可改用一份 [Mihomo](../rulesets/AdBlockHelper/Mihomo) 片段，保留原默认 DNS。小火箭和 sing-box 仍为原来的双模式。

## 导入

在 Script Hub 的**模块 → Surge + FlClash RS**选择 **FlClash RS** 复制专用 `.sgmodule` 链接，再从 FlClash RS 的 **MITM → 模块 → 添加**导入。启用前检查生效和忽略的条目，确认规则集已下载。需要 HTTPS 重写时，按客户端流程信任证书并审核脚本权限。

FlClash RS 专用 PROMAX 模块小于 1 MB，其广告规则集单独加载。将原有 PROMAX 条目替换为专用链接，只启用一份 PROMAX。以后在 FlClash RS 中对模块执行**更新**即可刷新。[FlClash RS PROMAX](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/flclash-rs/head_expanse/github/%F0%9F%9A%AB%20Universal%20Ad-Blocking%20Rules%20Dependency%20Component%20PROMAX%20%28Kali-style%29.sgmodule)

配置分流时使用 [FlClash YAML 模板](TEMPLATES.zh-CN.md)。需要在配置分流中使用 217heidai 完整源时，加载[跨平台导出](COMPATIBILITY.zh-CN.md#217heidai-完整源)中的 Mihomo 规则提供器。

[FlClash RS 构建](https://github.com/chen08209/FlClash/actions/runs/44287831009) · [规则集导入测试](https://github.com/chen08209/FlClash/blob/e06994ed6e15c6e80f8691cc4f933d34d8d60819/test/common/mitm_module_test.dart#L466-L525)
