//! Build-only lineage of the emitted REJECT catalog. Never an input to policy.
use super::*;
use crate::promax::artifact::GeneratedArtifact;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Default)]
pub(super) struct Seen {
    pub rank: u8,
    group: u32,
}

type Contribution = (usize, String, bool);
#[derive(Default)]
pub(super) struct Ledger {
    sources: HashMap<String, usize>,
    ids: Vec<String>,
    groups: Vec<BTreeSet<Contribution>>,
    transitions: HashMap<(u32, Contribution), u32>,
    exceptions: BTreeMap<String, BTreeSet<String>>,
}

fn digest(s: &str) -> String {
    hex(Sha256::digest(s.as_bytes()).as_ref())
}
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(64);
    for byte in bytes {
        write!(result, "{byte:02x}").unwrap();
    }
    result
}

#[derive(Serialize)]
struct Shard {
    sha256: String,
    rows: Vec<usize>,
}
#[derive(Default, Serialize)]
pub(super) struct Report {
    groups: Vec<Vec<(String, String, bool)>>,
    shards: BTreeMap<String, Shard>,
    exceptions: BTreeMap<String, BTreeSet<String>>,
}

impl Ledger {
    // The declared source is stable across download retries and mirror fallback.
    fn source(&mut self, name: &str) -> usize {
        if let Some(&id) = self.sources.get(name) {
            return id;
        }
        let id = self.ids.len();
        self.ids.push(digest(name));
        self.sources.insert(name.into(), id);
        id
    }
    pub(super) fn exception(&mut self, name: &str, domain: &str) {
        let source = self.source(name);
        self.exceptions
            .entry(digest(domain))
            .or_default()
            .insert(self.ids[source].clone());
    }
    pub(super) fn observe(
        &mut self,
        seen: &mut Seen,
        name: &str,
        category: &str,
        conditional: bool,
    ) {
        let item = (self.source(name), category.to_owned(), conditional);
        let key = (seen.group, item);
        if let Some(&id) = self.transitions.get(&key) {
            seen.group = id;
            return;
        }
        let mut set = if seen.group == 0 {
            BTreeSet::new()
        } else {
            self.groups[seen.group as usize - 1].clone()
        };
        if set.insert(key.1.clone()) {
            self.groups.push(set);
            seen.group = self.groups.len() as u32;
        }
        self.transitions.insert(key, seen.group);
    }
    // Resolve only after exceptions, compaction and sharding. Number distinct
    // contributor sets by first surviving occurrence, never ingestion order.
    pub(super) fn report(
        &self,
        seen: &HashMap<String, Seen>,
        artifacts: &[GeneratedArtifact],
    ) -> Result<Report, String> {
        let mut result = Report {
            exceptions: self.exceptions.clone(),
            ..Default::default()
        };
        let mut intern = HashMap::new();
        let mut remap = HashMap::new();
        for file in artifacts {
            let name = file
                .target
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or("invalid shard name")?;
            let mut rows = Vec::new();
            let mut hash = Sha256::new();
            for row in file
                .content
                .lines()
                .filter(|s| !s.is_empty() && !s.starts_with('#'))
            {
                hash.update(row.as_bytes());
                hash.update(b"\n");
                let key = seen.get(row).ok_or("missing contributor")?.group;
                if key == 0 {
                    return Err("empty contributor set".into());
                }
                let id = *remap.entry(key).or_insert_with(|| {
                    let mut set: Vec<_> = self.groups[key as usize - 1]
                        .iter()
                        .map(|(i, c, b)| (self.ids[*i].clone(), c.clone(), *b))
                        .collect();
                    set.sort_unstable();
                    *intern.entry(set.clone()).or_insert_with(|| {
                        result.groups.push(set);
                        result.groups.len() - 1
                    })
                });
                rows.push(id);
            }
            result.shards.insert(
                name.to_owned(),
                Shard {
                    sha256: hex(&hash.finalize()),
                    rows,
                },
            );
        }
        Ok(result)
    }
}

