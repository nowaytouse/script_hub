mod phishing;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::error::Error;
use std::fmt;
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const USER_AGENT: &str = "ScriptHub-PROMAX/1.0";
const MIN_DOWNLOAD_CONCURRENCY: usize = 1;
const MAX_DOWNLOAD_CONCURRENCY: usize = 6;
const GITHUB_REQUEST_INTERVAL: Duration = Duration::from_millis(125);
const DEFAULT_RATE_LIMIT_DELAY: Duration = Duration::from_secs(60);
// Hard safety ceiling for malformed server headers; normal Retry-After values
// are otherwise honored in full and the batch deadline stops the current run.
const MAX_RATE_LIMIT_DELAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Debug, Clone)]
pub struct DownloadConfig {
    pub attempts: usize,
    pub timeout: Duration,
    pub batch_timeout: Duration,
    pub backoff: Duration,
    pub concurrency: usize,
    pub max_bytes: u64,
    pub max_total_bytes: u64,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self {
            attempts: 3,
            timeout: Duration::from_secs(60),
            batch_timeout: Duration::from_secs(10 * 60),
            backoff: Duration::from_secs(1),
            concurrency: 4,
            max_bytes: 64 * 1024 * 1024,
            max_total_bytes: 256 * 1024 * 1024,
        }
    }
}

pub struct Downloader {
    agent: ureq::Agent,
    config: DownloadConfig,
}

static ORIGIN_NOT_BEFORE: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());

#[derive(Debug, Default)]
pub struct DownloadBatch {
    pub contents: HashMap<String, String>,
    pub failures: Vec<DownloadFailure>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadFailure {
    pub url: String,
    pub error: String,
}

impl Downloader {
    pub fn new(config: DownloadConfig) -> Self {
        let agent_config = ureq::Agent::config_builder()
            .timeout_global(Some(config.timeout))
            .max_redirects(5)
            .http_status_as_error(false)
            .user_agent(USER_AGENT)
            .proxy(configured_proxy())
            .build();
        Self {
            agent: agent_config.into(),
            config,
        }
    }

    pub fn get(&self, url: &str) -> Result<String, DownloadError> {
        self.get_until(url, Some(Instant::now() + self.config.batch_timeout))
    }

    pub(super) fn get_without_redirects(&self, url: &str) -> Result<String, DownloadError> {
        self.get_candidates_authorized(
            url,
            &[url.to_string()],
            Some(Instant::now() + self.config.batch_timeout),
            None,
            false,
        )
    }

    /// Probe the published spelling, without credentials, mirror fallback, or a body download.
    pub(crate) fn public_script_status(&self, url: &str, deadline: Instant) -> Option<u16> {
        if !public_script_url(url) {
            return None;
        }
        let mut target = url.to_owned();
        for _ in 0..5 {
            if !self.wait_for_origin_slot(&target, Some(deadline)) {
                return None;
            }
            let timeout = self
                .config
                .timeout
                .min(deadline.checked_duration_since(Instant::now())?);
            let response = self
                .agent
                .get(&target)
                .config()
                .https_only(true)
                .max_redirects(0)
                .max_redirects_will_error(false)
                .timeout_global(Some(timeout))
                .build()
                .call()
                .ok()?;
            let status = response.status().as_u16();
            if response.status().is_redirection() {
                let location = response.headers().get("location")?.to_str().ok()?;
                let next = if target.starts_with("https://github.com/") && location.starts_with('/')
                {
                    format!("https://github.com{location}")
                } else {
                    location.to_owned()
                };
                // Release downloads redirect to GitHub's signed asset URL. Never forward it elsewhere.
                if !public_script_url(&next) && !(target.starts_with("https://github.com/") &&
                    next.starts_with("https://release-assets.githubusercontent.com/github-production-release-asset/")) {
                    return None;
                }
                target = next;
            } else {
                if let Some(delay) =
                    server_cooldown_delay(status, response.headers(), SystemTime::now(), 1)
                {
                    self.defer_origin(&target, delay);
                }
                return Some(status);
            }
        }
        None
    }

    pub(crate) fn get_github(&self, url: &str, token: &str) -> Result<String, DownloadError> {
        if !url.parse::<ureq::http::Uri>().ok().is_some_and(|uri| {
            uri.scheme_str() == Some("https")
                && uri
                    .authority()
                    .is_some_and(|host| host.as_str() == "api.github.com")
        }) || token.is_empty()
            || token.len() > 4096
            || !token
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        {
            return Err(DownloadError(
                "invalid GitHub API authorization target or token".into(),
            ));
        }
        self.get_candidates_authorized(
            url,
            &[url.to_string()],
            Some(Instant::now() + self.config.batch_timeout),
            Some(token),
            false,
        )
    }

    fn get_until(&self, url: &str, deadline: Option<Instant>) -> Result<String, DownloadError> {
        let fetch = |target: &str| {
            self.get_candidates_until(target, &download_candidates(target), deadline)
        };
        if url == super::browser_filter::PHISHING_DATABASE {
            return phishing::snapshot(self.config.max_bytes, fetch);
        }
        fetch(url)
    }

    fn get_candidates_until(
        &self,
        url: &str,
        candidates: &[String],
        deadline: Option<Instant>,
    ) -> Result<String, DownloadError> {
        self.get_candidates_authorized(url, candidates, deadline, None, true)
    }

