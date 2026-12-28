# 配置模板使用指南

[English](TEMPLATES.md) · [简体中文](TEMPLATES.zh-CN.md)

## 解锁示例

打开[桌面应用](../crates/processor/README.zh-CN.md)，进入 **资源库 → 配置模板 → 打开模板库**，默认选中 **当前内置模板**。把下面整行粘贴到 **密码** 框，点击 **解锁**。查看示例不需要账号、令牌或订阅地址。

```text
tTUa!Acdb7!vhUpSUD1Rl9g*^bm@S#Xahrj1TK72KrA!TMty$lhh6zl1aIbOvAODzM#N2SxzG53iEgVRu571DNGU9rLWijO!0jZCDGPDQmLu%cmnC&QT9vOfqZ75V7*m
```

内置模板库以密文保存。公开密码只作为手动门槛，不提供保密或可靠的人机验证。不要用于私用库。

## 更新已有配置

解锁当前内置模板库，另行导出一份配置。切换前先对照旧配置，保留自己的修改。更新 App 不会改写已保存的文件。

如果在 Surge 或小火箭中安装了 BiliBili + YouTube 增强合集，请同步刷新模块。Surge 用户如需及时获取模块和配套脚本，请优先选择「复制 GitHub 链接」。保留原有 CDN 链接。缓存可能返回旧版，超过 CDN 的包大小限制时还可能返回 HTTP 403。HKG、MAC、TWN 三项策略名应与 `⛵ HK-MO-TW` 完全一致，包括表情符号。如果你改过组名，请把这三项都改成自己的组名。

## Surge HTTP API

在「模板」的配置区选择内置 Surge 样板，Hub 会为当前设备生成 32 个字符的密码（192 位随机数）。也可以点「自定义密码」输入两次，或「关闭 API」。自定义密码须有 32–64 个字符，可用英文字母、数字、连字符或下划线，至少 12 种不同字符。该长度范围由 Hub 设定。复制密码需再次确认，剪贴板历史和跨设备同步可能留存明文。

仅「导出含 HTTP API 的配置」会写入密码。模板预览和「复制不含 HTTP API 的配置」都不含密码。明文文件请放在 Git 和同步目录之外。同一会话重复导出沿用当前密码。每台设备请生成新密码。锁定或切换模板会清除密码。

