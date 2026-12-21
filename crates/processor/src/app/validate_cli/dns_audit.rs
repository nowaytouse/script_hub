//! Read-only comparison. Only exact Hub allowlist names may leave the runner.
use crate::{
    dns_name::{ancestors, doh_response, public_ip},
    filesystem::read_public,
    firewall_sync::{ALIDNS_DOH_HOST, BIT18_COMPAT_HOSTS, BIT18_DOH, HELPER_SURGE_FILE},
    pipeline::{helper_hosts::steering, source_registry::VENDORS},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use hickory_proto::{
    op::{Message, MessageType, OpCode, Query, ResponseCode},
    rr::{DNSClass, Name, RData, RecordType},
};
use std::{
    collections::BTreeSet,
    path::Path,
    time::{Duration, Instant},
};

const SOURCES: [(&str, &str); 2] = [
    ("anti-AD", "https://anti-ad.net/adguard.txt"),
    (
        "AdRules",
        "https://raw.githubusercontent.com/Cats-Team/AdRules/main/dns.txt",
    ),
];
const BATCH: usize = 4;
mod potter;

fn protected(root: &Path) -> Result<BTreeSet<String>, String> {
    Ok(
        read_public(root, &root.join("rulesets/Sources/adblock_whitelist.list"))?
            .lines()
            .filter_map(|line| line.trim().strip_prefix("DOMAIN,"))
            .filter(|h| steering::public(h))
            .map(str::to_ascii_lowercase)
            .collect(),
    )
}

fn scope(root: &Path, allow: &BTreeSet<String>) -> Result<BTreeSet<String>, String> {
    let helper = read_public(
        root,
        &root
            .join("modules/surge/head_expanse/github")
            .join(HELPER_SURGE_FILE),
    )?;
    let fixed: BTreeSet<_> = helper
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(" = ").map(|(key, _)| key))
        .collect();
    let names: Vec<_> = allow
        .iter()
        .map(String::as_str)
        .filter(|name| {
            !BIT18_COMPAT_HOSTS.contains(name)
                && !fixed.contains(name)
                && !ancestors(name)
                    .skip(1)
                    .any(|zone| fixed.contains(format!("*.{zone}").as_str()))
        })
        .collect();
    if names.is_empty() {
        return Err("No exact public compatibility hosts".into());
    }
    let mut selected = BTreeSet::new();
    for file in std::iter::once("ChinaDNS.list").chain(VENDORS.iter().map(|v| v.file)) {
        let list = read_public(root, &root.join("rulesets/AdBlockHelper").join(file))?;
        let entries: BTreeSet<_> = list.lines().filter(|l| l.starts_with("DOMAIN")).collect();
        if entries.is_empty() {
            return Err(format!("No DNS entries in {file}"));
        }
        for h in &names {
            if entries.contains(format!("DOMAIN,{h}").as_str())
                || ancestors(h).any(|s| entries.contains(format!("DOMAIN-SUFFIX,{s}").as_str()))
            {
                selected.insert((*h).to_owned());
            }
        }
    }
    Ok(selected)
}

// Only unconditional domain filters. An exception in one list does not veto another list.
fn hits<'a>(text: &str, names: &'a BTreeSet<String>) -> Option<BTreeSet<&'a str>> {
    let mut blocks = BTreeSet::new();
    let mut exceptions = BTreeSet::new();
    for line in text.lines().map(str::trim) {
        if let Some(host) = line.strip_prefix("@@||").and_then(|v| v.strip_suffix('^')) {
            exceptions.insert(host);
        } else if let Some(host) = line.strip_prefix("||").and_then(|v| v.strip_suffix('^')) {
            blocks.insert(host);
        }
    }
    if blocks.len() < 1000 {
        return None;
    }
    let matches = |set: &BTreeSet<&str>, host: &str| {
        ancestors(host).any(|zone| {
            set.contains(zone) || (zone != host && set.contains(format!("*.{zone}").as_str()))
        })
    };
    Some(
        names
            .iter()
            .map(String::as_str)
            .filter(|h| matches(&blocks, h) && !matches(&exceptions, h))
            .collect(),
    )
}

