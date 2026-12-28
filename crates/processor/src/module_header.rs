//! Bounded public-module metadata shared by the runtime and embedded catalog builder.
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read},
    path::Path,
};

pub const STUDIO_FILE: &str = "PROMAX-Studio.sgmodule";
pub const MAX_CDN_FILE_BYTES: u64 = 20_000_000;

// Legacy layer URLs still update, but new installations need only the controller.
pub fn catalog_entry(category: &str, path: &Path) -> bool {
    match category {
        "studio" => path.ends_with(STUDIO_FILE),
        "head_expanse" => !path.ends_with(
            "🚫 Universal Ad-Blocking Rules Dependency Component PROMAX (Kali-style).sgmodule",
        ),
        _ => true,
    }
}

pub fn display_category(category: &str) -> &str {
    if category == "studio" {
        "head_expanse"
    } else {
        category
    }
}

pub fn install_urls(path: &Path, relative: &str) -> io::Result<(String, String)> {
    use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
    let (dir, name) = relative
        .rsplit_once('/')
        .ok_or_else(|| io::Error::other("Invalid module path"))?;
    let encode = |s: &str| utf8_percent_encode(s, NON_ALPHANUMERIC).to_string();
    let directory = dir.split('/').map(encode).collect::<Vec<_>>().join("/");
    let file = encode(name);
    let cdn = if path.metadata()?.len() <= MAX_CDN_FILE_BYTES {
        format!("https://cdn.jsdelivr.net/gh/nowaytouse/script_hub@master/{directory}/{file}")
    } else {
        String::new()
    };
    // A raw URL to the ordinary file would still serve its CDN dependencies.
    let mirror = path.with_file_name("github").join(name);
    let raw = match mirror.symlink_metadata() {
        Ok(meta) if meta.is_file() => format!(
            "https://raw.githubusercontent.com/nowaytouse/script_hub/master/{directory}/github/{file}"
        ),
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
        _ => return Err(io::Error::other("Nonregular GitHub module mirror")),
    };
    Ok((cdn, raw))
}

pub fn read(path: &Path) -> io::Result<String> {
    const LIMIT: u64 = 1024 * 1024;
    let mut reader = BufReader::new(File::open(path)?.take(LIMIT + 1));
    let mut header = String::new();
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        if header.len() + line.len() > LIMIT as usize {
            return Err(io::Error::other(
                "Public module metadata exceeds its size limit",
            ));
        }
        if line.trim_start().starts_with('[') {
            break;
        }
        header.push_str(&line);
    }
    Ok(header)
}