[Surge HTTP API](https://manual.nssurge.com/tools/http-api.html) 拥有完整控制权。导出文件仅监听 `127.0.0.1:6171`，必须鉴权。本机 HTTP 为明文，先配好并信任 Surge CA 才能启用 TLS。MCP 和网页仪表盘关闭，不新增外部控制器。客户端通过 `X-Key` 请求头鉴权，请勿把密钥放入网址。Studio 分类页不需要此密码。

旧监听设置需在导出副本时明确替换或关闭。换密会保留已开启的 TLS。受管或存在冲突的配置不自动迁移。请自行在 Surge 载入新配置，确认新密码可以读取状态、旧密码被拒绝。如果结果不符，先核对当前配置、监听地址及 TLS。以前的导出文件仍保留原密码。

## 手动分流

首次导入新版模板。在 **🧭 Games / Services** 选择出口，首项是默认值。Epic、Steam 可分别调整商店和下载；Apple、Microsoft、GitHub 各有独立选择。地区和流媒体继续自动分流。

保留原有地区组名。三处 `#!include` 引用[同一份文件](../rulesets/Surge/ManualRouting.dconf)，不要把它当完整配置导入。首次使用请允许下载。Surge 主程序运行时才会自动更新，最短间隔 24 小时。要取消关联，删除这三行和空的 `[Ruleset *]` 段头。

**FlClash RS：**把 Hub YAML 作为普通文件配置导入。在「覆写脚本」里通过 URL 添加 [Manual Routing.js](https://raw.githubusercontent.com/nowaytouse/script_hub/master/rulesets/FlClash/ManualRouting.js)，绑定这份配置，开启「资源」自动更新。手动刷新一次，确认策略面板出现 **🧭 Steam Delivery**，不再有 **🧭 Riot**。保留原地区组名和登录例外。「自定义配置」不会运行脚本，每份普通配置只能绑定一个。脚本能读取配置，只绑定可信地址；解除绑定即可恢复本地组。

**Shadowrocket 和 sing-box：**重新导出一次即可获得含七个手动组的最终模板，无需绑定 B。模板和专用产物已冻结，仍引用的共享清单会继续更新。

## 修改并使用

FlClash 条目为 `FlClash-Surge.yaml`，解锁后从当前内置 Surge 源模板生成。继承分组与规则顺序、可表示的成员、订阅槽位、测速和加密 DNS。公开模板不含真实节点或订阅地址，也不额外添加广告规则提供方。Surge `smart` 以带 provider 健康检查的 `url-test` 近似，未能表示的设置在派生说明中标明。私用／自定义库不会被静默替换。

解锁后可选择 Surge、小火箭、FlClash 或 sing-box。其他模板的规则顺序由同一份内置 Surge 基准生成，只使用各客户端支持的规则格式。明确的日本规则优先于美国通用兜底。GitHub 归入 `Microsoft_proxy`；已导出的配置如果还用退役链接，请重新导出。已有文件不会被改写。

新的公开 Surge 和 FlClash 模板按查询范围选择一个常规 DNS 服务，避免[多个加密 DNS 抢答](https://manual.nssurge.com/dns/encrypted-dns.html)。境内直连和代理节点通过直连 AliDNS 解析。能接收目标主机名的代理可在出口解析。已启用的 Hub 原生拦截规则继续生效，包括来自 AdGuard 的域名数据。

Surge 的常规本地查询使用 AliDNS，指定端点沿用[按域名分配解析器](https://manual.nssurge.com/dns/local-dns-mapping.html)的方式。FlClash 用双栈加密 AliDNS 引导，直连查询遵循域名策略，其他确需本地解析的查询使用标准 Cloudflare。Windows 导出保留用户的策略顺序，不再自动把 `geosite:cn` 插到 [Helper](FLCLASH_RS.zh-CN.md) 前面。DNS 选择不改变分流组。

编辑时按 ⌘F 或 Ctrl+F 查找，输入 `:42` 可跳到第 42 行。选择「名称与格式」可修改模板信息。

要换用新默认值，请从更新后的公开样板重新导出。已保存文件、私有模板库和独立 DNS 模块仍沿用各自设置。若原先导出时自动加入了 `geosite:cn`，请先确认并非手动策略再移除。引导地址或 TLS 排除里出现解析器主机名，不会启用该服务。冻结的小火箭和 sing-box 样板保留原有解析设置。

Surge 和小火箭的直连测速使用 [微软 NCSI](https://learn.microsoft.com/en-us/troubleshoot/windows-server/networking/troubleshoot-ncsi-guidance)（HTTP 200），代理和测速组使用 [GrapheneOS HTTPS 探测端点](https://grapheneos.org/faq#default-connections)（204）。直连探测是明文 HTTP，两个服务都能看到各自探测的出口地址。

Surge 使用 `example.com@1.1.1.1` 测试 UDP 中继，独立于常用 DNS 和 HTTPS 测速设置。区域分组在 Surge 内联，在其他客户端展开。小火箭会展开 Surge 文档列出的 LAN 条目（含 `.local` 和特殊用途网段），并沿用外层的 `no-resolve`。Surge 专有的 SYSTEM、MTProto 匹配、扩展匹配和 FINAL 的 DNS 失败选项不会转换成小火箭规则。

地区组识别旗帜、中英文地名、地区码和机场码，支持 HK01、TPE-2 等编号。Surge Mac 模板启用了 [VIF Lockdown](https://manual.nssurge.com/features/enhanced-mode.html)，增强模式下虚拟接口中断可能导致断网。如不需要，改为 `vif-lockdown = false`。

重新导出配置即可使用新的[国家与 ASN 数据库](../rulesets/GeoData/README.md)。Surge 自动更新国家库，ASN 库随 App 更新；FlClash（Mihomo）每周检查两份 MMDB 和[项目自维护的 GeoSite 域名库](../rulesets/GeoData/GEOSITE.md)。小火箭需将模板注释中的两个地址分别填入 **设置 → GeoLite2 数据库 → 国家 / ASN** 并更新。sing-box 在原兜底位置使用同源国家 SRS。

在 FlClash 的 **资源 → Geo → GEOSITE** 中编辑资源地址，填入[直链](https://github.com/nowaytouse/script_hub/releases/download/geosite/geosite.dat)，保存后更新该项。资源页显示的是本地文件大小和修改时间，不是订阅地址。三个 Geo 地址也可从[配置片段](../rulesets/GeoData/flclash-geo.yaml)复制；不要把片段作为完整订阅导入。

Surge 模板在 iOS 上开启混合网络，可能使用蜂窝流量；虚拟接口始终启用 IPv6。若应用在纯 IPv4 网络上无法连接，可把 `ipv6-vif` 改回 `auto`。Mac 的手动吞吐测速使用 Cloudflare：每个方向两条连接、限时 8 秒、上传上限 25 MB。这不是自动延迟探测。

FlClash 继承 Surge 源模板声明的分流规则。请通过 **FlClash RS** 按钮复制专用链接。Windows DNS 选项会在 MATCH 或 FINAL 前为阿里、腾讯和 360 公共 DNS 的指定地址补充 443、853 端口的直连规则，保留前面的自定义策略。已有配置需重新导出。Surge 编辑器的「分段变化」只显示已知段名和增删改次数，未识别的段归到「其他」。编辑 Surge 私有草稿时，点击 MITM 或 MTProto 可定位相应段落，缺失时会插入注释示例。请勿公开证书或代理密钥。模块安装详见[模块指南](FLCLASH_RS.zh-CN.md)。模板不激活 MITM 或授予脚本权限。sing-box 保留现有原生 AdBlock 规则提供方，不执行这些模块。导出会按 App 内置目录校验本项目的规则集引用，不检查第三方地址的实时可用性。

1. 选择对应客户端的模板，勾选 **显示完整模板**，即可阅读原文。
2. 确认明文提示后，点 **复制模板原文** 可保留占位符，无需填写订阅。编辑时可直接 **复制当前草稿**。要在应用内保留改动，点 **应用修改**，再在项目可用时点 **保存加密模板库**。这只会写入本地副本，不会替换公开示例。
3. 按客户端需要填写订阅地址，确认明文提示后，点 **复制配置**，或选仓库外的路径并点 **导出配置**。将结果作为新配置导入客户端，先保留旧配置，验证后再切换。

**设置 → 模板自动锁定**：默认闲置 15 分钟或连续在后台 5 分钟后锁定，以先到为准。切窗不会立即锁定。锁定会丢弃未保存的修改；关闭自动锁定后请手动锁定。

订阅地址只在复制配置或导出时填入，Script Hub 不会请求该地址。小火箭的订阅要单独添加。FlClash／Mihomo 模板需填写 Clash 兼容的订阅提供方槽位，再将导出的 `.yaml` 作为本地配置导入。sing-box 1.14 或更新版本使用导出的 `.json`；请在 `127.0.0.1:1080` 运行本地 SOCKS 代理，或替换 `script-hub-proxy` 出站并保留其标签。sing-box 模板不接受订阅 URL。

点 **复制配置** 或 **导出配置** 生成的 FlClash YAML 是客户端可直接导入的未加密配置，包含你填写的订阅地址。Script Hub 的密码输入框会遮蔽内容，磁盘上的模板库继续以密文保存。要以加密形式保留模板改动，请使用 **保存加密模板库**。

注释列出的可选模块需单独安装。不要把明文配置或订阅地址提交到 Git。
