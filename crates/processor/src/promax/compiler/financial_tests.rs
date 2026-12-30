use super::AdBlockManager;
use crate::promax::{
    rule::SurgeRule,
    safety::{RiskClass, SafetyDecision, sensitive_mitm_target, sensitive_request},
    validation::validate_surge_module,
};

#[test]
fn financial_interventions_are_quarantined_before_deduplication_and_on_publication() {
    let mut manager = AdBlockManager::new(Default::default());
    for (section, line) in [
        (
            "Map Local",
            r#"^https?:\/\/creditcardapp\.bankcomm\.(com|cn)\/appNewestVersion data-type=text data=" " status-code=200"#,
        ),
        (
            "Script",
            r"fixture = type=http-response,pattern=^https?://creditcardapp\.bankcomm\.(com|cn)/index\.html\?orclogin=1&,requires-body=1,script-path=https://scripts.example.test/mock.js",
        ),
        (
            "URL Rewrite",
            r"^https://mobilepaas\.abchina\.com\.cn:441/mgw _ reject",
        ),
        (
            "Map Local",
            r"^https?://zjmbank\.js96008\.com:8090/ads data=empty",
        ),
        (
            "Map Local",
            r#"^https?:\/\/geetest\.htsc\.com:8888\/pre_get_token data="https://static.example.test/mock""#,
        ),
        (
            "Map Local",
            r#"^https?:\/\/geetest\.htsc\.com:8888\/pre_get_token data-type=text data=" " status-code=200"#,
        ),
    ] {
        let reason = "sensitive-service-interception";
        let risk = RiskClass::ProtectedService;
        assert_eq!(
            manager.split_candidate_rejection(section, line),
            Some((reason.to_string(), risk)),
            "{line}"
        );
        manager.add_section_line(section, line);
        assert!(manager.sections[section].is_empty(), "{line}");
        let record = manager.quarantine.pop().unwrap();
        assert_eq!((record.reason.as_str(), record.risk), (reason, risk));
        let module =
            format!("#!name=Fixture\n[{section}]\n#!REQUIREMENT \"SYSTEM=='iOS'\" {line}\n");
        assert!(
            validate_surge_module(&module)
                .iter()
                .any(|e| e.code == reason),
            "{line}"
        );
    }
}

#[test]
fn brokerage_protection_is_scoped_to_the_matched_token_route() {
    for pattern in [
        r"^https://geetest\.htsc\.com:8888/pre_get_token\?action=.*",
        r"^https://geetest\.htsc\.com:8888/pre_get_token(?:\?|$)",
        r"^https://(?:geetest|verify)\.htsc\.com:8\d{3}/pre_get_token$",
    ] {
        assert!(sensitive_request(pattern), "{pattern}");
    }
    for pattern in [
        r"^https://geetest\.htsc\.com:8888/pre_get_token_ads",
        r"^https://geetest\.htsc\.com:8888/ads",
        r"^https://geetest\.htsc\.com:8889/pre_get_token",
        r"^https://geetest\.htsc\.com\.example\.test:8888/pre_get_token",
        r"^https://ads\.example\.test/redirect\?next=https://geetest.htsc.com:8888/pre_get_token",
        r"^https://creditcardapp\.bankcomm\.cn\.example\.test/ads",
    ] {
        assert!(!sensitive_request(pattern), "{pattern}");
    }
}

#[test]
fn bank_app_tls_exclusions_do_not_add_dns_overrides_or_network_exemptions() {
    let mut manager = AdBlockManager::new(Default::default());
    manager.add_section_line("URL Rewrite", r"^https://ads\.bankcomm\.cn/banner _ reject");
    manager.add_mitm_host("ads.bankcomm.cn");
    manager.add_mitm_host("*.bankcomm.cn");
    manager.retain_referenced_mitm_hosts();
    assert!(manager.mitm_hosts.contains("ads.bankcomm.cn"));
    assert!(!manager.mitm_hosts.contains("*.bankcomm.cn"));
    assert_eq!(crate::firewall_sync::sensitive_bindings().count(), 22);
    for host in [
        "creditcardapp.bankcomm.cn",
        "creditcardapp.bankcomm.com",
        "mobilepaas.abchina.com.cn",
        "zjmbank.js96008.com",
    ] {
        assert!(manager.mitm_hosts.contains(&format!("-{host}:0")));
        assert!(!crate::firewall_sync::sensitive_bindings().any(|(bound, _)| bound == host));
        assert!(sensitive_mitm_target(&format!("{host}.:8443")));
        assert!(!sensitive_mitm_target(&format!("not-{host}")));
        for action in ["REJECT", "REJECT-DROP", "REJECT-NO-DROP"] {
            let rule = SurgeRule::parse(&format!("DOMAIN,{host},{action}")).unwrap();
            assert_eq!(manager.safety.decision(&rule), SafetyDecision::Keep);
        }
    }
    for wildcard in [
        "*.bankcomm.cn:0",
        "mobile*.abchina.com.cn",
        "zj?bank.js96008.com",
    ] {
        let module = format!("#!name=Fixture\n[MITM]\nhostname = %INSERT% {wildcard}\n");
        assert!(
            validate_surge_module(&module)
                .iter()
                .any(|e| e.code == "sensitive-service-interception")
        );
    }
}

#[test]
fn eastmoney_launch_ad_only_matches_the_exact_host_and_endpoint() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let source = "rulesets/Sources/vendor/adultraplus.sgmodule";
    let mut manager = AdBlockManager::new(root.clone());
    manager.load_whitelist().unwrap();
    let text = std::fs::read_to_string(root.join(source)).unwrap();
    let split = manager
        .stage_promax_split_artifact(&root.join(source), &text, source)
        .unwrap();
    let line = |s: &str| {
        let mut rows = s.lines().filter(|s| s.contains("GetLaunchAd"));
        let row = rows.next().unwrap().to_string();
        assert!(rows.next().is_none());
        row
    };
    let raw = line(&text);
    manager.add_section_line("URL Rewrite", &raw);
    manager.add_section_line("URL Rewrite", &line(&split));
    let reviewed = line(&split);
    assert_eq!(
        manager.sections["URL Rewrite"].as_slice(),
        std::slice::from_ref(&reviewed)
    );
    let pattern = reviewed
        .strip_suffix(" _ reject")
        .unwrap()
        .replace(r"\/", "/");
    let rule = regex::Regex::new(&pattern).unwrap();
    let endpoint = "https://choicegw2.eastmoney.com/ads/userauth/api/Ad/GetLaunchAd";
    for url in [
        endpoint.to_owned(),
        endpoint.replace("https:", "http:"),
        format!("{endpoint}?scene=launch"),
    ] {
        assert!(rule.is_match(&url), "{url}");
    }
    for url in [
        endpoint.replace(".eastmoney.", "xeastmoney."),
        endpoint.replace(".eastmoney.", ".eastmoneyx"),
        endpoint.replace(".eastmoney.", "-eastmoney-"),
        endpoint.replace(".com/", ".com.invalid/"),
        endpoint.replace("choicegw2", "choicegw1"),
        endpoint.replace("/Ad/", "/Account/"),
        format!("{endpoint}Extra"),
        format!("{endpoint}/status"),
        format!("{endpoint}/"),
    ] {
        assert!(!rule.is_match(&url), "{url}");
    }
}
