# FlClash RS 专用模块

请替换已有的 Surge 链接。专用模块会移除排除项和跨模块可能覆盖排除项的主机模式，部分宽泛的 HTTPS 重写将不再生效。

Surge 的 Helper 用 %INSERT% 优先排除系统、加密 DNS、游戏和[敏感服务](../crates/processor/src/promax/safety.rs)。Surge 只采用[首个匹配的主机名](https://manual.nssurge.com/profile/host-list.html)。其他模块插入或替换列表后，检查最终配置中的精确 `-主机名:0` 仍在通配符之前。PROMAX 另有独立的排除表。FlClash RS 导出时会跨模块过滤可能覆盖这些服务的主机模式。请同时检查其他订阅和手动加入的通配符，导出器无法移除外部配置中的匹配。路由到 DIRECT 或 Gaming_Play 不会关闭 HTTPS 解密。 [Concord hostname matching](https://github.com/concord-net/concord/blob/597a1daa411e65fbe7f4f1d2610ea8c276a20956/crates/mitm/src/hostlist.rs#L443-L471)

[English](FLCLASH_RS.md) · [简体中文](FLCLASH_RS.zh-CN.md)

## Helper DNS

两种模式都先为清单中的境内敏感服务端点指定 AliDNS、境外端点指定标准 Cloudflare，再应用范围较宽的规则。这些映射只控制本地解析。代理收到主机名后可以自行解析。安全拦截与手动分流仍生效。

Surge 修改 `DNSMode`。FlClash RS 只启用一份 Helper，选原来的 Unified 链接或 [Vendor](../modules/flclash-rs/head_expanse/github/🌟%20AdBlock%20Helper%20%28Vendor%29.sgmodule)。

- **Unified** 对清单内的境内域名使用 AliDNS。
- **Vendor** 对腾讯清单使用公共 DNSPod，其他境内清单使用 AliDNS。RS 的 `#DIRECT` 只指定解析器连接走直连。
- `DirectDoH` 已停用。Surge 的旧值 `18bit` 及无法识别的值均按 Unified 处理。RS 和 Mihomo 的旧 18bit 地址提供与 Unified 相同的策略，请改订 Unified 并只保留一份。微博、淘宝闪购和小米的七个精确主机继续使用 AliDNS。私有配置和其他 DNS 模块仍由用户自行管理。

可选的只读审计会用公开域名与外部过滤服务进行对照。本地可手动运行 `cargo run --locked --bin validate -- --dns-audit .`。定时审计仅在仓库变量 `HUB_DNS_AUDIT=true` 时运行，不改规则，也不启用解析器。

每天轮查一份 Potterli20 清单。追加 `--potter foreign` 可单独比对国外分流表，不发起 DNS 探测。可选 `pro`、`lite`、`youtube`、`allow`、`curated`、`domestic`、`foreign`。Pro 和 Lite 单次下载均超过 200 MB。同名只提示复查，不代表分流错误。AliDNS 只作对照，添加例外前应复现实际功能故障。

两种模式下，Apple、B 站 MCDN 与 `i0.hdslb.com`、`i1.hdslb.com`、`i2.hdslb.com` 使用 AliDNS。本地系统解析和引导映射优先。RS 按 [Concord DNS 语义](https://github.com/concord-net/concord/blob/597a1daa411e65fbe7f4f1d2610ea8c276a20956/crates/dns/src/trie.rs) 展开常用主机。`+.zone` 包含根域与任意深度子域，`.zone` 仅匹配子域。完整清单可改用一份 [Mihomo](../rulesets/AdBlockHelper/Mihomo) 片段，精确策略应排在宽泛 GeoSite 或规则集之前。小火箭和 sing-box 保持冻结。

## 导入

在 Script Hub 的**模块 → Surge + FlClash RS**选择 **FlClash RS** 复制专用 `.sgmodule` 链接，再从 FlClash RS 的 **MITM → 模块 → 添加**导入。启用前检查生效和忽略的条目，确认规则集已下载。需要 HTTPS 重写时，按客户端流程信任证书并审核脚本权限。

选中 **PROMAX-Studio** 时，**FlClash RS · PROMAX** 复制独立 RS 模块。批量复制也会包含该模块。Surge 的网页控制台和已选开关不会迁移。要按应用筛选，请改用[离线编辑器导出 RS 模块](../tools/studio-review/)。一次只启用一份，并检查外部规则集。旧地址含 `/flclash-rs/studio/` 时，请换用此链接。[FlClash RS PROMAX](https://raw.githubusercontent.com/nowaytouse/script_hub/master/modules/flclash-rs/head_expanse/github/%F0%9F%9A%AB%20Universal%20Ad-Blocking%20Rules%20Dependency%20Component%20PROMAX%20%28Kali-style%29.sgmodule)

配置分流时使用 [FlClash YAML 模板](TEMPLATES.zh-CN.md)。需要在配置分流中使用 217heidai 完整源时，加载[跨平台导出](COMPATIBILITY.zh-CN.md#217heidai-完整源)中的 Mihomo 规则提供器。

[FlClash RS 构建](https://github.com/chen08209/FlClash/actions/runs/44287831009) · [规则集导入测试](https://github.com/chen08209/FlClash/blob/e06994ed6e15c6e80f8691cc4f933d34d8d60819/test/common/mitm_module_test.dart#L466-L525)