    fn get_candidates_authorized(
        &self,
        url: &str,
        candidates: &[String],
        deadline: Option<Instant>,
        token: Option<&str>,
        redirects: bool,
    ) -> Result<String, DownloadError> {
        let attempts = self.config.attempts.max(1);
        let mut attempted_candidates = BTreeSet::new();
        let mut missing_candidates = BTreeSet::new();
        let mut deferred_candidates = BTreeSet::new();
        let mut last_error = None;
        let mut performed_attempts = 0;
        for attempt in 1..=attempts {
            let Some(candidate) = candidates
                .iter()
                .find(|candidate| {
                    !attempted_candidates.contains(candidate.as_str())
                        && !deferred_candidates.contains(candidate.as_str())
                })
                .or_else(|| {
                    candidates
                        .iter()
                        .cycle()
                        .skip((attempt - 1) % candidates.len().max(1))
                        .take(candidates.len())
                        .find(|candidate| {
                            !missing_candidates.contains(candidate.as_str())
                                && !deferred_candidates.contains(candidate.as_str())
                        })
                })
            else {
                break;
            };
            if candidate
                .parse::<ureq::http::Uri>()
                .ok()
                .and_then(|uri| {
                    uri.authority()
                        .map(|authority| authority.as_str().contains('@'))
                })
                .unwrap_or(false)
            {
                return Err(DownloadError(
                    "source URLs must not contain credentials".to_string(),
                ));
            }
            if !self.wait_for_origin_slot(candidate, deadline) {
                deferred_candidates.insert(candidate.as_str());
                last_error.get_or_insert_with(|| {
                    "batch deadline reached or origin cooldown exceeds remaining time".to_string()
                });
                continue;
            }
            let timeout = deadline
                .map(|deadline| deadline.saturating_duration_since(Instant::now()))
                .map(|remaining| remaining.min(self.config.timeout))
                .unwrap_or(self.config.timeout);
            if timeout.is_zero() {
                last_error = Some("batch deadline exceeded".to_string());
                break;
            }
            let mut delay_override = None;
            let mut retryable = true;
            attempted_candidates.insert(candidate.as_str());
            performed_attempts += 1;
            let request = self
                .agent
                .get(candidate)
                .config()
                .timeout_global(Some(timeout))
                .https_only(requires_https(candidate))
                // Credentials must never follow a source relocation or mirror.
                .max_redirects(if redirects && token.is_none() { 5 } else { 0 })
                .build();
            let request = if let Some(token) = token {
                request.header("Authorization", format!("Bearer {token}"))
            } else {
                request
            };
            match request.call() {
                Ok(mut response) if response.status().is_success() => {
                    match response
                        .body_mut()
                        .with_config()
                        .limit(self.config.max_bytes)
                        .read_to_string()
                    {
                        Ok(body) if valid_source_body(&body) => {
                            if sukka_list(url).is_some()
                                && let Err(reason) =
                                    crate::pipeline::helper_hosts::check_sukka(&body)
                            {
                                last_error =
                                    Some(format!("{}: {reason}", crate::redact_url(candidate)));
                            } else if let Some((_, title)) = ubo_feed(url)
                                && (body.lines().next() != Some(title)
                                    || !body.lines().any(|l| l.starts_with("||")))
                            {
                                last_error = Some("unexpected uBlock filter header".into());
                            } else {
                                return Ok(body);
                            }
                        }
                        Ok(_) => {
                            last_error = Some(format!(
                                "{}: empty source or HTML error response",
                                crate::redact_url(candidate)
                            ));
                        }
                        Err(error) => last_error = Some(error.to_string()),
                    }
                }
                Ok(response) => {
                    let status = response.status().as_u16();
                    retryable = status == 403
                        || status == 429
                        || status >= 500
                        || status == 404 && attempted_candidates.len() < candidates.len();
                    if status == 404 {
                        // A CDN miss may be stale; never repeat it, but try an independent mirror.
                        missing_candidates.insert(candidate.as_str());
                    }
                    if let Some(delay) = server_cooldown_delay(
                        status,
                        response.headers(),
                        SystemTime::now(),
                        attempt,
                    ) {
                        self.defer_origin(candidate, delay);
                        delay_override = Some(Duration::ZERO);
                    }
                    last_error = Some(format!(
                        "{}: http status {status}",
                        crate::redact_url(candidate)
                    ));
                }
                Err(error) => {
                    last_error = Some(format!(
                        "{}: {}",
                        crate::redact_url(candidate),
                        error
                            .to_string()
                            .replace(candidate.as_str(), &crate::redact_url(candidate))
                    ))
                }
            }

            if !retryable || missing_candidates.len() == candidates.len() {
                break;
            }
            if attempt < attempts {
                let delay = delay_override
                    .unwrap_or_else(|| self.config.backoff.saturating_mul(attempt as u32));
                let delay = deadline
                    .map(|deadline| delay.min(deadline.saturating_duration_since(Instant::now())))
                    .unwrap_or(delay);
                if !delay.is_zero() {
                    thread::sleep(delay);
                }
            }
        }

        Err(DownloadError(format!(
            "failed to download {} after {performed_attempts} attempt(s): {}",
            crate::redact_url(url),
            last_error.unwrap_or_else(|| "unknown download error".to_string())
        )))
    }

    pub fn download_many<I, S>(&self, urls: I) -> DownloadBatch
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let urls: BTreeSet<String> = urls
            .into_iter()
            .map(|url| url.as_ref().to_string())
            .collect();
        if urls.is_empty() {
            return DownloadBatch::default();
        }
        let mut requested_concurrency = std::env::var("SCRIPTHUB_DOWNLOAD_CONCURRENCY")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(self.config.concurrency);
        requested_concurrency = bounded_concurrency(requested_concurrency, urls.len());

        let url_count = urls.len();
        let results_per_worker = url_count.div_ceil(requested_concurrency);
        let queue = Mutex::new(VecDeque::from_iter(urls));
        let results = Mutex::new(Vec::with_capacity(url_count));
        let remaining_bytes = Mutex::new(self.config.max_total_bytes);
        let deadline = Instant::now() + self.config.batch_timeout;
        thread::scope(|scope| {
            for _ in 0..requested_concurrency {
                scope.spawn(|| {
                    let mut worker_results = Vec::with_capacity(results_per_worker);
                    loop {
                        if Instant::now() >= deadline {
                            break;
                        }
                        let Some(url) = queue.lock().expect("download queue poisoned").pop_front()
                        else {
                            break;
                        };
                        let result = self.get_until(&url, Some(deadline)).and_then(|content| {
                            let mut remaining = remaining_bytes
                                .lock()
                                .expect("download byte budget poisoned");
                            let size = content.len() as u64;
                            if size > *remaining {
                                Err(DownloadError(format!(
                                    "download batch exceeds {} bytes",
                                    self.config.max_total_bytes
                                )))
                            } else {
                                *remaining -= size;
                                Ok(content)
                            }
                        });
                        worker_results.push((url, result));
                    }
                    results
                        .lock()
                        .expect("download results poisoned")
                        .extend(worker_results);
                });
            }
        });

