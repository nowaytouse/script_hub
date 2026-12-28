use super::*;

fn staged(root: &Path) -> Vec<GeneratedArtifact> {
    let mut shards: Vec<_> = (1..=4)
        .map(|i| GeneratedArtifact {
            target: root.join(shard_name(i)),
            content: format!("# Category-Key: Privacy_CNAME\nDOMAIN,visible{i}.example.org\n"),
            kind: ArtifactKind::ExternalRuleset,
        })
        .collect();
    shards.push(GeneratedArtifact {
        target: root.join("rulesets/AdBlock/AdBlock_Advertising.list"),
        content: "# Category-Key: Advertising\nDOMAIN,ad.example.org\nDOMAIN-SUFFIX,owned.example.org\nDOMAIN-SUFFIX,org\nDOMAIN-SUFFIX,co.uk\nDOMAIN-SUFFIX,other.example.org,DIRECT\nDOMAIN-KEYWORD,banner\n".to_string(),
        kind: ArtifactKind::ExternalRuleset,
    });
    shards
}

fn hosts() -> HashSet<&'static str> {
    [
        "visible1.example.org",
        "visible2.example.org",
        "visible3.example.org",
        "visible4.example.org",
    ]
    .into_iter()
    .collect()
}

#[test]
fn surviving_hosts_require_exact_or_label_bounded_unconditional_coverage() {
    let root = Path::new("fixture");
    let mut shards = staged(root);
    shards.push(GeneratedArtifact {
        target: root.join("rulesets/AdBlock/github/AdBlock_Advertising.list"),
        content: "DOMAIN,hidden.example.org\n".to_string(),
        kind: ArtifactKind::ExternalRuleset,
    });
    let coverage = Coverage::staged(root, &shards, &hosts()).unwrap();
    for host in [
        "visible4.example.org",
        "ad.example.org",
        "owned.example.org",
        "deep.a.owned.example.org",
    ] {
        assert!(coverage.covers(&format!("DOMAIN,{host}")), "{host}");
    }
    for host in [
        "sub.ad.example.org",
        "notowned.example.org",
        "hidden.example.org",
        "other.example.org",
        "banner.example.org",
        "any.co.uk",
    ] {
        assert!(!coverage.covers(&format!("DOMAIN,{host}")), "{host}");
    }
}

#[test]
fn four_distinct_nonempty_official_host_shards_are_required() {
    let root = Path::new("fixture");
    let mut shards = staged(root);
    let invalid = |set: &[GeneratedArtifact]| Coverage::staged(root, set, &hosts()).is_err();
    assert!(invalid(&shards[1..]));
    shards.push(shards[0].clone());
    assert!(invalid(&shards));
    shards.pop();
    for row in [
        "",
        "# placeholder",
        "DOMAIN,visible1.example.org",
        "DOMAIN,retired.example.org",
        "DOMAIN-SUFFIX,visible2.example.org",
    ] {
        shards[1].content = format!("# Category-Key: Privacy_CNAME\n{row}\n");
        assert!(invalid(&shards), "{row}");
    }
}

#[test]
fn reviewed_inputs_cannot_be_replaced_by_an_alias_or_equal_sized_edit() {
    let hash = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
    assert!(verify("abc", hash).is_ok());
    for changed in ["abd", "ab", ""] {
        assert!(verify(changed, hash).is_err());
    }
    let mut sources = HashMap::from([("https://mirror.example.org".into(), "abc".into())]);
    assert!(
        current_hosts(&sources)
            .unwrap_err()
            .contains("missing official")
    );
    sources.insert(INPUTS[0].0.to_owned(), "abc".into());
    assert!(current_hosts(&sources).unwrap_err().contains("unreviewed"));
}

#[test]
fn migration_cannot_trade_new_hosts_for_either_retained_population() {
    for (prior, minimum) in [(REMAINING, 25_158), (721_155, 649_040)] {
        assert!(require_coverage("fixture", minimum - 1, prior).is_err());
        assert!(require_coverage("fixture", minimum, prior).is_ok());
    }
    let review = |count, previous| {
        reviewed_baseline(
            Path::new("fixture"),
            &[serde_json::json!({"category": CATEGORY, "rule_count": count})],
            previous,
            &[],
            &HashMap::new(),
        )
    };
    assert!(review(OLD, 1_107_113).is_err());
    assert_eq!(review(OLD, 1_107_114).unwrap(), 1_107_114);
    assert_eq!(review(REMAINING, 1_107_113).unwrap(), 1_107_113);
}
