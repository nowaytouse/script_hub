#[path = "build/catalog.rs"]
mod catalog;
#[path = "build/locales.rs"]
mod locales;

use std::{collections::BTreeSet, fs, io, path::Path};

fn collect_template_artifacts(
    root: &Path,
    directory: &Path,
    paths: &mut BTreeSet<String>,
) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            collect_template_artifacts(root, &path, paths)?;
        } else if kind.is_file()
            && (matches!(
                path.extension().and_then(|ext| ext.to_str()),
                Some("list" | "yaml" | "srs" | "mmdb" | "dconf")
            ) || (directory.ends_with("Manual")
                && path.extension().is_some_and(|ext| ext == "json"))
                || path.ends_with("FlClash/ManualRouting.js"))
            && entry.metadata()?.len() != 0
        {
            let relative = path.strip_prefix(root).map_err(io::Error::other)?;
            let relative = relative
                .to_str()
                .ok_or_else(|| io::Error::other("Non-UTF-8 template artifact path"))?;
            if relative.contains(['\n', '\r']) {
                return Err(io::Error::other("Invalid template artifact path"));
            }
            paths.insert(relative.replace(std::path::MAIN_SEPARATOR, "/"));
        }
    }
    Ok(())
}

fn write_template_artifacts(output: &Path) -> io::Result<()> {
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR")
        .ok_or_else(|| io::Error::other("Cargo did not provide the manifest directory"))?;
    let root = Path::new(&manifest)
        .ancestors()
        .nth(2)
        .ok_or_else(|| io::Error::other("Missing workspace root"))?;
    let mut paths = BTreeSet::new();
    for relative in [
        "rulesets/RULE-SET",
        "rulesets/Mihomo",
        "rulesets/SingBox",
        "rulesets/AdBlock",
        "rulesets/GeoData",
        "rulesets/Surge",
        "rulesets/Manual",
        "rulesets/FlClash",
    ] {
        let directory = root.join(relative);
        println!("cargo:rerun-if-changed={}", directory.display());
        collect_template_artifacts(root, &directory, &mut paths)?;
    }
    fs::write(
        output.join("template-artifacts.txt"),
        paths.into_iter().collect::<Vec<_>>().join("\n"),
    )
}

fn bundle_feeds(root: &Path, output: &Path) -> io::Result<()> {
    let directory = root.join("rulesets/Sources/Links");
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut manifests = std::collections::BTreeMap::new();
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.ends_with("_sources.list") || !entry.file_type()?.is_file() {
            continue;
        }
        // Keep line numbers, never package local rules, comments or credentials.
        let mut feeds = String::new();
        for line in fs::read_to_string(entry.path())?.lines() {
            let url = line
                .trim()
                .split(['|', ' ', '\t'])
                .next()
                .unwrap_or_default();
            if let Some(host) = url
                .strip_prefix("https://")
                .or_else(|| url.strip_prefix("http://"))
                && !host.split('/').next().unwrap_or_default().contains('@')
                && !url.contains(['?', '#'])
            {
                feeds.push_str(url);
                // Keep only public output selectors, never arbitrary options.
                if let Some(tag @ ("dns" | "dns-only")) = line
                    .split_once('|')
                    .and_then(|(_, rest)| rest.split_whitespace().next())
                {
                    feeds.push('|');
                    feeds.push_str(tag);
                }
            }
            feeds.push('\n');
        }
        manifests.insert(name, feeds);
    }
    fs::write(output.join("feeds.json"), serde_json::to_vec(&manifests)?)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo:rerun-if-changed=build/catalog.rs");
    println!("cargo:rerun-if-changed=src/module_header.rs");
    println!("cargo:rerun-if-changed=src/rule_catalog.rs");
    println!("cargo:rerun-if-changed=build/locales.rs");
    let mut sources = Vec::new();
    for locale in locales::LOCALES {
        let path = format!("assets/locales/{locale}.json");
        println!("cargo:rerun-if-changed={path}");
        sources.push(std::fs::read_to_string(path)?);
    }
    let target = std::env::var("CARGO_CFG_TARGET_OS")?;
    let generated = locales::compile_catalogs([&sources[0], &sources[1], &sources[2]], &target)
        .map_err(std::io::Error::other)?;
    let output = std::env::var_os("OUT_DIR")
        .ok_or_else(|| std::io::Error::other("Cargo did not provide the build output directory"))?;
    let output = std::path::PathBuf::from(output);
    fs::write(output.join("locales.rs"), generated)?;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if std::env::var_os("CARGO_FEATURE_GUI").is_some() {
        write_template_artifacts(&output)?;
        bundle_feeds(&root, &output)?;
    }
    for relative in [
        "rulesets/AdBlock/catalog.json",
        "rulesets/AdBlock/github",
        "rulesets/RULE-SET",
    ] {
        println!("cargo:rerun-if-changed={}", root.join(relative).display());
    }
    fs::write(output.join("rules.json"), catalog::rules(&root)?)?;
    for (platform, extension) in [("surge", "sgmodule"), ("shadowrocket", "module")] {
        println!(
            "cargo:rerun-if-changed={}",
            root.join("modules").join(platform).display()
        );
        fs::write(
            output.join(format!("modules-{platform}.json")),
            serde_json::to_vec(&catalog::modules(&root, platform, extension)?)?,
        )?;
    }
    Ok(())
}