        let mut results = results.into_inner().expect("download results poisoned");
        results.extend(
            queue
                .into_inner()
                .expect("download queue poisoned")
                .into_iter()
                .map(|url| {
                    (
                        url,
                        Err(DownloadError(
                            "download batch deadline exceeded".to_string(),
                        )),
                    )
                }),
        );
        let success_count = results.iter().filter(|(_, result)| result.is_ok()).count();
        let mut batch = DownloadBatch {
            contents: HashMap::with_capacity(success_count),
            failures: Vec::with_capacity(results.len() - success_count),
        };
        for (url, result) in results {
            match result {
                Ok(content) => {
                    batch.contents.insert(url, content);
                }
                Err(error) => batch.failures.push(DownloadFailure {
                    url,
                    error: error.to_string(),
                }),
            }
        }
        batch.failures.sort_unstable_by(|a, b| a.url.cmp(&b.url));
        batch
    }

    fn wait_for_origin_slot(&self, url: &str, deadline: Option<Instant>) -> bool {
        let Some(origin) = origin_key(url) else {
            return deadline.is_none_or(|deadline| Instant::now() < deadline);
        };
        let github = is_github_url(url);
        loop {
            let wait = {
                let mut not_before = ORIGIN_NOT_BEFORE.lock().expect("origin rate gate poisoned");
                let now = Instant::now();
                if deadline.is_some_and(|deadline| now >= deadline) {
                    return false;
                }
                not_before.retain(|_, next| *next > now);
                if let Some(next) = not_before.get(&origin).copied().filter(|next| *next > now) {
                    if deadline.is_some_and(|deadline| next >= deadline) {
                        return false;
                    }
                    next.duration_since(now)
                } else if github {
                    not_before.insert(origin.clone(), now + GITHUB_REQUEST_INTERVAL);
                    return true;
                } else {
                    return true;
                }
            };
            let wait = deadline
                .map(|deadline| wait.min(deadline.saturating_duration_since(Instant::now())))
                .unwrap_or(wait);
            if wait.is_zero() {
                return false;
            }
            thread::sleep(wait);
        }
    }

    fn defer_origin(&self, url: &str, delay: Duration) {
        let Some(origin) = origin_key(url) else {
            return;
        };
        let target = Instant::now() + delay.min(MAX_RATE_LIMIT_DELAY);
        let mut not_before = ORIGIN_NOT_BEFORE.lock().expect("origin rate gate poisoned");
        if not_before
            .get(&origin)
            .is_none_or(|current| *current < target)
        {
            not_before.insert(origin, target);
        }
    }
}

fn valid_source_body(body: &str) -> bool {
    let body = body.trim_matches(|ch: char| ch.is_whitespace() || ch == '\u{feff}');
    !body.is_empty()
        && !["<!doctype html", "<html"].iter().any(|prefix| {
            body.get(..prefix.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        })
}

fn rate_limit_delay(headers: &ureq::http::HeaderMap, now: SystemTime, attempt: usize) -> Duration {
    let retry_after = headers
        .get("retry-after")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| {
            value
                .trim()
                .parse::<u64>()
                .ok()
                .map(Duration::from_secs)
                .or_else(|| {
                    let timestamp = crate::parse_http_date(value.trim())?.as_second();
                    let timestamp = u64::try_from(timestamp).ok()?;
                    let retry_at = UNIX_EPOCH.checked_add(Duration::from_secs(timestamp))?;
                    Some(retry_at.duration_since(now).unwrap_or(Duration::ZERO))
                })
        });
    let reset_delay = || {
        if headers.get("x-ratelimit-remaining")?.to_str().ok()?.trim() != "0" {
            return None;
        }
        let reset = headers
            .get("x-ratelimit-reset")?
            .to_str()
            .ok()?
            .parse::<u64>()
            .ok()?;
        let now = now.duration_since(UNIX_EPOCH).ok()?.as_secs();
        Some(Duration::from_secs(reset.saturating_sub(now)))
    };
    retry_after
        .or_else(reset_delay)
        .unwrap_or_else(|| {
            let exponent = attempt.saturating_sub(1).min(31) as u32;
            DEFAULT_RATE_LIMIT_DELAY.saturating_mul(2_u32.saturating_pow(exponent))
        })
        .min(MAX_RATE_LIMIT_DELAY)
}

fn server_cooldown_delay(
    status: u16,
    headers: &ureq::http::HeaderMap,
    now: SystemTime,
    attempt: usize,
) -> Option<Duration> {
    (status == 403 || status == 429 || status == 503 && headers.get("retry-after").is_some())
        .then(|| rate_limit_delay(headers, now, attempt))
}

fn origin_key(url: &str) -> Option<String> {
    // The GitHub API, raw content and CDNs have independent rate limits.
    let uri = url.parse::<ureq::http::Uri>().ok()?;
    let scheme = uri.scheme_str()?;
    let host = uri.host()?;
    let port = uri.port_u16().or(match scheme {
        "http" => Some(80),
        "https" => Some(443),
        _ => None,
    })?;
    Some(format!(
        "{}://{}:{port}",
        scheme.to_ascii_lowercase(),
        host.to_ascii_lowercase()
    ))
}

fn requires_https(url: &str) -> bool {
    url.parse::<ureq::http::Uri>()
        .ok()
        .and_then(|uri| {
            uri.scheme_str()
                .map(|scheme| scheme.eq_ignore_ascii_case("https"))
        })
        .unwrap_or(false)
}

fn configured_proxy() -> Option<ureq::Proxy> {
    let value = |names: &[&str]| names.iter().find_map(|name| std::env::var(name).ok());
    proxy_from_values(
        value(&["HTTPS_PROXY", "https_proxy"]).as_deref(),
        value(&["HTTP_PROXY", "http_proxy"]).as_deref(),
        value(&["ALL_PROXY", "all_proxy"]).as_deref(),
        value(&["NO_PROXY", "no_proxy"]).as_deref(),
    )
    .or_else(ureq::Proxy::try_from_env)
}

