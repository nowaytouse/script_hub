# 来源与许可

[English](README.md) · [简体中文](README.zh-CN.md)

链接与中转不授予内嵌作品的再分发权。请单独核对原始条款，包括 [QingRex](https://github.com/QingRex/LoonKissSurge#readme) 引用的 [Kelee](https://github.com/luestr/ProxyResource#readme) 以及 [Spamhaus DROP 政策](https://www.spamhaus.org/blocklists/drop-fair-use-policy/)。不引入授权不明或条款不兼容的材料。

| 来源 | 许可 |
| --- | --- |
| [Sukka / Surge · Reject No Drop](https://github.com/SukkaW/Surge/blob/694b5277df975b15c502479241c5eaaf30f05860/Source/non_ip/reject-no-drop.conf#L6-L30) · Studio 保留四组斗鱼对等分发规则的 NO-DROP 动作。两条快手关键词仅匹配 yximgs.com 下对应的对等拉流主机，同样使用 NO-DROP。 | [AGPL-3.0](https://github.com/SukkaW/Surge/blob/694b5277df975b15c502479241c5eaaf30f05860/LICENSE) |
| [fmz200 / wool_scripts](https://github.com/fmz200/wool_scripts/tree/d9154b4564681bb5de175adf5b9b87dcb18362fe/Scripts) 的菜鸟首页、朴朴搜索与营销（树先生）、人人视频、什么值得买排行与好价、美丽修行开屏与试用页的广告响应格式。[逐项依据](../../../modules/source/placements.json)。处理器由 Script Hub 独立编写。 | [GPL-3.0](https://github.com/fmz200/wool_scripts/blob/d9154b4564681bb5de175adf5b9b87dcb18362fe/LICENSE) |
| [BigDargon / hostsVN](https://github.com/bigdargon/hostsVN/blob/3e053eecd575971498d8052301bf05a3cc7b5460/filters/adservers-all.txt) · 仅选择明确的广告主机，将无条件网络规则收窄为精确域名，由 Hub 指定 REJECT。 | [MIT](hostsVN-MIT.txt) |
| [YousList by yous](https://github.com/yous/YousList/blob/1e2294ba2948d081b382e4a0a082bac24391ed0a/youslist.txt) · 将部分无条件广告规则改为精确域名，保留例外，由 Hub 指定 REJECT。 | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| ShadowWhisperer [Ads](https://github.com/ShadowWhisperer/BlockLists/blob/6ba8d9bedf45172f3e39e43eb9dcd1a21606258c/Lists/Ads) 和 [Tracking](https://github.com/ShadowWhisperer/BlockLists/blob/6ba8d9bedf45172f3e39e43eb9dcd1a21606258c/Lists/Tracking) · 已复核的精确主机以及专用广告和分析端点。[AdRules](https://github.com/Cats-Team/AdRules/blob/75ce959be54b6219abee7a004bcf018bcce93238/adrules-surge.conf) 佐证原有六个主机。Hub 指定 REJECT。 | [Unlicense](https://github.com/ShadowWhisperer/BlockLists/blob/6ba8d9bedf45172f3e39e43eb9dcd1a21606258c/LICENSE) |
| [DurableNapkin 反诈骗清单](https://github.com/durablenapkin/scamblocklist)，仅精确主机 | [MIT](ScamBlocklist-MIT.txt) |
| [Potterli20/hosts](https://github.com/Potterli20/hosts) · [发布数据](https://github.com/Potterli20/file/releases) | 仅在内存中比对，不再分发，不修改分流或自动放行。 |
| AdGuard [第一方](https://github.com/AdguardTeam/AdguardFilters/blob/master/BaseFilter/sections/adservers_firstparty.txt)及[日语](https://github.com/AdguardTeam/AdguardFilters/blob/master/JapaneseFilter/sections/adservers.txt)广告服务器，仅精确广告存储主机 | [GPL-3.0](https://github.com/AdguardTeam/AdguardFilters/blob/master/LICENSE) |
| [UK LAN Techs 游戏下载主机](https://github.com/uklans/cache-domains) | [MIT](UKLAN-MIT.txt) |
| [IPTV-org](https://github.com/iptv-org/api) | [Unlicense](https://github.com/iptv-org/database/blob/master/LICENSE) |
| [Sub-Store Beta 模块](https://github.com/sub-store-org/Sub-Store/blob/master/config/Surge-Beta.sgmodule)（保留上游快照；工具合集选取处理脚本并应用本地默认偏好） | [AGPL-3.0](Sub-Store-AGPL-3.0.txt) |
| [app2smile/rules](https://github.com/app2smile/rules) | [MIT](app2smile-MIT.txt) |
| [EasyList China，限 Ads-Union 专项段](https://github.com/easylist/easylistchina/blob/master/easylistchina.txt) | [GPL-3.0](https://easylist.to/pages/licence.html) |
| [EasyPrivacy](https://easylist.to/easylist/easyprivacy.txt) · Studio 仅用已审核的 CNAME 专项段细分普通待证主机，保留原规则范围。 | [GPL-3.0](https://easylist.to/pages/licence.html) |
| [AdGuard CNAME](https://github.com/AdguardTeam/cname-trackers) | [MIT](AdGuard-CNAME-MIT.txt) |
| [217heidai/adblockfilters 维护者补充规则](https://github.com/217heidai/adblockfilters/blob/main/rules/myblock.txt) | [GPL-3.0](https://github.com/217heidai/adblockfilters/blob/main/LICENSE) |
| [AdGuard 移动广告服务器规则](https://github.com/AdguardTeam/AdguardFilters/blob/master/MobileFilter/sections/adservers.txt) | [GPL-3.0](https://github.com/AdguardTeam/AdguardFilters/blob/master/LICENSE) |
| [AdGuard 跟踪防护服务器规则](https://github.com/AdguardTeam/AdguardFilters/blob/master/SpywareFilter/sections/tracking_servers.txt)，已审核的精确分析域名 | [GPL-3.0](https://github.com/AdguardTeam/AdguardFilters/blob/master/LICENSE) |
| [AWAvenue 秋风纯广告规则](https://github.com/TG-Twilight/AWAvenue-Ads-Rule/blob/main/Filters/AWAvenue-Ads-Rule-Adguard-Only.Ads.txt) | [GPL-3.0](https://github.com/TG-Twilight/AWAvenue-Ads-Rule/blob/main/LICENSE) |
| [Steven Black — 仅作者原始 hosts](https://github.com/StevenBlack/hosts/tree/master/data/StevenBlack) | [MIT](StevenBlack-MIT.txt) |
| [MetaCubeX](https://github.com/MetaCubeX/meta-rules-dat) | [GPL-3.0](https://github.com/MetaCubeX/meta-rules-dat/blob/master/LICENSE) |
| [HaGeZi](https://github.com/hagezi/dns-blocklists) | [GPL-3.0](https://github.com/hagezi/dns-blocklists/blob/main/LICENSE) |
| [V2Fly 私有设备名称及经审核的服务域名](https://github.com/v2fly/domain-list-community) | [MIT](V2Fly-MIT.txt) |
| [Brave 第一方过滤器 — 仅已审核广告主机](https://github.com/brave/adblock-lists/blob/master/brave-lists/brave-firstparty.txt) | [MPL-2.0](https://github.com/brave/adblock-lists/blob/master/LICENSE) |
| [Brave iOS 过滤器](https://github.com/brave/adblock-lists/blob/master/brave-lists/brave-ios-specific.txt)，仅取 Adservers 段中审核过的精确域名，不引入播放器或浏览器规则 | [MPL-2.0](https://github.com/brave/adblock-lists/blob/master/LICENSE) |
| [Phishing.Database 活跃域名](https://phish.co.za/latest/phishing-domains-ACTIVE.adblock)、[GitHub 分片](https://github.com/Phishing-Database/Phishing.Database/tree/master/phishing-domains-ACTIVE)及[校验值](https://github.com/Phishing-Database/checksums)。只精确匹配同时含品牌词和诱导词的注册域名，不含 URL、IP 或共享托管子域 | [MIT](Phishing-Database-MIT.txt) |
| [uBlock Origin uAssets — 已审核隐私主机及 Badware 网络子集](https://github.com/uBlockOrigin/uAssets/tree/master/filters) | [GPL-3.0](https://github.com/uBlockOrigin/uAssets/blob/master/LICENSE) |
| [AdGuard 基础过滤器广告服务器](https://github.com/AdguardTeam/AdguardFilters/blob/master/BaseFilter/sections/adservers.txt)，仅限已审核的精确广告主机 | [GPL-3.0](https://github.com/AdguardTeam/AdguardFilters/blob/master/LICENSE) |
| [1Hosts Lite](https://github.com/badmojr/1Hosts/blob/master/Lite/adblock.txt)，仅限已审核的精确广告主机；[上游贡献与署名](https://badmojr.github.io/1Hosts/-data/lists/assets.txt) | [MPL-2.0](https://github.com/badmojr/1Hosts/blob/master/LICENSE) |
| [Greek AdBlock Filter — 仅已审核广告主机](https://github.com/kargig/greek-adblockplus-filter/blob/master/void-gr-filters.txt) | [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) |

接入范围以[源清单](../Links/)为准。转换、去重、分类与安全隔离不改变原许可；App 参数保留普通视频帖，CNAME clickthrough / microsites 全集不启用。

PROMAX 的正常刷新会重新下载维护者提供的名单。仅仍存在于来源、通过上游例外及共用保护检查的已审核精确主机会进入成品。[NextDNS 目录](https://github.com/nextdns/blocklists/blob/main/blocklists/1hosts-lite.json)列有 1Hosts Lite；[Control D 支持第三方 1Hosts 系列](https://controld.com/blog/controld-vs-pihole/)。这里不整表导入混合名单，也不复刻两家服务的专有策略。

广告编译器直接读取 217heidai 的 `myblock.txt` 补充规则、AdGuard 和 AWAvenue 的原始规则。它将无条件的域名拦截转换为精确主机规则，在合并前检查各来源自己的放行例外，并应用共用的服务保护规则。发布的精选规则保留各来源署名及 GPL-3.0 条款。

## Brave 浏览器选项

[Brave 官方目录](https://github.com/brave/adblock-resources/blob/master/filter_lists/list_catalog.json)、[uBO 官方目录](https://github.com/gorhill/uBlock/blob/master/assets/assets.json)与 [AdGuard DNS 来源清单](https://github.com/AdguardTeam/AdGuardSDNSFilter#dns-filter-structure)列出各自产品的过滤能力，并非可以互换的代理策略。

| 已勾选选项 | 网络规则处理方式 |
| --- | --- |
| Brave 默认去广告、默认隐私和第一方规则 | 现有 AdGuard DNS 聚合源包含 EasyList 和 EasyPrivacy；清单新增已审核的 Brave 第一方广告主机及 uBO 隐私主机，uBO Badware 归入独立威胁类别。未整表导入 Brave/uBO 默认包或 Brave 第一方地区规则。 |
| 希腊；AdGuard 中文、荷兰语、法语、日语、俄语、西语／葡语、土耳其语；EasyList 德语、希伯来语、意大利语；ABPindo、List-KR、瑞典语、波斯语 | 希腊规则仅提取已审核广告主机。现有 DNS 聚合源已包含其他所列语言的相关组成项，不等同于浏览器规则全集。 |
| 阿拉伯语、保加利亚语、中文烦扰、捷克语／斯洛伐克语、爱沙尼亚语、芬兰语、印地语、匈牙利语、冰岛语、拉脱维亚语、立陶宛语、马其顿语、北欧语、波兰语、罗马尼亚语、RU AdList、斯洛文尼亚语、EasyList 西语、泰语、越南语 ABPVN | 未新增整表网络导入。浏览器订阅可能含路径、上下文例外、非广告类别或另有许可；波兰语源有非商业限制。 |
| X/Twitter 嵌入；Cookie 提示、烦扰、AI 建议、订阅弹窗、移动端推广、社交组件、聊天应用及实验过滤 | 保留在浏览器。嵌入例外不会转成拦截或 `DIRECT`；页面元素操作不会转成网络拒绝。 |
| YouTube Shorts、移动端推荐、自动配音、片尾元素、会员内容推广、移动端干扰元素；URL 跟踪保护 | 保留在浏览器。元素选择器、脚本片段与查询参数删除不转成主机拒绝规则。 |
| 付费墙过滤 | 未接入。 |

希腊规则归属 Greek AdBlock Filter 贡献者，见[原始清单](https://github.com/kargig/greek-adblockplus-filter/blob/master/void-gr-filters.txt)。生成内容经过筛选及格式转换，源衍生数据保留 [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/) 许可。

仅部分来源已核对，不保证未来维护状态。[完整声明](../../../THIRD_PARTY_NOTICES.zh-CN.md)
