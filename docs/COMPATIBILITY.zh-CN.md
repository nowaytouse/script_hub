# 客户端兼容性

[English](COMPATIBILITY.md) · [简体中文](COMPATIBILITY.zh-CN.md)

预期使用目标是 Shadowrocket、最新版 Surge、支持 Surge 模块的 FlClash RS、使用独立规则提供器的 Mihomo 和最新版 sing-box。客户端版本、平台、设置和上游资源会影响实际加载效果。

`Sources/` 保存构建输入和上游参考，不是可直接使用的客户端配置。

| 目标 | 产物与边界 |
| --- | --- |
| Shadowrocket | 使用 Shadowrocket 专用模块和兼容规则列表。模块转换不保证上游脚本、重写或 MITM 行为逐项等价。 |
| Surge / FlClash RS | 分别使用对应客户端的专用链接。详见[模块与 DNS 指南](FLCLASH_RS.zh-CN.md)。 |
| Mihomo / FlClash 路由 | 生成的规则提供器位于 `rulesets/Mihomo/NAME.yaml` 或 `rulesets/AdBlock/Mihomo/NAME.yaml`；设置 `behavior: classical` 和 `format: yaml`。`_supported.yaml` 包含遗漏或适配，数量见文件头。应使用规则提供器，而非 Surge 或 Shadowrocket 模块。 |
| sing-box | 使用生成的 `.srs` 规则集，不要使用 Surge 或 Shadowrocket 模块。支持目标为最新版。带 `_supported` 的文件仅包含支持的子集，不是完整规则集的等价版本。 |

域名、IP 和 extra 分类分开发布。请在客户端选择合适策略，并注意规则顺序与 DNS 解析；IP 分类可能包含 ASN 规则，并非一定是纯 IP-CIDR 集合。子集可能遗漏重要匹配条件。路由规则和二进制规则集均不能复现模块的脚本、HTTP 重写、响应修改或 MITM 效果。

Mihomo 对 Surge `extended-matching` 的适配仅保留基础域名匹配；TLS SNI 或 HTTP Host 匹配取决于目标客户端的嗅探配置，不保证与 Surge 等价。

SRS 转换不保留 Surge 逐条规则的 `no-resolve` 或 `extended-matching` 选项，这类适配产物也使用 `_supported` 名称；请引用当前文件，旧的未标记 SRS 名称不保留。解析行为取决于引用该规则集的 sing-box 路由和 DNS 配置，不由该选项决定。

## PROMAX 域名策略

源内单行显式策略优先于清单默认值，两者都未指定时用 `REJECT`。Surge Full 和 Lite 在[预匹配与连接匹配](https://manual.nssurge.com/rules/overview.html)中，先处理 DROP 与 NO-DROP 的精确域名，再按后缀从长到短处理，随后处理模式匹配，最后才到普通分片。同一匹配条件同时要求 DROP 和 NO-DROP 时停止编译。单独引用分片时由用户指定策略。白名单继续生效，PROMAX 不导入来源中的 DIRECT 路由。

Studio 只调整所属分类内已有的精确域名和后缀拦截。SCRIPT 开关在连接阶段判断，不导入经典版的关键词和通配符策略覆盖。冻结的 Shadowrocket 模块继续使用普通 REJECT。编译器将旧版 IMG 和 TINYGIF 来源策略作为普通拦截处理，不返回图片。

[FlClash RS](https://github.com/chen08209/FlClash/blob/e06994ed6e15c6e80f8691cc4f933d34d8d60819/lib/common/mitm_module.dart#L723-L727) 按顺序保留域名 REJECT-DROP，忽略 Surge 的预匹配和扩展匹配标记。NO-DROP 映射为 REJECT，HTTP URL 和 User-Agent 拒绝按普通拒绝处理。

## 217heidai 完整源

本地导出读取官方完整 DNS 发行版，核对声明条数，再生成一份共用的域名后缀规则。来源放行在去重前处理，并应用项目的服务白名单、直连清单、公共加密 DNS 和共用 Surge PROMAX 的 MITM 主机保护。`manifest.json` 记录来源版本、SHA-256 和各阶段条数。

~~~sh
cargo run --locked --package rust_processor --bin promax -- --root . --export-heidai-bundle /path/outside/repository/new-heidai-bundle --singbox /path/to/sing-box
~~~

每次选择一个新的输出目录。省略 `--singbox` 时，sing-box 仍会收到可直接引用的源格式 JSON。

| 客户端 | 产物与导入 |
| --- | --- |
| Surge | 用 `RULE-SET,<路径>,REJECT` 引用 `.Surge.list`。路径相对配置文件目录，也支持绝对路径。 |
| Shadowrocket | 将 `.Shadowrocket.module` 导入为路由模块。 |
| Mihomo / FlClash 路由 | 在内核工作目录内使用 `.Mihomo.yaml`，配置 `type: file`、`behavior: classical`、`format: yaml`，为引用添加拦截策略。 |
| sing-box | 注册 `.SingBox.srs`（本地二进制）或 `.SingBox.json`（本地源格式），在引用该规则集的路由或 DNS 规则中选择拦截动作。 |
| AdGuard Home | 从服务器允许的目录加载 `.AdGuardHome.txt` 作为 DNS 过滤器。 |

使用客户端对应的产物，并停用该上游的原始订阅，确保共用服务保护生效。完整源聚合了再发布条件不同的第三方数据，合并产物由本地导出器生成。来源放行仅约束这一个来源。

PROMAX 将全部 REJECT 分片视为一套订阅。匹配选项相同时，父域后缀可以覆盖其他分类里的更窄规则。单独订阅某一分类时，覆盖范围可能缩小。要保留完整覆盖，请更新并使用整套模块。217heidai 独立导出保持分离。

每次重新生成时，编译器都会根据来源重新判断并发布 [audit.json](../rulesets/AdBlock/audit.json)。`automatic_whitelist` 列出有服务分流规则佐证的第一方登录、结账和下载入口。仅 Advertising 和 AntiAD 中无附加选项的精确域名拦截可被自动移除，实际移除项记入 `applied`。父域后缀拦截、隐私或威胁来源冲突都会阻止自动放行。`review_only` 中的域名仍然拦截。

参考：[Mihomo 规则提供器](https://wiki.metacubex.one/en/config/rule-providers/)、[规则内容](https://wiki.metacubex.one/en/config/rule-providers/content/)、[sing-box 规则集](https://sing-box.sagernet.org/zh/configuration/rule-set/)、[Surge 脚本](https://manual.nssurge.com/scripting/http-request.html)及 [Shadowrocket App Store 页面](https://apps.apple.com/us/app/shadowrocket/id932747118)。

`reviewed_blocked` 记录已复核且保留拦截的域名。分流来源或命中的域名规则改变后，冲突会重新进入 `review_only`。两组记录均不授权放行。服务用途变化时可更新[复核记录](../crates/processor/src/promax/compiler/audit_reviews.json)。仅导出时会复核最终分片，新增自动例外必须经过上游重建。
