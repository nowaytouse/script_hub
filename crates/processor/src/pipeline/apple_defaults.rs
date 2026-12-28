//! The bundled templates route Apple directly and do not specify a storefront.
//! Keep module defaults region-neutral without opening a template or a private library.
use crate::smart_cleanup::split_script_parameters;
use std::collections::HashSet;

const STORAGE: (&str, &str) = ("Storage", r#""Argument""#);
const LOG_LEVEL: (&str, &str) = ("LogLevel", r#""WARN""#);

const WEATHER: &[(&str, &str)] = &[
    (
        "DataSets",
        r#""currentWeather,forecastDaily,forecastHourly,forecastNextHour,weatherAlerts""#,
    ),
    ("Weather.Provider", r#""WeatherKit""#),
    ("WeatherAlerts.Provider", r#""WeatherKit""#),
    ("NextHour.Provider", r#""WeatherKit""#),
    ("AirQuality.Calculate.Algorithm", r#""None""#),
    ("API.ColorfulClouds.Token", r#""""#),
    ("API.QWeather.Token", r#""""#),
    ("API.WAQI.Token", r#""""#),
];

const NEWS: &[(&str, &str)] = &[("CountryCode", r#""AUTO""#), ("NewsPlusUser", "false")];

const TV: &[(&str, &str)] = &[
    ("ThirdParty", "false"),
    ("isWorkaroundSSLPinning", "false"),
    ("Locale.Default", r#""AUTO""#),
    ("LumenKey", r#""""#),
    STORAGE,
    LOG_LEVEL,
];

pub(super) fn required_bindings(app: &str) -> impl Iterator<Item = &'static str> {
    let (fields, shared): (_, &[(&str, &str)]) = match app {
        "WeatherKit" => (WEATHER, &[STORAGE, LOG_LEVEL]),
        "News" => (NEWS, &[LOG_LEVEL]),
        "TV" => (TV, &[]),
        _ => (&[][..], &[]),
    };
    fields.iter().chain(shared).map(|(key, _)| *key)
}

pub(super) fn tv_header() -> String {
    TV.iter()
        .map(|(k, v)| format!("{k}:{v}"))
        .collect::<Vec<_>>()
        .join(",")
}

pub(super) fn tv_bindings() -> String {
    TV.iter()
        .map(|(key, _)| format!(r#"{key}="{{{{{{{key}}}}}}}""#))
        .collect::<Vec<_>>()
        .join("&")
}

// Normalize each source before deduplication, then require the full set after merging.
fn normalize(args: &str, complete: bool) -> Result<String, String> {
    let mut seen = HashSet::new();
    let mut output = Vec::new();
    for item in split_script_parameters(args) {
        let item = item.trim();
        let (key, _) = item.split_once(':').ok_or("invalid Apple argument")?;
        let key = key.trim();
        if key == "Proxy" {
            continue;
        }
        if let Some(&(key, value)) = WEATHER
            .iter()
            .chain(NEWS)
            .chain(TV)
            .find(|(k, _)| *k == key)
        {
            if !seen.insert(key) {
                return Err(format!("Apple bundle duplicates the {key} argument"));
            }
            output.push(format!("{key}:{value}"));
        } else {
            output.push(item.to_string());
        }
    }
    if complete && seen.len() != WEATHER.len() + NEWS.len() + TV.len() {
        return Err("Apple bundle is missing required template defaults".into());
    }
    Ok(output.join(","))
}

pub(super) fn merged(args: &str) -> Result<String, String> {
    normalize(args, true)
}

pub(super) fn prepare(content: &str) -> Result<String, String> {
    let mut output = String::with_capacity(content.len());
    for line in content.lines() {
        if let Some((name, args)) = line.split_once('=')
            && name.trim() == "#!arguments"
        {
            output.push_str("#!arguments=");
            output.push_str(&normalize(args, false)?);
        } else {
            output.push_str(line);
        }
        output.push('\n');
    }
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prepare_changes_only_defaults_and_keeps_quoted_lists() {
        let result = prepare(concat!(
            "#!arguments = Storage : \"PersistentStore\",CountryCode:\"US\",NewsPlusUser:true,Custom:\"a,b\",LumenKey:\"fixture\"\n",
            "#!arguments-desc=CountryCode: options\n[Script]\n# Storage:\"PersistentStore\"\n"
        )).unwrap();
        assert_eq!(
            result,
            concat!(
                "#!arguments=Storage:\"Argument\",CountryCode:\"AUTO\",NewsPlusUser:false,Custom:\"a,b\",LumenKey:\"\"\n",
                "#!arguments-desc=CountryCode: options\n[Script]\n# Storage:\"PersistentStore\"\n"
            )
        );
        assert!(prepare("#!arguments=Storage:a,Storage:b").is_err());
        assert!(merged("CountryCode:US").is_err());
    }
}
