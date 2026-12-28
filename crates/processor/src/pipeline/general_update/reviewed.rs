//! Restricted adapters for non-rule data. Upstreams can remove reviewed entries,
//! but cannot add wildcards, publisher-wide game routes or arbitrary web sites.
use serde::Deserialize;
use std::collections::BTreeSet;

pub(super) const CHANNELS: &str = "https://iptv-org.github.io/api/channels.json";
pub(super) const CACHE: &str = "https://raw.githubusercontent.com/uklans/cache-domains/master/";

pub(super) fn packages(category: &str, file: &str, content: &str) -> Result<String, String> {
    if category != "Gaming_Download" {
        return Err("cache-domains is restricted to game downloads".into());
    }
    // Exact file + host pairs. In particular, don't inherit *.dyn.riotcdn.net,
    // Windows Update, login or store endpoints from a general cache policy.
    let allowed: &[&str] = match file {
        "arenanet.txt" => &[
            "assetcdn.101.arenanetworks.com",
            "assetcdn.102.arenanetworks.com",
            "assetcdn.103.arenanetworks.com",
        ],
        "blizzard.txt" => &["edge.blizzard.top.comcast.net"],
        "bsg.txt" => &["cdn-11.eft-store.com"],
        "neverwinter.txt" => &["level3.nwhttppatch.crypticstudios.com"],
        "pathofexile.txt" => &["patchcdn.pathofexile.com"],
        "sony.txt" => &[
            "gs-sec.ww.np.dl.playstation.net",
            "gst.prod.dl.playstation.net",
            "psnobj.prod.dl.playstation.net",
            "sgst.prod.dl.playstation.net",
        ],
        "cod.txt" => &["cod-assets.cdn.callofduty.com"],
        "daybreak.txt" => &["pls.patch.daybreakgames.com"],
        "riot.txt" => &["riotgamespatcher-a.akamaihd.net"],
        "rockstar.txt" => &["patches.rockstargames.com"],
        "square.txt" => &["patch-dl.ffxiv.com"],
        "teso.txt" => &["live.patcher.elderscrollsonline.com"],
        "warframe.txt" => &["content.warframe.com"],
        "wargaming.net.txt" => &[
            "dl-wot-gc.wargaming.net",
            "dl-wowp-gc.wargaming.net",
            "dl-wows-gc.wargaming.net",
        ],
        "cityofheroes.txt" => &[
            "cdn-eu1.homecomingservers.com",
            "cdn-na1.homecomingservers.com",
            "cdn-na2.homecomingservers.com",
            "cdn-na3.homecomingservers.com",
        ],
        _ => return Err("unreviewed cache-domains source".into()),
    };
    let hosts: BTreeSet<_> = content
        .lines()
        .map(str::trim)
        .filter(|name| allowed.contains(name))
        .collect();
    if hosts.is_empty() {
        return Err(format!("no reviewed game downloads left in {file}"));
    }
    Ok(hosts
        .into_iter()
        .map(|host| format!("DOMAIN,{host}\n"))
        .collect())
}

#[derive(Deserialize)]
struct Channel {
    id: String,
    country: String,
    is_nsfw: bool,
    closed: serde_json::Value,
    replaced_by: serde_json::Value,
    website: Option<String>,
}

