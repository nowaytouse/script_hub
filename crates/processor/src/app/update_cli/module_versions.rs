use super::*;
use crate::url_rewriter::semantic_content_for_path_pub as semantic;

fn version(text: &str) -> Result<Option<&str>, String> {
    let mut versions = text.lines().filter_map(|line| {
        let (key, value) = line.trim().split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("#!version")
            .then(|| value.trim())
    });
    let first = versions.next();
    if versions.next().is_some() {
        return Err("duplicate module version".into());
    }
    Ok(first)
}

fn parse(value: &str) -> Result<(jiff::civil::Date, u32), String> {
    let invalid = || format!("invalid module revision: {value}");
    let (date, revision) = if value.matches('.').count() == 3 {
        let (day, n) = value.rsplit_once('.').ok_or_else(invalid)?;
        (day, n.parse().map_err(|_| invalid())?)
    } else {
        (value, 0)
    };
    Ok((
        date.replace('.', "-").parse().map_err(|_| invalid())?,
        revision,
    ))
}

pub(super) fn stamp(path: &Path, old: &str, new: &str, today: &str) -> Result<String, String> {
    version(new)?;
    let prior = version(old)?.map(parse).transpose()?;
    let (mut day, mut n) = parse(today)?;
    if let Some((previous, count)) = prior {
        if old == new || semantic(path, old) == semantic(path, new) {
            return Ok(old.to_owned());
        }
        if previous >= day {
            (day, n) = (previous, count);
        }
    }
    let n = n.checked_add(1).ok_or("module revision overflow")?;
    let header = format!("#!version={}.{n}", day.strftime("%Y.%m.%d"));
    let mut lines: Vec<_> = new
        .lines()
        .filter(|line| {
            !line
                .split_once('=')
                .is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case("#!version"))
        })
        .collect();
    let pos = lines
        .iter()
        .position(|l| l.starts_with("#!name="))
        .ok_or("missing module name")?;
    lines.insert(pos + 1, &header);
    Ok(lines.join("\n") + "\n")
}

pub(super) fn active(name: &str) -> bool {
    name.ends_with(".sgmodule")
        && (name.starts_with("modules/surge/") || name.starts_with("modules/flclash-rs/"))
}

pub fn check(path: &Path, old: &str, new: &str) -> Result<(), String> {
    let current = parse(version(new)?.ok_or("missing module version")?)?;
    if let Some(previous) = version(old)?.map(parse).transpose()? {
        let changed = old != new && semantic(path, old) != semantic(path, new);
        if (changed && current <= previous) || (!changed && current != previous) {
            return Err(
                "module version must advance exactly when published content changes".into(),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revision_tracks_behavior_not_generation_time() {
        let path = Path::new("test.sgmodule");
        let old = "#!name=Test\n#!version=2026.12.20\n[Host]\na.test = server:system\n";
        let rebuild = "#!name=Test\n#!date=tomorrow\n[Host]\n# comment\na.test = server:system\n";
        assert_eq!(stamp(path, old, rebuild, "2026.12.21").unwrap(), old);
        let change = rebuild.replace("system", "223.5.5.5");
        let first = stamp(path, old, &change, "2026.12.20").unwrap();
        assert!(check(path, old, &first).is_ok());
        assert!(check(path, old, &old.replace("system", "223.5.5.5")).is_err());
        assert!(check(path, old, &old.replace("2026.12.20", "2026.12.21")).is_err());
        assert!(check(path, old, rebuild).is_err());
        assert!(first.contains("#!version=2026.12.20.1\n"));
        assert_eq!(stamp(path, old, &first, "2026.12.20").unwrap(), first);
        let second = stamp(path, &first, old, "2026.12.19").unwrap();
        assert!(second.contains("#!version=2026.12.20.2\n"));
        assert!(
            stamp(path, &second, &change, "2026.12.22")
                .unwrap()
                .contains("#!version=2026.12.22.1\n")
        );
        assert!(
            stamp(path, "", rebuild, "2026.12.21")
                .unwrap()
                .contains("#!version=2026.12.21.1\n")
        );
        assert!(
            stamp(
                path,
                old,
                &format!("{old}#!version=2026.12.21\n"),
                "2026.12.21"
            )
            .is_err()
        );
    }
}