fn proxy_from_values(
    https: Option<&str>,
    http: Option<&str>,
    all: Option<&str>,
    no_proxy: Option<&str>,
) -> Option<ureq::Proxy> {
    let proxy = [https, http, all]
        .into_iter()
        .flatten()
        .find_map(|value| ureq::Proxy::new(value).ok())?;
    let protocol = match proxy.protocol() {
        ureq::ProxyProtocol::Socks4 => ureq::ProxyProtocol::Socks4A,
        ureq::ProxyProtocol::Socks5 => ureq::ProxyProtocol::Socks5h,
        protocol => protocol,
    };
    let mut builder = ureq::Proxy::builder(protocol)
        .host(proxy.host())
        .port(proxy.port())
        .resolve_target(false);
    if let Some(username) = proxy.username() {
        builder = builder.username(username);
    }
    if let Some(password) = proxy.password() {
        builder = builder.password(password);
    }
    for expression in no_proxy.into_iter().flat_map(|value| value.split(',')) {
        builder = builder.no_proxy(expression.trim());
    }
    builder.build().ok().or(Some(proxy))
}

const UBO_PAGES: &str = "https://ublockorigin.github.io/uAssetsCDN/filters/";

fn ubo_feed(url: &str) -> Option<(&str, &'static str)> {
    let file = url.strip_prefix(UBO_PAGES)?;
    let title = match file {
        "privacy.min.txt" => "! Title: uBlock filters – Privacy",
        "badware.min.txt" => "! Title: uBlock filters – Badware risks",
        _ => return None,
    };
    Some((file, title))
}

fn sukka_list(url: &str) -> Option<&str> {
    let path = url.strip_prefix("https://ruleset.skk.moe/List/")?;
    let (kind, file) = path.split_once('/')?;
    let name = file.strip_suffix(".conf")?;
    (matches!(kind, "domainset" | "ip" | "non_ip")
        && !name.is_empty()
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_')))
    .then_some(path)
}

pub(crate) fn download_candidates(url: &str) -> Vec<String> {
    let mut candidates = vec![url.to_string()];
    // Authenticated/signed URLs must never be forwarded to a different mirror.
    if url.contains(['?', '#'])
        || url
            .parse::<ureq::http::Uri>()
            .ok()
            .and_then(|uri| {
                uri.authority()
                    .map(|authority| authority.as_str().contains('@'))
            })
            .unwrap_or(false)
    {
        return candidates;
    }
    // Same publisher and file as Pages. Keep the canonical URL as the
    // provenance key for source-specific filtering and safety checks.
    if let Some(path) = sukka_list(url) {
        candidates.push(format!(
            "https://raw.githubusercontent.com/SukkaLab/ruleset.skk.moe/master/List/{path}"
        ));
    }
    if let Some((file, _)) = ubo_feed(url) {
        candidates.push(format!(
            "https://raw.githubusercontent.com/uBlockOrigin/uAssetsCDN/main/filters/{file}"
        ));
    }
    if url == "https://adguardteam.github.io/AdGuardSDNSFilter/Filters/filter.txt" {
        candidates.push("https://raw.githubusercontent.com/AdguardTeam/AdGuardSDNSFilter/gh-pages/Filters/filter.txt".into());
    }
    if let Some(name) =
        url.strip_prefix("https://gitlab.com/hagezi/mirror/-/raw/main/dns-blocklists/adblock/")
        && matches!(name, "tif.medium.txt" | "ultimate.txt")
    {
        // Only the publisher's two known identical feeds may cross this host boundary.
        candidates.push(format!(
            "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/adblock/{name}"
        ));
    } else if let Some(rest) = url.strip_prefix("https://raw.githubusercontent.com/") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() >= 4 {
            let (reference, path_start) = if parts.get(2..4) == Some(&["refs", "heads"]) {
                (parts.get(4).copied(), 5)
            } else {
                (parts.get(2).copied(), 3)
            };
            if let Some(reference) = reference.filter(|_| parts.len() > path_start) {
                candidates.push(format!(
                    "https://cdn.jsdelivr.net/gh/{}/{}@{}/{}",
                    parts[0],
                    parts[1],
                    reference,
                    parts[path_start..].join("/")
                ));
            }
        }
    } else if let Some(rest) = url.strip_prefix("https://cdn.jsdelivr.net/gh/")
        && let Some((owner, rest)) = rest.split_once('/')
        && let Some((repository_ref, path)) = rest.split_once('/')
        && let Some((repository, reference)) = repository_ref.rsplit_once('@')
    {
        let raw =
            format!("https://raw.githubusercontent.com/{owner}/{repository}/{reference}/{path}");
        // Branch-based subscriptions should see the publisher's current file first.
        // Do not reinterpret CDN selectors, tags, or immutable versions as branches.
        if matches!(
            reference,
            "main" | "master" | "release" | "meta" | "gh-pages"
        ) {
            candidates.insert(0, raw);
        } else {
            candidates.push(raw);
        }
    }
    candidates
}

fn is_github_url(url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else {
        return false;
    };
    let Some(host) = uri.host() else {
        return false;
    };
    let host = host.to_ascii_lowercase();
    host == "github.com"
        || host.ends_with(".github.com")
        || host == "githubusercontent.com"
        || host.ends_with(".githubusercontent.com")
        || host == "github.io"
        || host.ends_with(".github.io")
        || host == "cdn.jsdelivr.net" && uri.path().starts_with("/gh/")
}

/// Only unauthenticated GitHub files, release assets and their jsDelivr equivalents are probed.
pub(crate) fn public_script_url(url: &str) -> bool {
    let Some((host, path)) = url
        .strip_prefix("https://")
        .and_then(|rest| rest.split_once('/'))
    else {
        return false;
    };
    if ["github_pat_", "ghp_", "gho_", "ghu_", "ghs_", "ghr_"]
        .iter()
        .any(|prefix| path.contains(prefix))
    {
        return false;
    }
    let parts: Vec<_> = path.split('/').collect();
    if !parts.iter().all(|part| {
        !matches!(*part, "" | "." | "..")
            && part
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'@' | b'-' | b'+'))
    }) || ![".js", ".mjs", ".json"]
        .iter()
        .any(|ext| path.ends_with(ext))
    {
        return false;
    }
    match host {
        "raw.githubusercontent.com" => parts.len() >= 4,
        "cdn.jsdelivr.net" => {
            matches!(parts.as_slice(), ["gh", _, repo_ref, _, ..] if repo_ref.contains('@'))
        }
        "github.com" => matches!(
            parts.as_slice(),
            [_, _, "releases", "latest", "download", _] | [_, _, "releases", "download", _, _]
        ),
        _ => false,
    }
}