pub(super) fn save(root: &Path, report: Result<Report, String>) {
    let dir = root.join("target");
    let path = dir.join("studio-lineage-v1.json");
    let saved = report
        .and_then(|r| serde_json::to_vec(&r).map_err(|e| e.to_string()))
        .is_ok_and(|bytes| {
            fs::create_dir_all(&dir).is_ok()
                && dir.symlink_metadata().is_ok_and(|m| m.is_dir())
                && crate::filesystem::replace_file(&path, &bytes).is_ok()
        });
    if !saved {
        eprintln!("[WARN] Studio lineage unavailable for this build");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replay(reversed: bool, second: bool) -> (String, String) {
        let root = std::env::temp_dir().join(format!(
            "studio-lineage-{}-{reversed}-{second}",
            std::process::id()
        ));
        let mut manager = AdBlockManager::new(root.clone());
        let mut inputs = vec![
            (
                "alpha",
                "Advertising",
                "DOMAIN,same.example.test\nDOMAIN,same.example.test\nDOMAIN-SUFFIX,parent.example.test\nDOMAIN,hidden.example.test\nDOMAIN,opt.example.test,extended-matching",
            ),
            ("beta", "Privacy", "DOMAIN,same.example.test"),
            (
                "gamma",
                "Advertising",
                "DOMAIN,child.parent.example.test\n@@||hidden.example.test^",
            ),
            (
                "delta",
                "Advertising",
                "DOMAIN,same.example.test,REJECT-DROP",
            ),
        ];
        if reversed {
            inputs.reverse()
        }
        for (name, category, body) in inputs {
            if second && name == "beta" {
                continue;
            }
            manager.extract_from_text(body, "REJECT", category, false, false, name);
        }
        let (_, files) = manager.generate_ruleset().unwrap();
        let report = manager
            .lineage
            .report(&manager.seen_rules["REJECT"], &files)
            .unwrap();
        assert_eq!(report.exceptions.len(), 1);
        assert!(
            report
                .exceptions
                .values()
                .next()
                .unwrap()
                .contains(&digest("gamma"))
        );
        let mut rendered = String::new();
        for f in &files {
            let name = f.target.file_name().unwrap().to_str().unwrap();
            let shard = &report.shards[name];

            rendered.push_str(&f.content);
            let rows: Vec<_> = f.content.lines().filter(|s| !s.starts_with('#')).collect();
            assert_eq!(shard.sha256, digest(&(rows.join("\n") + "\n")));
            assert_eq!(rows.len(), shard.rows.len());
            for (row, &idx) in rows.iter().zip(&shard.rows) {
                let group = &report.groups[idx];
                assert!(group.iter().any(|c| c.0 == digest("alpha")));
                assert_eq!(
                    group.len(),
                    if row.contains("same.") && !second {
                        2
                    } else {
                        1
                    }
                );
                assert_eq!(group[0].2, row.contains("opt."));
                if row.contains("same.") {
                    assert_eq!(name.contains("Privacy"), !second);
                }
            }
        }
        assert!(
            rendered.contains("same.")
                && rendered.contains("opt.")
                && rendered.contains("DOMAIN-SUFFIX,parent.")
        );
        assert!(!rendered.contains("child.") && !rendered.contains("hidden."));
        save(&root, Ok(report));
        let json = fs::read_to_string(root.join("target/studio-lineage-v1.json")).unwrap();
        fs::remove_dir_all(root).unwrap();
        (rendered, json)
    }
    #[test]
    fn tracks_only_surviving_typed_rows_across_order_and_retirement() {
        let first = replay(false, false);
        assert_eq!(first, replay(true, false));
        let next = replay(false, true);
        assert!(!next.1.contains(&digest("beta")));
        assert!(first.1.contains(&digest("beta")));
    }

    #[test]
    fn declared_sources_of_identical_public_inputs_stay_distinct() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut manager = AdBlockManager::new(root.clone());
        let entry = manager
            .load_source_entries()
            .unwrap()
            .into_iter()
            .find(|e| e.source.ends_with("/Privacy_Reviewed.list"))
            .unwrap();
        let body = fs::read_to_string(entry.resolved_path(&manager.root_dir)).unwrap();
        let source = entry.display_name(&manager.root_dir);
        let remote = "https://example.invalid/declared.list";
        let replay = SourceEntry {
            source: remote.into(),
            ..entry.clone()
        };
        let inputs = HashMap::from([(remote.to_owned(), body)]);
        assert!(
            manager
                .process_source_entries(&[entry, replay], &inputs)
                .is_empty()
        );
        let reject = &manager.seen_rules["REJECT"];
        assert!(!reject.is_empty());
        for item in reject.values() {
            let set = &manager.lineage.groups[item.group as usize - 1];
            let ids = set
                .iter()
                .map(|(i, _, _)| manager.lineage.ids[*i].clone())
                .collect::<BTreeSet<_>>();
            assert_eq!(ids, BTreeSet::from([digest(&source), digest(remote)]));
        }
    }
}
