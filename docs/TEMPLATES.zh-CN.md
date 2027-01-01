# 配置模板使用指南

[English](TEMPLATES.md) · [简体中文](TEMPLATES.zh-CN.md)

## 解锁示例

打开[桌面应用](../crates/processor/README.zh-CN.md)，进入 **资源库 → 配置模板**。粘贴下面整行公开口令，按回车打开。无需账号，也无需建立私人库。

<!-- public-template-rotation: 2026-12-31 -->

```text
f3f2aba8343093ba7e3daf07fb9925bdd678a9c009d53e936225ae1f9cfce0ac
```

点击「查看本地 CODE 文件」，可以定位与当前加密模板包版本一致的公开口令文件。打开文件后手动输入口令；内置 CODE 和此前取回的匹配 CODE 均可离线使用。当前公开版本记录于[发布清单](../crates/processor/assets/templates.release.json)。 若轮换后 GitHub 网页仍显示旧口令，请以匹配版本的本地文件为准；App 不会自动填入口令。

从 Hub 0.15.3 起，打开配置模板页面会先从 GitHub 获取最新加密公开样板，再手动输入当期口令。离线时可以使用内置或此前验证通过的版本及对应口令。Hub 0.15.2 或更早版本可先使用[旧公开样板 revision 3 指南](https://github.com/nowaytouse/script_hub/blob/7423e541123ae62c09abc7637a79afe9d96a5d7a/docs/TEMPLATES.zh-CN.md)，直到升级 App。公开口令按月轮换，不会追溯撤销旧版。若样板内容同时变化，需要经过审查的新版 App，不会放宽已有内容校验。

内置模板库以密文保存。公开密码只作为手动门槛，不提供保密或可靠的人机验证。不要用于私用库。

## 生成配置

选择客户端，填写订阅。点 **添加订阅** 可以单独命名、填写地址、选择沿用主组或备用组的分流范围。Surge 可展开 **测试地址**、**MITM**、**MTProto**。点 **核对内容** 查看本地检查结果，敏感信息默认遮挡。Hub 不会请求订阅或执行测速。

在 Surge 下点 **从现有配置带入**，或拖入一个本地 .conf 文件。**保留原配置** 只改动编辑过的字段。**使用新版模板** 会带入兼容的订阅、测速设置、MITM、MTProto 和本机 HTTP API，采用新版路由，其他控制器和自定义规则不会迁移。无法确定关联时请保留原配置。新粘贴的 P12 只做结构检查，不验证口令，不安装或信任证书。

**复制完整配置到剪贴板** 与 **另存为新文件** 使用同一份结果，包含启用的 API 密码和已填写的私人设置。注意剪贴板历史及跨设备同步。macOS 的 **替换原文件** 需确认，会检查原文件是否已被修改。本次会话可点 **恢复原文件**，本机应用数据下的 ProfileRecovery 文件夹会保留一份私有明文副本。Hub 不会重载 Surge。

如果在 Surge 或小火箭中安装了 BiliBili + YouTube 增强合集，请同步刷新模块。Surge 用户如需及时获取模块和配套脚本，请优先选择「复制 GitHub 链接」。保留原有 CDN 链接。缓存可能返回旧版，超过 CDN 的包大小限制时还可能返回 HTTP 403。HKG、MAC、TWN 三项策略名应与 `⛵ HK-MO-TW` 完全一致，包括表情符号。如果你改过组名，请把这三项都改成自己的组名。

## Surge HTTP API

新配置默认生成 64 个随机字符。自定义可用英文字母、数字及 `!$%&*+-.^_~?=`，长度为 1–64 个字符，这是 Hub 的输入范围。建议使用独立的长密码。过短会提示。更换密码或清空会话前，重复复制沿用同一个密码。

[Surge HTTP API](https://manual.nssurge.com/tools/http-api.html) 拥有完整控制权。新配置仅监听 `127.0.0.1:6171`，必须鉴权。新建时默认使用 HTTPS，控制端需信任 Surge 的 MITM CA 才能验证证书。网页仪表盘、MCP 和其他控制器默认关闭。使用新版模板迁移兼容的本机 API 时，若仍启用 API，会保留原来明确设置的 MCP 开关。选择保留原配置时沿用原有 TLS 设置。改密要等 Surge 载入新配置才生效，请届时更新控制端。

## 手动分流

首次导入新版模板。在 **🧭 Games / Services** 选择出口，首项是默认值。Epic、Steam 可分别调整商店和下载；Apple、Microsoft、GitHub 各有独立选择。地区和流媒体继续自动分流。

Surge 嵌套配置及 FlClash 远程覆写还提供 **🧭 Bilibili**，仅有 DIRECT（默认）和原有港澳台组两个选项，与 BiliBili + YouTube 增强模块独立。

保留原有地区组名。三处 `#!include` 引用[同一份文件](../rulesets/Surge/ManualRouting.dconf)，不要把它当完整配置导入。首次使用请允许下载。Surge 主程序运行时才会自动更新，最短间隔 24 小时。要取消关联，删除这三行和空的 `[Ruleset *]` 段头。

**普通 FlClash（Windows 0.9.7）：**把 Hub YAML 作为普通文件配置导入。在 Hub 的「资源库 → 规则集 → FlClash / FlClash RS · 手动路由」复制 [ManualRouting.js URL](https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/FlClash/ManualRouting.js)。进入 FlClash 的「配置菜单 → 扩展 → 前往配置脚本 → 通过 URL 导入」，将导入的扩展脚本绑定到该份普通配置，打开资源自动更新并手动刷新一次。已使用原生 Concord Core 在隔离的合成配置中执行绑定脚本。[v0.9.7 上游 CI](https://github.com/concord-net/FlClash/actions/runs/50665864389) 的模拟定时资源刷新测试也已通过；尚未实际操作 GUI 导入与绑定，未实测真实长时间刷新。

**FlClash RS：**把 Hub YAML 作为普通文件配置导入。在「覆写脚本」里通过 URL 添加 [Manual Routing.js](https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/FlClash/ManualRouting.js)，绑定这份配置，开启「资源」自动更新。手动刷新一次，确认策略面板出现 **🧭 Steam Delivery**，不再有 **🧭 Riot**。「自定义配置」不会运行脚本。两端均须保留原地区组名与登录例外。每份普通配置仅有一个脚本入口，脚本能读取配置，请使用 Hub 第一方地址或其他你信任的来源；解除绑定即可恢复本地组。

**Shadowrocket 和 sing-box：**重新导出一次即可获得含七个手动组的最终模板，无需绑定 B。这两份快照的分流及专用产物仍冻结，第 3 版仅更新快照的 DNS 默认值。仍引用的共享清单会继续更新。

## 修改并使用

FlClash 条目为 `FlClash-Surge.yaml`，解锁后从当前内置 Surge 源模板生成。继承分组与规则顺序、可表示的成员、订阅槽位、测速和加密 DNS。公开模板不含真实节点或订阅地址，也不额外添加广告规则提供方。Surge `smart` 以带 provider 健康检查的 `url-test` 近似，未能表示的设置在派生说明中标明。私用／自定义库不会被静默替换。

解锁后可选择 Surge、小火箭、FlClash 或 sing-box。FlClash 从通过验证的 Surge 模板在本机生成。小火箭和 sing-box 是同一加密包里的独立快照。明确的日本规则优先于美国通用兜底。GitHub 归入 `Microsoft_proxy`；已导出的配置如果还用退役链接，请重新导出。已有文件不会被改写。

四份公开模板默认使用非过滤 DNS，每次查询只选一个服务，避免[多个加密 DNS 抢答](https://manual.nssurge.com/dns/encrypted-dns.html)。境内直连和代理节点通过直连 AliDNS 解析。能接收目标主机名的代理可在出口解析。已启用的 Hub 原生拦截规则继续生效，包括来自 AdGuard 的域名数据。

Surge 的常规本地查询使用 AliDNS，仅给直连的 PayPal API 保留 Cloudflare [定向解析](https://manual.nssurge.com/dns/local-dns-mapping.html)。本机 DoH 直连，代理出口自行解析时不受本机定向影响。FlClash 用双栈加密 AliDNS 引导，直连查询遵循域名策略，其他确需本地解析的查询使用标准 Cloudflare。Windows 导出保留用户的策略顺序，不再自动把 `geosite:cn` 插到 [Helper](FLCLASH_RS.zh-CN.md) 前面。DNS 选择不改变分流组。

私人库的完整文本编辑器在 **设置 → 管理加密模板库**。编辑时按 ⌘F 或 Ctrl+F 查找，输入 `:42` 可跳到第 42 行。选择「名称与格式」可修改模板信息。

要换用新默认值，请从更新后的公开样板重新导出。已保存文件、私有模板库和独立 DNS 模块仍沿用各自设置。若原先导出时自动加入了 `geosite:cn`，请先确认并非手动策略再移除。引导地址或 TLS 排除里出现解析器主机名，不会启用该服务。冻结的小火箭和 sing-box 样板保留原有解析设置。

Surge 和小火箭的直连测速使用 [微软 NCSI](https://learn.microsoft.com/en-us/troubleshoot/windows-server/networking/troubleshoot-ncsi-guidance)（HTTP 200），代理和测速组使用 [GrapheneOS HTTPS 探测端点](https://grapheneos.org/faq#default-connections)（204）。直连探测是明文 HTTP，两个服务都能看到各自探测的出口地址。

Surge 使用 `example.com@1.1.1.1` 测试 UDP 中继，独立于常用 DNS 和 HTTPS 测速设置。区域分组在 Surge 内联，在其他客户端展开。小火箭会展开 Surge 文档列出的 LAN 条目（含 `.local` 和特殊用途网段），并沿用外层的 `no-resolve`。Surge 专有的 SYSTEM、MTProto 匹配、扩展匹配和 FINAL 的 DNS 失败选项不会转换成小火箭规则。

地区组识别旗帜、中英文地名、地区码和机场码，支持 HK01、TPE-2 等编号。Surge Mac 模板启用了 [VIF Lockdown](https://manual.nssurge.com/features/enhanced-mode.html)，增强模式下虚拟接口中断可能导致断网。如不需要，改为 `vif-lockdown = false`。

重新导出配置即可使用新的[国家与 ASN 数据库](../rulesets/GeoData/README.md)。Surge 自动更新国家库，ASN 库随 App 更新；FlClash（Mihomo）每周检查两份 MMDB 和[项目自维护的 GeoSite 域名库](../rulesets/GeoData/GEOSITE.md)。小火箭需将模板注释中的两个地址分别填入 **设置 → GeoLite2 数据库 → 国家 / ASN** 并更新。sing-box 在原兜底位置使用同源国家 SRS。

在 FlClash 的 **资源 → Geo → GEOSITE** 中编辑资源地址，填入[直链](https://github.com/nowaytouse/script_hub/releases/download/geosite/geosite.dat)，保存后更新该项。资源页显示的是本地文件大小和修改时间，不是订阅地址。三个 Geo 地址也可从[配置片段](../rulesets/GeoData/flclash-geo.yaml)复制；不要把片段作为完整订阅导入。

Surge 模板在 iOS 上开启混合网络，可能使用蜂窝流量；虚拟接口始终启用 IPv6。若应用在纯 IPv4 网络上无法连接，可把 `ipv6-vif` 改回 `auto`。Mac 的手动吞吐测速使用 Cloudflare：每个方向两条连接、限时 8 秒、上传上限 25 MB。这不是自动延迟探测。

FlClash 继承 Surge 源模板声明的分流规则。请通过 **FlClash RS** 按钮复制专用链接。Windows DNS 选项会在 MATCH 或 FINAL 前为阿里、腾讯和 360 公共 DNS 的指定地址补充 443、853 端口的直连规则，保留前面的自定义策略。已有配置需重新导出。Surge 编辑器的「分段变化」只显示已知段名和增删改次数，未识别的段归到「其他」。编辑 Surge 私有草稿时，点击 MITM 或 MTProto 可定位相应段落，缺失时会插入注释示例。请勿公开证书或代理密钥。模块安装详见[模块指南](FLCLASH_RS.zh-CN.md)。模板不激活 MITM 或授予脚本权限。sing-box 保留现有原生 AdBlock 规则提供方，不执行这些模块。导出会按 App 内置目录校验本项目的规则集引用，不检查第三方地址的实时可用性。

## 更新公开模板

第 3 版需使用 Hub 0.15.1 或更新版本。旧版锁定了 DNS 默认值，会保留原包。升级一次 App 后，请手动解锁公开示例，再重新导出。

**检查模板更新** 仅通过 HTTPS 从项目 GitHub 读取版本清单及加密包。Hub 会检查版本、长度、摘要、解密结果和允许变更的规则范围。摘要不能证明发布者身份。更新失败时保留上次通过验证的版本，离线可用内置模板。不会改动已保存的配置或私人库。

**设置 → 模板自动锁定**：默认闲置 15 分钟或连续在后台 5 分钟后锁定，以先到为准。切窗不会立即锁定。锁定会丢弃未保存的修改；关闭自动锁定后请手动锁定。

小火箭的订阅要单独添加。FlClash／Mihomo 模板需填写 Clash 兼容的订阅提供方槽位，再将导出的 `.yaml` 作为本地配置导入。sing-box 1.14 或更新版本使用导出的 `.json`；请在 `127.0.0.1:1080` 运行本地 SOCKS 代理，或替换 `script-hub-proxy` 出站并保留其标签。sing-box 模板不接受订阅 URL。

FlClash YAML 含有明文订阅地址，请勿分享。要持久保存私人模板，请在设置里使用独立的加密库。

注释列出的可选模块需单独安装。不要把明文配置或订阅地址提交到 Git。