struct Requests {
    client: ureq::Agent,
    next: Instant,
    stop: Instant,
    count: usize,
}

impl Requests {
    fn open(
        &mut self,
        url: &str,
        dns: bool,
        seconds: u64,
        resume: Option<(u64, &str)>,
    ) -> Result<ureq::http::Response<ureq::Body>, &'static str> {
        if self.count >= SOURCES.len() + 2 * BATCH
            || self.next >= self.stop
            || Instant::now() >= self.stop
        {
            return Err("budget");
        }
        std::thread::sleep(self.next.saturating_duration_since(Instant::now()));
        self.count += 1;
        let mut request = self.client.get(url).header(
            "Accept",
            if dns {
                "application/dns-message"
            } else {
                "text/plain"
            },
        );
        if let Some((offset, etag)) = resume {
            request = request
                .header("Range", format!("bytes={offset}-"))
                .header("If-Match", etag);
        }
        let response = request
            .config()
            .max_redirects_will_error(false)
            .timeout_global(Some(
                Duration::from_secs(seconds)
                    .min(self.stop.saturating_duration_since(Instant::now())),
            ))
            .build()
            .call();
        self.next = Instant::now() + Duration::from_secs(2);
        let response = response.map_err(|e| match e {
            ureq::Error::Timeout(_) => "timeout",
            _ => "transport error",
        })?;
        match response.status().as_u16() {
            200 if resume.is_none() => {}
            206 if resume.is_some() => {}
            302 if url.starts_with("https://github.com/Potterli20/file/releases/download/") => {
                let next = response.headers().get("location").and_then(|v|v.to_str().ok())
                    .filter(|s|s.starts_with("https://release-assets.githubusercontent.com/github-production-release-asset/"))
                    .ok_or("unexpected redirect")?;
                return self.open(next, false, seconds, resume);
            }
            429 | 503 => {
                self.stop = Instant::now();
                return Err("backoff");
            }
            _ => return Err("HTTP error"),
        }
        if dns
            && response
                .headers()
                .get("content-type")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.split(';').next())
                != Some("application/dns-message")
        {
            return Err("unexpected content type");
        }
        Ok(response)
    }

    fn get(&mut self, url: &str, dns: bool) -> Result<Vec<u8>, &'static str> {
        self.open(url, dns, if dns { 5 } else { 20 }, None)?
            .body_mut()
            .with_config()
            .limit(if dns { 65535 } else { 16 * 1024 * 1024 })
            .read_to_vec()
            .map_err(|_| "read error")
    }
}

fn classify(bytes: &[u8], question: &Query) -> &'static str {
    let Some(message) = doh_response(bytes) else {
        return "invalid";
    };
    if message.queries[0] != *question {
        return "invalid";
    }
    match message.metadata.response_code {
        ResponseCode::NXDomain => return "NXDOMAIN",
        ResponseCode::NoError => {}
        _ => return "DNS error",
    }
    let mut owner = &question.name;
    let mut seen = BTreeSet::from([owner]);
    let mut result = "empty";
    for record in &message.answers {
        if record.name != *owner || record.dns_class != DNSClass::IN {
            return "invalid";
        }
        match &record.data {
            RData::CNAME(alias) if result == "empty" && seen.insert(&alias.0) => owner = &alias.0,
            RData::A(ip) => {
                let value = if ip.0.is_unspecified() {
                    "zero"
                } else if public_ip(ip.0.into()) {
                    "public"
                } else {
                    "non-public"
                };
                if result != "empty" && result != value {
                    return "mixed";
                }
                result = value;
            }
            _ => return "invalid",
        }
    }
    result
}