pub(super) fn stations(category: &str, content: &str) -> Result<String, String> {
    // Only dedicated broadcaster zones. The station ID and the exact website
    // must agree with the reviewed zone. No playlists or stream URLs are read.
    let country = category.strip_prefix("Stream").unwrap_or_default();
    let sites: &[(&str, &str, &str)] = match country {
        "DE" => &[
            ("ARDEvent1.de", "www.ard.de", "ard.de"),
            ("BRFernsehen.de", "www.br.de", "br.de"),
            ("DasErste.de", "www.daserste.de", "daserste.de"),
            ("DW.de", "www.dw.com", "dw.com"),
            ("hrfernsehen.de", "www.hr-fernsehen.de", "hr-fernsehen.de"),
            ("KiKA.de", "www.kika.de", "kika.de"),
            ("MDRFernsehen.de", "www.mdr.de", "mdr.de"),
            ("NDRFernsehen.de", "www.ndr.de", "ndr.de"),
            ("One.de", "www.ardmediathek.de", "ardmediathek.de"),
            ("phoenix.de", "www.phoenix.de", "phoenix.de"),
            ("rbbFernsehen.de", "www.rbb-online.de", "rbb-online.de"),
            ("RTL.de", "www.rtl.de", "rtl.de"),
            ("SRFernsehen.de", "www.sr.de", "sr.de"),
            ("tagesschau24.de", "www.tagesschau.de", "tagesschau.de"),
            ("WDRFernsehen.de", "www1.wdr.de", "wdr.de"),
            ("ZDF.de", "www.zdf.de", "zdf.de"),
            ("ZDFinfo.de", "www.zdfinfo.de", "zdfinfo.de"),
        ],
        "FR" => &[
            ("BFMTV.fr", "www.bfmtv.com", "bfmtv.com"),
            ("France2.fr", "www.france.tv", "france.tv"),
            ("France24.fr", "www.france24.com", "france24.com"),
            ("Franceinfo.fr", "www.francetvinfo.fr", "francetvinfo.fr"),
            ("TF1.fr", "www.tf1.fr", "tf1.fr"),
            ("SerieClub.fr", "pro.m6.fr", "m6.fr"),
        ],
        "NL" => &[
            ("NPOPolitiekenNieuws.nl", "npo.nl", "npo.nl"),
            ("RTL4.nl", "www.rtl.nl", "rtl.nl"),
            ("SBS6.nl", "www.sbs6.nl", "sbs6.nl"),
        ],
        "LT" => &[
            ("LRTTV.lt", "www.lrt.lt", "lrt.lt"),
            ("TV3.lt", "www.tv3.lt", "tv3.lt"),
            ("2TV.lt", "lnk.lt", "lnk.lt"),
        ],
        "IN" => &[
            ("AajTak.in", "www.aajtak.in", "aajtak.in"),
            ("IndiaToday.in", "www.indiatoday.in", "indiatoday.in"),
            ("NDTVMarathi.in", "marathi.ndtv.com", "ndtv.com"),
            ("StarSports2Hindi.in", "jiohotstar.com", "jiohotstar.com"),
        ],
        "SG" => &[
            ("CNA.sg", "www.channelnewsasia.com", "channelnewsasia.com"),
            ("meWATCHLIVE1.sg", "www.mewatch.sg", "mewatch.sg"),
        ],
        "MY" => &[
            ("AstroAEC.my", "www.astro.com.my", "astro.com.my"),
            ("TV1.my", "tv1.rtm.gov.my", "rtm.gov.my"),
            ("BernamaTV.my", "www.bernama.com", "bernama.com"),
        ],
        "KR" => &[
            ("KBSWorld.kr", "kbsworld.kbs.co.kr", "kbs.co.kr"),
            ("EBS.kr", "www.ebs.co.kr", "ebs.co.kr"),
            ("MBCTV.kr", "www.imbc.com", "imbc.com"),
            ("SBS.kr", "www.sbs.co.kr", "sbs.co.kr"),
            ("ChannelA.kr", "www.ichannela.com", "ichannela.com"),
            ("MBN.kr", "www.mbn.co.kr", "mbn.co.kr"),
            ("TVChosun.kr", "www.tvchosun.com", "tvchosun.com"),
            (
                "YonhapNewsTV.kr",
                "www.yonhapnewstv.co.kr",
                "yonhapnewstv.co.kr",
            ),
            ("YTN.kr", "www.ytn.co.kr", "ytn.co.kr"),
        ],
        "TW" => &[
            ("FTV.tw", "www.ftv.com.tw", "ftv.com.tw"),
            ("PTS.tw", "www.pts.org.tw", "pts.org.tw"),
            ("CTS.tw", "www.cts.com.tw", "cts.com.tw"),
            ("TTV.tw", "www.ttv.com.tw", "ttv.com.tw"),
            ("TVBS.tw", "www.tvbs.com.tw", "tvbs.com.tw"),
        ],
        "JP" => &[
            ("BS11.jp", "www.bs11.jp", "bs11.jp"),
            ("FujiTV.jp", "www.fujitv.co.jp", "fujitv.co.jp"),
            ("KansaiTV.jp", "www.ktv.jp", "ktv.jp"),
            ("MBSTV.jp", "www.mbs.jp", "mbs.jp"),
            ("NipponTV.jp", "www.ntv.co.jp", "ntv.co.jp"),
            ("TBSTV.jp", "www.tbs.co.jp", "tbs.co.jp"),
            ("TVAsahi.jp", "www.tv-asahi.co.jp", "tv-asahi.co.jp"),
        ],
        "HK" => &[("HOY77.hk", "hoy.tv", "hoy.tv")],
        "MO" => &[
            ("CanalMacau.mo", "www.tdm.com.mo", "tdm.com.mo"),
            (
                "MCTVChannel1.mo",
                "www.macaucabletv.com",
                "macaucabletv.com",
            ),
        ],
        _ => return Err("channel directory outside a reviewed region".into()),
    };
    let channels: Vec<Channel> =
        serde_json::from_str(content).map_err(|e| format!("invalid channel directory: {e}"))?;
    let mut zones = BTreeSet::new();
    for channel in channels {
        if channel.country != country
            || channel.is_nsfw
            || !channel.closed.is_null()
            || !channel.replaced_by.is_null()
        {
            continue;
        }
        let Some(&(_, expected, zone)) = sites.iter().find(|(id, _, _)| *id == channel.id) else {
            continue;
        };
        let Some(uri) = channel
            .website
            .and_then(|site| site.parse::<ureq::http::Uri>().ok())
        else {
            continue;
        };
        if matches!(uri.scheme_str(), Some("https" | "http"))
            && uri
                .authority()
                .is_some_and(|a| a.as_str().eq_ignore_ascii_case(expected))
        {
            zones.insert(zone);
        }
    }
    if zones.is_empty() {
        return Err(format!("no reviewed stations left for {category}"));
    }
    Ok(zones
        .into_iter()
        .map(|zone| format!("DOMAIN-SUFFIX,{zone}\n"))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_hosts_are_scoped_and_not_widened() {
        let rows = "*.dyn.riotcdn.net\nriotgamespatcher-a.akamaihd.net\nlogin.riotgames.com\npatch-dl.ffxiv.com\nriotgamespatcher-a.akamaihd.net\n";
        assert_eq!(
            packages("Gaming_Download", "riot.txt", rows).unwrap(),
            "DOMAIN,riotgamespatcher-a.akamaihd.net\n"
        );
        assert!(packages("Gaming_Web", "riot.txt", rows).is_err());
        assert!(packages("Gaming_Download", "windowsupdates.txt", rows).is_err());
        assert!(packages("Gaming_Download", "riot.txt", "*.akamaihd.net").is_err());
    }

    #[test]
    fn macao_stations_stay_in_their_own_feed() {
        let rows = r#"[{"id":"CanalMacau.mo","country":"MO","website":"https://www.tdm.com.mo/en/","is_nsfw":false,"closed":null,"replaced_by":null}]"#;
        assert_eq!(
            stations("StreamMO", rows).unwrap(),
            "DOMAIN-SUFFIX,tdm.com.mo\n"
        );
        assert!(stations("StreamHK", rows).is_err());
        assert!(stations("StreamTW", rows).is_err());
    }

    #[test]
    fn station_directory_needs_region_identity_status_and_exact_authority() {
        let entry = serde_json::json!({"id":"EBS.kr","country":"KR","website":"https://www.ebs.co.kr/tv","is_nsfw":false,"closed":null,"replaced_by":null});
        let parse = |row| stations("StreamKR", &serde_json::json!([row]).to_string());
        assert_eq!(parse(entry.clone()).unwrap(), "DOMAIN-SUFFIX,ebs.co.kr\n");
        for (key, value) in [
            ("country", serde_json::json!("JP")),
            ("id", serde_json::json!("other.kr")),
            ("closed", serde_json::json!("2020-01-01")),
            ("is_nsfw", serde_json::json!(true)),
            ("replaced_by", serde_json::json!("another.kr")),
            (
                "website",
                serde_json::json!("https://www.ebs.co.kr.example.org/"),
            ),
            ("website", serde_json::json!("https://name@www.ebs.co.kr/")),
        ] {
            let mut altered = entry.clone();
            altered[key] = value;
            assert!(parse(altered).is_err());
        }
        assert!(stations("StreamKR", "not a directory").is_err());
    }
}
