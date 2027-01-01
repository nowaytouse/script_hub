//! Rekey the documented public sample only. No private vault or profile is opened.
#[cfg(not(feature = "gui"))]
fn main() {
    eprintln!("public_template_rotate requires --features gui");
    std::process::exit(2);
}

#[cfg(feature = "gui")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use rust_processor::vault::{self, Library, Template};
    use serde_json::Value;
    use sha2::{Digest, Sha256};
    use std::{fs, path::Path};
    use zeroize::Zeroizing;

    const DOCS: [&str; 2] = ["docs/TEMPLATES.md", "docs/TEMPLATES.zh-CN.md"];
    const PAYLOAD: &str = "crates/processor/assets/templates.vault";
    const INDEX: &str = "crates/processor/assets/templates.release.json";
    const CODE: &str = "crates/processor/assets/templates.code.json";
    const PIN: &str = "crates/processor/assets/templates.public-content.sha256";
    const FENCE: &str = "```text\n";
    const MARKER: &str = "<!-- public-template-rotation: ";

    fn code(doc: &str) -> Result<&str, &'static str> {
        let (before, rest) = doc.split_once(FENCE).ok_or("missing public code block")?;
        let (code, after) = rest
            .split_once("\n```")
            .ok_or("missing public code fence")?;
        if before.contains(FENCE) || after.contains(FENCE) || code.contains('\n') || code.is_empty()
        {
            return Err("ambiguous public code block");
        }
        Ok(code)
    }
    fn digest(bytes: &[u8]) -> String {
        use std::fmt::Write;
        Sha256::digest(bytes)
            .iter()
            .fold(String::with_capacity(64), |mut s, b| {
                write!(s, "{b:02x}").expect("write hex");
                s
            })
    }
    let mut args = std::env::args().skip(1);
    let date = args
        .next()
        .ok_or("usage: public_template_rotate YYYY-MM-DD")?;
    if args.next().is_some() || jiff::civil::Date::strptime("%Y-%m-%d", &date)?.to_string() != date
    {
        return Err("invalid date".into());
    }
    let docs = DOCS.map(|f| fs::read_to_string(f).map(|v| v.replace("\r\n", "\n")));
    let [en, zh] = docs;
    let (en, zh) = (en?, zh?);
    let old = code(&en)?;
    if code(&zh)? != old {
        return Err("public documentation does not agree".into());
    }
    let mark = |doc: &str| {
        doc.split_once(MARKER)
            .and_then(|(_, x)| x.split_once(" -->"))
            .map(|(d, _)| d.to_owned())
    };
    let prior = mark(&en);
    if prior != mark(&zh) {
        return Err("rotation marker mismatch".into());
    }
    if let Some(prior) = &prior
        && prior.as_str() > date.as_str()
    {
        return Err("rotation date rollback".into());
    }
    let bytes = fs::read(PAYLOAD)?;
    let mut index: Value = serde_json::from_slice(&fs::read(INDEX)?)?;
    if index["schema"] != 1
        || index["bytes"].as_u64() != Some(bytes.len() as u64)
        || index["sha256"].as_str() != Some(digest(&bytes).as_str())
        || index["published"]
            .as_str()
            .is_none_or(|old_date| old_date > date.as_str())
    {
        return Err("invalid existing public release".into());
    }
    let current: Value = serde_json::from_slice(&fs::read(CODE)?)?;
    if current
        != serde_json::json!({
            "schema": 1,
            "revision": index["revision"],
            "published": index["published"],
            "sha256": index["sha256"],
            "code": old,
        })
    {
        return Err("public CODE and release metadata disagree".into());
    }
    let revision = index["revision"]
        .as_u64()
        .filter(|&v| v > 0 && v < u32::MAX as u64)
        .ok_or("invalid revision")?;
    let old_vault = vault::unlock(&bytes, old)?;
    let before = Zeroizing::new(serde_json::to_vec(old_vault.library())?);
    let pin = digest(&before);
    if Path::new(PIN).exists() && fs::read_to_string(PIN)?.trim() != pin {
        return Err("public contents changed; review pin in a new app release first".into());
    }
    if prior
        .as_ref()
        .is_some_and(|prior| prior.get(..7) == date.get(..7))
    {
        println!("Public sample already rotated in this month");
        return Ok(());
    }
    let mut random = Zeroizing::new([0u8; 32]);
    getrandom::fill(&mut *random).map_err(|_| "randomness unavailable")?;
    let new = Zeroizing::new(
        random
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>(),
    );
    if new.as_str() == old {
        return Err("unexpected repeated public code".into());
    }
    let library = Library {
        templates: old_vault
            .library()
            .templates
            .iter()
            .map(|t| Template {
                name: t.name.clone(),
                client: t.client,
                content: t.content.clone(),
            })
            .collect(),
    };
    let sealed = vault::create(library, &new)?.seal()?;
    let after = vault::unlock(&sealed, &new)?;
    let actual = Zeroizing::new(serde_json::to_vec(after.library())?);
    if *actual != *before || vault::unlock(&sealed, old).is_ok() {
        return Err("rekey verification failed".into());
    }
    index["revision"] = (revision + 1).into();
    index["published"] = date.clone().into();
    index["bytes"] = sealed.len().into();
    index["sha256"] = digest(&sealed).into();
    let update = |doc: &str| {
        let formatted = doc.replacen(
            &format!("{FENCE}{old}\n```"),
            &format!("{FENCE}{}\n```", new.as_str()),
            1,
        );
        let marker = format!("{MARKER}{date} -->");
        if let Some(prior) = &prior {
            formatted.replacen(&format!("{MARKER}{prior} -->"), &marker, 1)
        } else {
            formatted.replacen("\n```text\n", &format!("\n{marker}\n\n```text\n"), 1)
        }
    };
    let mut sidecar = serde_json::to_vec_pretty(&serde_json::json!({
        "schema": 1,
        "revision": revision + 1,
        "published": date,
        "sha256": digest(&sealed),
        "code": new.as_str(),
    }))?;
    sidecar.push(b'\n');
    let new_en = update(&en);
    let new_zh = update(&zh);
    if code(&new_en)? != new.as_str() || code(&new_zh)? != new.as_str() {
        return Err("documentation verification failed".into());
    }
    let mut manifest = serde_json::to_vec_pretty(&index)?;
    manifest.push(b'\n');
    // This runs against an isolated clean Git checkout. Publish only after all
    // files and the full release guard pass; no plaintext template is written.
    vault::write_private(Path::new(PAYLOAD), &sealed, true)?;
    vault::write_private(Path::new(INDEX), &manifest, true)?;
    vault::write_private(Path::new(CODE), &sidecar, true)?;
    vault::write_private(Path::new(DOCS[0]), new_en.as_bytes(), true)?;
    vault::write_private(Path::new(DOCS[1]), new_zh.as_bytes(), true)?;
    vault::write_private(
        Path::new(PIN),
        format!("{pin}\n").as_bytes(),
        Path::new(PIN).exists(),
    )?;
    println!(
        "Public revision {} rekeyed; all {} source templates byte-identical",
        revision + 1,
        after.library().templates.len()
    );
    Ok(())
}