fn probe(req: &mut Requests, host: &str) -> Result<(&'static str, &'static str), String> {
    let name = Name::from_ascii(format!("{host}.")).map_err(|_| "Invalid DNS audit name")?;
    let mut message = Message::new(0, MessageType::Query, OpCode::Query);
    message.metadata.recursion_desired = true;
    message.add_query(Query::query(name, RecordType::A));
    let dns = URL_SAFE_NO_PAD.encode(message.to_vec().map_err(|_| "DNS encoding failed")?);
    let mut lookup = |resolver: &str| match req.get(&format!("{resolver}?dns={dns}"), true) {
        Ok(body) => classify(&body, &message.queries[0]),
        Err(reason) => reason,
    };
    let filtered = lookup(BIT18_DOH);
    let baseline = if filtered == "zero" {
        lookup(&format!("https://{ALIDNS_DOH_HOST}/dns-query"))
    } else {
        "not queried"
    };
    Ok((filtered, baseline))
}

pub(super) fn run(root: &Path, only: Option<&str>) -> Result<String, String> {
    let allow = protected(root)?;
    let names = scope(root, &allow)?;
    let mut report = format!(
        "### 18Bit compatibility audit\n\n{} exact Hub-protected hosts covered by Helper. A records only. Feed overlap is not a routing error; AliDNS is a comparison, not ground truth. No automatic exceptions.\n\n",
        names.len()
    );
    let mut req = Requests {
        client: ureq::Agent::config_builder()
            .max_redirects(0)
            .http_status_as_error(false)
            .build()
            .into(),
        next: Instant::now(),
        stop: Instant::now() + Duration::from_secs(255),
        count: 0,
    };
    let mut candidates = BTreeSet::new();
    let day = jiff::Timestamp::now().as_second().div_euclid(86400) as usize;
    let key = only.unwrap_or_else(|| potter::daily(day));
    if only.is_none() {
        for (label, url) in SOURCES {
            match req.get(url, false).and_then(|bytes| {
                let text = std::str::from_utf8(&bytes).map_err(|_| "invalid encoding")?;
                hits(text, &names).ok_or("invalid feed")
            }) {
                Ok(found) => {
                    report.push_str(&format!("- {label}: {} overlaps\n", found.len()));
                    candidates.extend(found);
                }
                Err(reason) => report.push_str(&format!("- {label}: incomplete ({reason})\n")),
            }
        }
    }
    let routing = matches!(key, "domestic" | "foreign");
    let compare = if routing {
        read_public(root, &root.join("rulesets/AdBlockHelper/ChinaDNS.list"))?
            .lines()
            .filter_map(|line| {
                line.strip_prefix("DOMAIN,")
                    .or_else(|| line.strip_prefix("DOMAIN-SUFFIX,"))
            })
            .map(str::to_owned)
            .collect()
    } else {
        allow
    };
    match potter::audit(&mut req, key, &compare) {
        Ok((rows, found)) => {
            let local = if routing {
                "ChinaDNS keys (name overlap only, no policy inference)"
            } else {
                "protected hosts"
            };
            report.push_str(&format!(
                "- Potterli20 {key}: {rows} rows, {} exact matches with {local}.",
                found.len()
            ));
            if matches!(key, "pro" | "lite" | "youtube") {
                let eligible = found
                    .into_iter()
                    .filter(|h| names.contains(*h))
                    .collect::<Vec<_>>();
                report.push_str(&format!(" {} eligible for 18Bit.", eligible.len()));
                if only.is_some() {
                    for host in &eligible {
                        report.push_str(&format!("\n- {host}"));
                    }
                }
                candidates.extend(eligible);
            } else if !routing {
                let corroborated = candidates.intersection(&found).count();
                if only.is_none() {
                    report.push_str(&format!(" {corroborated} also on today's review list."));
                }
            } else if key == "foreign" && only.is_some() {
                // Local review only: do not publish a copy of the upstream feed.
                for name in found {
                    report.push_str(&format!("\n- {name}"));
                }
            }
            report.push('\n');
        }
        Err(e) if only.is_some() => return Err(format!("Potterli20 {key}: {e}")),
        Err(e) => report.push_str(&format!("- Potterli20 {key}: incomplete ({e})\n")),
    }
    if only.is_some() {
        return Ok(report);
    }
    let hosts: Vec<_> = candidates.into_iter().collect();
    let batch = rotation(&hosts, day);
    report.push_str(&format!(
        "\n{} overlaps, {} selected.\n\n",
        hosts.len(),
        batch.len()
    ));
    for host in batch {
        let (filtered, baseline) = probe(&mut req, host)?;
        let verdict = match (filtered, baseline) {
            ("zero", "public") => "response differs; verify service before any exception",
            ("public", _) => "resolved",
            _ => "inconclusive",
        };
        report.push_str(&format!(
            "- {host}: 18Bit {filtered}; AliDNS {baseline}; {verdict}\n"
        ));
    }

    report.push_str(&format!(
        "\n{} HTTPS requests. No changes applied.\n",
        req.count
    ));
    Ok(report)
}