fn bounded_concurrency(configured: usize, jobs: usize) -> usize {
    configured
        .clamp(MIN_DOWNLOAD_CONCURRENCY, MAX_DOWNLOAD_CONCURRENCY)
        .min(jobs.max(1))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DownloadError(String);

impl fmt::Display for DownloadError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl Error for DownloadError {}

#[cfg(test)]
mod tests {
    use super::{
        DownloadConfig, Downloader, ORIGIN_NOT_BEFORE, bounded_concurrency, download_candidates,
        is_github_url, origin_key, proxy_from_values, rate_limit_delay, requires_https,
        server_cooldown_delay, valid_source_body,
    };
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, UNIX_EPOCH};

    fn serve_once(status: &str, body: &str) -> (String, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let status = status.to_string();
        let body = body.to_string();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = [0_u8; 1024];
            let _ = stream.read(&mut request);
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        (format!("http://{address}/rules.list"), server)
    }

    #[test]
    fn github_authorization_rejects_other_origins_and_invalid_tokens_before_connecting() {
        let downloader = Downloader::new(DownloadConfig::default());
        let token = "unit_test_github_token";
        for url in [
            "http://api.github.com/repos/example",
            "https://api.github.com.evil.test/repos/example",
            "https://api.github.com@evil.test/repos/example",
            "https://api.github.com:8443/repos/example",
            "https://raw.githubusercontent.com/example/list",
        ] {
            let error = downloader.get_github(url, token).unwrap_err().to_string();
            assert!(!error.contains(token));
        }
        for token in ["", "invalid token", "bad\r\nheader"] {
            assert!(
                downloader
                    .get_github("https://api.github.com/repos/example", token)
                    .is_err()
            );
        }
    }

    #[test]
    fn authenticated_download_does_not_forward_credentials_on_redirects() {
        let target = TcpListener::bind("127.0.0.1:0").unwrap();
        target.set_nonblocking(true).unwrap();
        let redirect = format!("http://{}/other", target.local_addr().unwrap());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/source", listener.local_addr().unwrap());
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") && request.len() < 4096 {
                let mut byte = [0];
                stream.read_exact(&mut byte).unwrap();
                request.extend(byte);
            }
            write!(stream, "HTTP/1.1 302 Found\r\nLocation: {redirect}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
            String::from_utf8(request).unwrap()
        });
        let token = "unit_test_github_token";
        let downloader = Downloader::new(DownloadConfig {
            attempts: 1,
            ..DownloadConfig::default()
        });
        let error = downloader
            .get_candidates_authorized(&url, std::slice::from_ref(&url), None, Some(token), false)
            .unwrap_err();
        assert!(!error.to_string().contains(token));
        assert!(
            server
                .join()
                .unwrap()
                .to_ascii_lowercase()
                .contains("authorization: bearer unit_test_github_token\r\n")
        );
        assert_eq!(
            target.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    fn serve_socks5_once(body: &str) -> (String, JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let body = body.to_string();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut greeting = [0_u8; 2];
            stream.read_exact(&mut greeting).unwrap();
            let mut methods = vec![0_u8; greeting[1] as usize];
            stream.read_exact(&mut methods).unwrap();
            stream.write_all(&[5, 0]).unwrap();

            let mut request = [0_u8; 4];
            stream.read_exact(&mut request).unwrap();
            let address_len = match request[3] {
                1 => 4,
                3 => {
                    let mut length = [0_u8; 1];
                    stream.read_exact(&mut length).unwrap();
                    length[0] as usize
                }
                4 => 16,
                other => panic!("unexpected SOCKS address type {other}"),
            };
            let mut target = vec![0_u8; address_len + 2];
            stream.read_exact(&mut target).unwrap();
            stream.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0]).unwrap();

            let mut http_request = [0_u8; 1024];
            let _ = stream.read(&mut http_request);
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        (format!("socks5://{address}"), server)
    }

    fn test_config(max_bytes: u64) -> DownloadConfig {
        DownloadConfig {
            attempts: 1,
            timeout: Duration::from_secs(2),
            batch_timeout: Duration::from_secs(5),
            backoff: Duration::ZERO,
            concurrency: 4,
            max_bytes,
            max_total_bytes: 1024,
        }
    }

    #[test]
    fn downloader_reads_bounded_http_source() {
        let (url, server) = serve_once("200 OK", "DOMAIN,ads.example.com");
        let result = Downloader::new(test_config(1024)).get(&url).unwrap();
        server.join().unwrap();

        assert_eq!(result, "DOMAIN,ads.example.com");
    }

    #[test]
    fn downloader_rejects_html_served_with_success_status() {
        let (url, server) =
            serve_once("200 OK", "\u{feff} <!DOCTYPE HTML><html>Unavailable</html>");
        let result = Downloader::new(test_config(1024)).get(&url);
        server.join().unwrap();

        assert!(
            result
                .unwrap_err()
                .to_string()
                .contains("HTML error response")
        );
        assert!(!valid_source_body(" \r\n"));
        assert!(!valid_source_body(" \u{feff}<!DOCTYPE html>"));
        assert!(valid_source_body(
            "# upstream header\nDOMAIN,ads.example.com"
        ));
    }

    #[test]
    fn permanent_http_failure_reports_the_actual_attempt_count() {
        let (url, server) = serve_once("404 Not Found", "Not Found");
        let mut config = test_config(1024);
        config.attempts = 3;
        let result = Downloader::new(config).get(&url);
        server.join().unwrap();

        let message = result.unwrap_err().to_string();
        assert!(message.contains("after 1 attempt(s)"));
        assert!(message.contains("http status 404"));
    }

    #[test]
    fn missing_source_tries_its_independent_mirror() {
        let (url, origin) = serve_once("404 Not Found", "Not Found");
        let (mirror_url, mirror) = serve_once("200 OK", "DOMAIN,ads.example.com");
        let mut config = test_config(1024);
        config.attempts = 3;
        let result =
            Downloader::new(config).get_candidates_until(&url, &[url.clone(), mirror_url], None);

        assert_eq!(result.unwrap(), "DOMAIN,ads.example.com");
        origin.join().unwrap();
        mirror.join().unwrap();
    }

    #[test]
    fn missing_source_and_mirror_are_each_requested_only_once() {
        let (url, origin) = serve_once("404 Not Found", "Not Found");
        let (mirror_url, mirror) = serve_once("404 Not Found", "Not Found");
        let mut config = test_config(1024);
        config.attempts = 3;
        let result = Downloader::new(config).get_candidates_until(
            &url,
            &[url.clone(), mirror_url.clone()],
            None,
        );

        let message = result.unwrap_err().to_string();
        assert!(message.contains("after 2 attempt(s)"), "{message}");
        assert!(message.contains(&format!("{mirror_url}: http status 404")));
        origin.join().unwrap();
        mirror.join().unwrap();
    }

    #[test]
    fn missing_mirror_does_not_retry_an_already_attempted_source() {
        let (url, origin) = serve_once("503 Service Unavailable", "Unavailable");
        let (mirror_url, mirror) = serve_once("404 Not Found", "Not Found");
        let mut config = test_config(1024);
        config.attempts = 3;
        let result =
            Downloader::new(config).get_candidates_until(&url, &[url.clone(), mirror_url], None);

        let message = result.unwrap_err().to_string();
        assert!(message.contains("after 2 attempt(s)"), "{message}");
        assert!(message.contains("http status 404"));
        origin.join().unwrap();
        mirror.join().unwrap();
    }

    #[test]
    fn github_rate_gate_matches_the_authority_instead_of_paths() {
        assert!(is_github_url(
            "https://raw.githubusercontent.com/owner/repo/main/a.list"
        ));
        assert!(is_github_url("https://API.GITHUB.COM/repos/owner/repo"));
        assert!(is_github_url(
            "https://cdn.jsdelivr.net/gh/owner/repo@main/a.list"
        ));
        assert!(!is_github_url("https://example.test/github.com/a.list"));
        assert!(!is_github_url("https://github.com.example.test/a.list"));
        assert!(!is_github_url("https://cdn.jsdelivr.net/npm/package"));
    }

    #[test]
    fn https_only_is_required_for_https_request_uris() {
        assert!(requires_https("https://example.test/rules.list"));
        assert!(requires_https("HTTPS://example.test/rules.list"));
        assert!(!requires_https("http://127.0.0.1/rules.list"));
    }

    #[test]
    fn rate_limit_wait_honors_server_dates_and_exhausted_primary_limits() {
        let now = UNIX_EPOCH + Duration::from_secs(1_445_412_480);
        let mut headers = ureq::http::HeaderMap::new();
        headers.insert(
            "retry-after",
            "Wed, 21 Oct 2015 07:29:00 GMT".parse().unwrap(),
        );
        assert_eq!(rate_limit_delay(&headers, now, 1), Duration::from_secs(60));
        headers.insert("retry-after", "15".parse().unwrap());
        assert_eq!(rate_limit_delay(&headers, now, 1), Duration::from_secs(15));
        headers.remove("retry-after");
        headers.insert("x-ratelimit-remaining", "10".parse().unwrap());
        headers.insert("x-ratelimit-reset", "1445413000".parse().unwrap());
        assert_eq!(rate_limit_delay(&headers, now, 1), Duration::from_secs(60));
        headers.insert("x-ratelimit-remaining", "0".parse().unwrap());
        assert_eq!(rate_limit_delay(&headers, now, 1), Duration::from_secs(520));
    }

    #[test]
    fn rate_limit_default_is_bounded_and_increases_between_attempts() {
        let headers = ureq::http::HeaderMap::new();
        assert_eq!(
            rate_limit_delay(&headers, UNIX_EPOCH, 1),
            Duration::from_secs(60)
        );
        assert_eq!(
            rate_limit_delay(&headers, UNIX_EPOCH, 2),
            Duration::from_secs(120)
        );
        assert_eq!(
            rate_limit_delay(&headers, UNIX_EPOCH, usize::MAX),
            Duration::from_secs(86400)
        );
    }

    #[test]
    fn service_unavailable_retry_after_is_honored_without_changing_other_503_backoff() {
        let mut headers = ureq::http::HeaderMap::new();
        headers.insert("retry-after", "15".parse().unwrap());

        assert_eq!(
            server_cooldown_delay(503, &headers, UNIX_EPOCH, 1),
            Some(Duration::from_secs(15))
        );
        assert_eq!(
            server_cooldown_delay(503, &ureq::http::HeaderMap::new(), UNIX_EPOCH, 1),
            None
        );
        assert_eq!(server_cooldown_delay(500, &headers, UNIX_EPOCH, 1), None);
    }

    #[test]
    fn source_credentials_are_rejected_without_exposing_them() {
        let error = Downloader::new(test_config(1024))
            .get("https://user:private@example.test/rules?token=secret")
            .unwrap_err()
            .to_string();
        assert_eq!(error, "source URLs must not contain credentials");
    }

    #[test]
    fn sensitive_source_queries_are_not_mirrored_or_reported_in_errors() {
        let signed = "https://raw.githubusercontent.com/owner/repo/main/rules.list?token=secret";
        assert_eq!(download_candidates(signed), vec![signed.to_string()]);
        let (url, server) = serve_once("404 Not Found", "missing");
        let url = format!("{url}?token=secret#private");
        let error = Downloader::new(test_config(1024))
            .get(&url)
            .unwrap_err()
            .to_string();
        server.join().unwrap();
        assert!(
            !error.contains("secret") && !error.contains("private"),
            "{error}"
        );
        assert!(error.contains("404"), "{error}");
    }

    #[test]
    fn https_only_transport_refuses_plaintext_before_connecting() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/rules.list", listener.local_addr().unwrap());
        let result = ureq::Agent::new_with_defaults()
            .get(url)
            .config()
            .https_only(true)
            .build()
            .call();
        assert!(result.is_err());
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }

    #[test]
    fn github_cooldown_is_shared_between_downloader_instances() {
        let url = "https://raw.githubusercontent.com/owner/repo/main/rules.list";
        let key = origin_key(url).unwrap();
        let downloader = Downloader::new(test_config(1024));
        downloader.defer_origin(url, Duration::from_secs(30));
        let another_downloader = Downloader::new(test_config(1024));

        assert!(!another_downloader.wait_for_origin_slot(
            url,
            Some(std::time::Instant::now() + Duration::from_millis(1))
        ));
        ORIGIN_NOT_BEFORE.lock().unwrap().remove(&key);
    }

    #[test]
    fn github_api_cooldown_does_not_block_public_assets() {
        let api = "https://api.github.com/repos/owner/repo/contents/rules.list";
        let raw = "https://raw.githubusercontent.com/owner/repo/main/rules.list";
        let cdn = "https://cdn.jsdelivr.net/gh/owner/repo@main/rules.list";
        let downloader = Downloader::new(test_config(1024));
        downloader.defer_origin(api, Duration::from_secs(30));
        let deadline = || Some(std::time::Instant::now() + Duration::from_millis(5));
        let allowed = [api, raw, cdn].map(|url| downloader.wait_for_origin_slot(url, deadline()));
        let mut gate = ORIGIN_NOT_BEFORE.lock().unwrap();
        for url in [api, raw, cdn] {
            gate.remove(&origin_key(url).unwrap());
        }
        assert_eq!(allowed, [false, true, true]);
    }

    #[test]
    fn non_github_cooldown_blocks_same_origin_only_within_deadline() {
        let url = "https://origin.example:8443/rules.list";
        let another_path = "https://origin.example:8443/other.list";
        let independent_origin = "https://other.example:8443/rules.list";
        let key = origin_key(url).unwrap();
        let downloader = Downloader::new(test_config(1024));
        downloader.defer_origin(url, Duration::from_secs(30));
        let another_downloader = Downloader::new(test_config(1024));

        assert!(!another_downloader.wait_for_origin_slot(
            another_path,
            Some(std::time::Instant::now() + Duration::from_millis(1))
        ));
        assert!(another_downloader.wait_for_origin_slot(independent_origin, None));
        ORIGIN_NOT_BEFORE.lock().unwrap().remove(&key);
    }

    #[test]
    fn socks_proxy_feature_routes_requests() {
        let (proxy, server) = serve_socks5_once("proxied");
        let config = ureq::Agent::config_builder()
            .proxy(Some(ureq::Proxy::new(&proxy).unwrap()))
            .timeout_global(Some(Duration::from_secs(2)))
            .build();
        let mut response = ureq::Agent::new_with_config(config)
            .get("http://127.0.0.1:9/rules.list")
            .call()
            .unwrap();
        let body = response.body_mut().read_to_string().unwrap();
        server.join().unwrap();

        assert_eq!(body, "proxied");
    }

    #[test]
    fn https_proxy_precedes_socks_fallback_and_preserves_no_proxy() {
        let proxy = proxy_from_values(
            Some("http://127.0.0.1:6152"),
            None,
            Some("socks5://127.0.0.1:6153"),
            Some("localhost,127.0.0.1"),
        )
        .unwrap();
        let localhost = "http://localhost/rules.list".parse().unwrap();

        assert_eq!(proxy.protocol(), ureq::ProxyProtocol::Http);
        assert_eq!(proxy.port(), 6152);
        assert!(proxy.is_no_proxy(&localhost));

        let socks = proxy_from_values(None, None, Some("socks5://127.0.0.1:6153"), None).unwrap();
        assert_eq!(socks.protocol(), ureq::ProxyProtocol::Socks5h);
        assert!(!socks.resolve_target());
    }

    #[test]
    fn downloader_rejects_oversized_source() {
        let (url, server) = serve_once("200 OK", &"x".repeat(65));
        let result = Downloader::new(test_config(64)).get(&url);
        server.join().unwrap();

        assert!(result.is_err());
    }

    #[test]
    fn downloader_deduplicates_urls_and_collects_results() {
        let (url, server) = serve_once("200 OK", "DOMAIN,ads.example.com");
        let batch = Downloader::new(test_config(1024)).download_many([url.clone(), url.clone()]);
        server.join().unwrap();

        assert!(batch.failures.is_empty());
        assert_eq!(batch.contents.len(), 1);
        assert_eq!(batch.contents.get(&url).unwrap(), "DOMAIN,ads.example.com");
    }

    #[test]
    fn downloader_enforces_total_budget_before_retaining_all_bodies() {
        let (first_url, first_server) = serve_once("200 OK", "0123456789");
        let (second_url, second_server) = serve_once("200 OK", "abcdefghij");
        let mut config = test_config(64);
        config.max_total_bytes = 15;
        let batch = Downloader::new(config).download_many([first_url, second_url]);
        first_server.join().unwrap();
        second_server.join().unwrap();

        assert_eq!(batch.contents.len(), 1);
        assert_eq!(batch.failures.len(), 1);
    }

    #[test]
    fn downloader_reports_every_url_when_deadline_expires_before_workers_start() {
        let mut config = test_config(1024);
        config.batch_timeout = Duration::ZERO;
        let urls = [
            "http://127.0.0.1:9/first.list",
            "http://127.0.0.1:9/second.list",
        ];

        let batch = Downloader::new(config).download_many(urls);

        assert!(
            batch
                .failures
                .iter()
                .map(|failure| failure.url.as_str())
                .eq(urls)
        );
        let empty = Downloader::new(test_config(1024)).download_many(Vec::<String>::new());
        assert!(empty.contents.is_empty() && empty.failures.is_empty());
    }

    #[test]
    fn hagezi_gitlab_feeds_have_exact_official_github_fallbacks() {
        for name in ["tif.medium.txt", "ultimate.txt"] {
            let original = format!(
                "https://gitlab.com/hagezi/mirror/-/raw/main/dns-blocklists/adblock/{name}"
            );
            assert_eq!(
                download_candidates(&original),
                [
                    original.clone(),
                    format!(
                        "https://raw.githubusercontent.com/hagezi/dns-blocklists/main/adblock/{name}"
                    ),
                ]
            );
            for untrusted in [
                original.replace("gitlab.com/", "gitlab.com.example/"),
                original.replace("/hagezi/", "/other/"),
                format!("{original}?token=secret"),
                format!("{original}#fragment"),
                format!("{original}/extra"),
            ] {
                assert_eq!(download_candidates(&untrusted), [untrusted]);
            }
        }
    }

    #[test]
    fn public_rule_mirrors_are_scoped_and_do_not_accept_partial_sukka_lists() {
        let url = "https://ruleset.skk.moe/List/domainset/reject.conf";
        let full = "# Size: 1\nexample.org\n### EOF ###";
        let (partial, _) = serve_once("200 OK", "# Size: 2\nexample.org\n### EOF ###");
        let (backup, server) = serve_once("200 OK", full);
        let mut config = test_config(1024);
        config.attempts = 2;
        assert_eq!(
            Downloader::new(config)
                .get_candidates_until(url, &[partial, backup], None)
                .unwrap(),
            full
        );
        server.join().unwrap();
        assert_eq!(
            download_candidates(url)[1],
            "https://raw.githubusercontent.com/SukkaLab/ruleset.skk.moe/master/List/domainset/reject.conf"
        );
        let (wrong, _) = serve_once(
            "200 OK",
            "! Title: uBlock filters – Privacy\n||example.org^",
        );
        let badware = "! Title: uBlock filters – Badware risks\n||invalid.test^";
        let (backup, server) = serve_once("200 OK", badware);
        let mut config = test_config(1024);
        config.attempts = 2;
        assert_eq!(
            Downloader::new(config)
                .get_candidates_until(
                    "https://ublockorigin.github.io/uAssetsCDN/filters/badware.min.txt",
                    &[wrong, backup],
                    None
                )
                .unwrap(),
            badware
        );
        server.join().unwrap();
        for feed in ["privacy", "badware"] {
            let url = format!("https://ublockorigin.github.io/uAssetsCDN/filters/{feed}.min.txt");
            assert_eq!(
                download_candidates(&url)[1],
                format!(
                    "https://raw.githubusercontent.com/uBlockOrigin/uAssetsCDN/main/filters/{feed}.min.txt"
                )
            );
        }
        for other in [
            "https://ruleset.skk.moe/List/domainset/../script.conf",
            "https://ruleset.skk.moe/List/domainset/reject.conf?key=test",
            "https://ruleset.skk.moe/List/domainset/a%2fb.conf",
            "https://ublockorigin.github.io/uAssetsCDN/filters/unreviewed.min.txt",
        ] {
            assert_eq!(download_candidates(other), [other]);
        }
    }

    #[test]
    fn adguard_fallback_only_applies_to_the_public_dns_feed() {
        let url = "https://adguardteam.github.io/AdGuardSDNSFilter/Filters/filter.txt";
        assert_eq!(
            super::download_candidates(url),
            [
                url,
                "https://raw.githubusercontent.com/AdguardTeam/AdGuardSDNSFilter/gh-pages/Filters/filter.txt"
            ]
        );
        assert_eq!(
            super::download_candidates(&format!("{url}?private=1")).len(),
            1
        );
    }

    #[test]
    fn github_raw_and_jsdelivr_are_bounded_mirror_candidates() {
        assert_eq!(
            download_candidates("https://raw.githubusercontent.com/acme/rules/main/ad.list"),
            [
                "https://raw.githubusercontent.com/acme/rules/main/ad.list",
                "https://cdn.jsdelivr.net/gh/acme/rules@main/ad.list",
            ]
        );
        assert_eq!(
            download_candidates("https://github.com/acme/rules/releases/latest/download/ad.list"),
            ["https://github.com/acme/rules/releases/latest/download/ad.list"]
        );
    }

    #[test]
    fn github_branch_refs_use_a_canonical_cdn_reference() {
        assert_eq!(
            download_candidates(
                "https://raw.githubusercontent.com/acme/rules/refs/heads/main/Surge/ad.list"
            ),
            [
                "https://raw.githubusercontent.com/acme/rules/refs/heads/main/Surge/ad.list",
                "https://cdn.jsdelivr.net/gh/acme/rules@main/Surge/ad.list",
            ]
        );
        assert_eq!(
            download_candidates("https://cdn.jsdelivr.net/gh/acme/rules@main/Surge/ad.list"),
            [
                "https://raw.githubusercontent.com/acme/rules/main/Surge/ad.list",
                "https://cdn.jsdelivr.net/gh/acme/rules@main/Surge/ad.list",
            ]
        );
    }

    #[test]
    fn rolling_feed_origin_preference_preserves_pins_and_private_urls() {
        for branch in ["main", "master", "release", "meta", "gh-pages"] {
            let cdn = format!("https://cdn.jsdelivr.net/gh/owner/repo@{branch}/dir/feed.list");
            assert_eq!(
                download_candidates(&cdn),
                [
                    format!("https://raw.githubusercontent.com/owner/repo/{branch}/dir/feed.list"),
                    cdn,
                ]
            );
        }
        for reference in ["v1.2.3", "a1b2c3d4", "latest"] {
            let cdn = format!("https://cdn.jsdelivr.net/gh/owner/repo@{reference}/feed.list");
            assert_eq!(download_candidates(&cdn)[0], cdn);
        }
        let private = "https://cdn.jsdelivr.net/gh/owner/repo@main/feed.list?key=fixture";
        assert_eq!(download_candidates(private), [private]);
    }

    #[test]
    fn batch_concurrency_has_a_useful_floor_and_hard_ceiling() {
        assert_eq!(bounded_concurrency(0, 20), 1);
        assert_eq!(bounded_concurrency(1, 20), 1);
        assert_eq!(bounded_concurrency(4, 20), 4);
        assert_eq!(bounded_concurrency(99, 20), 6);
        assert_eq!(bounded_concurrency(6, 1), 1);
    }
}