fn rotation<'a>(hosts: &[&'a str], day: usize) -> Vec<&'a str> {
    let size = hosts.len().min(BATCH);
    hosts
        .iter()
        .copied()
        .cycle()
        .skip(day * size % hosts.len().max(1))
        .take(size)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hickory_proto::rr::{Record, rdata::A};

    #[test]
    fn skip_hosts_already_on_dedicated_resolvers() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let names = scope(&root, &protected(&root).unwrap()).unwrap();
        assert!(!names.is_empty());
        assert!(!names.contains("mcdn.bilivideo.cn"));
        assert!(BIT18_COMPAT_HOSTS.iter().all(|host| !names.contains(*host)));
    }

    #[test]
    fn stop_before_sending_when_throttled_or_exhausted() {
        let now = Instant::now();
        let mut req = Requests {
            client: ureq::Agent::new_with_defaults(),
            next: now,
            stop: now,
            count: 0,
        };
        assert_eq!(req.get("invalid", true), Err("budget"));
        assert_eq!(req.count, 0);
        req.stop += Duration::from_secs(5);
        req.count = SOURCES.len() + 2 * BATCH;
        assert_eq!(req.get("invalid", true), Err("budget"));
    }

    #[test]
    fn feed_can_only_select_exact_local_hosts() {
        let names = BTreeSet::from([
            "ok.example.com".into(),
            "allow.example.com".into(),
            "example.com".into(),
            "ads.other.net".into(),
        ]);
        let mut feed =
            "||*.example.com^\n@@||allow.example.com^\n||evil.org^\n||ads.other.net^$third-party\n"
                .to_owned();
        assert_eq!(hits(&feed, &names), None);
        for i in 0..1000 {
            feed.push_str(&format!("||{i}.invalid^\n"));
        }
        assert_eq!(
            hits(&feed, &names),
            Some(BTreeSet::from(["ok.example.com"]))
        );
    }

    #[test]
    fn rotation_is_bounded_without_repeating_short_batches() {
        assert!(rotation(&[], 1).is_empty());
        assert_eq!(rotation(&["one"], 4), ["one"]);
        let hosts = ["a", "b", "c", "d", "e"];
        assert_eq!(rotation(&hosts, 0), ["a", "b", "c", "d"]);
        assert_eq!(rotation(&hosts, 1), ["e", "a", "b", "c"]);
    }

    #[test]
    fn only_verified_null_answers_trigger_comparison() {
        let name = Name::from_ascii("example.com.").unwrap();
        let q = Query::query(name.clone(), RecordType::A);
        let mut msg = Message::response(0, OpCode::Query);
        msg.add_query(q.clone());
        let check = |m: &Message| classify(&m.to_vec().unwrap(), &q);
        assert_eq!(check(&msg), "empty");
        msg.answers.push(Record::from_rdata(
            name.clone(),
            10,
            RData::A(A::new(0, 0, 0, 0)),
        ));
        assert_eq!(check(&msg), "zero");
        let mut trailing = msg.to_vec().unwrap();
        trailing.push(0);
        assert_eq!(classify(&trailing, &q), "invalid");
        msg.answers
            .push(Record::from_rdata(name, 10, RData::A(A::new(1, 1, 1, 1))));
        assert_eq!(check(&msg), "mixed");
        msg.answers.remove(0);
        assert_eq!(check(&msg), "public");
        msg.metadata.response_code = ResponseCode::NXDomain;
        assert_eq!(check(&msg), "NXDOMAIN");
        msg.metadata.truncation = true;
        assert_eq!(check(&msg), "invalid");
    }
}
