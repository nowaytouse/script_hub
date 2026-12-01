#[cfg(not(feature = "gui"))]
fn main() {
    eprintln!("template source management requires the gui feature");
    std::process::exit(2);
}

#[cfg(feature = "gui")]
fn main() -> std::process::ExitCode {
    if let Some(result) = rust_processor::pipeline::template_refresh::internal_command() {
        return result;
    }
    use rust_processor::{general_update, vault};
    use std::io::{self, Write};
    use std::path::Path;
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.len() == 3 && matches!(args[1].as_str(), "review" | "publish") {
        let root = Path::new(&args[0]);
        let result = if args[1] == "review" {
            rust_processor::pipeline::template_refresh::review(root, &args[2])
        } else {
            rust_processor::pipeline::template_refresh::publish(root, &args[2])
        };
        return match result {
            Ok(id) => {
                println!("{id}");
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if args.len() < 2
        || !matches!(
            args[1].as_str(),
            "list" | "inspect" | "add" | "remove" | "refresh"
        )
    {
        eprintln!(
            "Usage: template_sources <repository> list | inspect <final-name> | add/remove <final-name> <category> <public-url> | refresh <sing-box> | review/publish <reviewed-tree-id>"
        );
        return std::process::ExitCode::from(2);
    }
    let expected = match args[1].as_str() {
        "list" => 2,
        "inspect" | "refresh" => 3,
        _ => 5,
    };
    if args.len() != expected {
        eprintln!("Invalid arguments");
        return std::process::ExitCode::from(2);
    }
    eprint!("Bundled public template password (input may be visible): ");
    let _ = io::stderr().flush();
    let mut password = String::new();
    if io::stdin().read_line(&mut password).is_err() {
        eprintln!("Cannot read password");
        return std::process::ExitCode::FAILURE;
    }
    let vault = match vault::unlock(
        include_bytes!("../../assets/templates.vault"),
        password.trim_end_matches(['\n', '\r']),
    ) {
        Ok(vault) => vault,
        Err(_) => {
            eprintln!("Cannot unlock bundled template");
            return std::process::ExitCode::FAILURE;
        }
    };
    let Some(surge) = vault
        .library()
        .templates
        .iter()
        .find(|template| template.client == vault::Client::Surge)
    else {
        eprintln!("Bundled Surge template is unavailable");
        return std::process::ExitCode::FAILURE;
    };
    let refs = match vault::template::final_ruleset_references(surge) {
        Ok(refs) => refs,
        Err(_) => {
            eprintln!("Cannot inspect template rules");
            return std::process::ExitCode::FAILURE;
        }
    };
    if refs.unsupported_count > 0 {
        eprintln!(
            "Warning: {} unsupported template references are not shown",
            refs.unsupported_count
        );
    }
    if args[1] == "refresh" {
        let root = Path::new(&args[0]);
        let mut allowed = Vec::new();
        for name in &refs.names {
            let inspection = match general_update::template_contributors(root, name) {
                Ok(value) => value,
                Err(error) => {
                    eprintln!("{error}");
                    return std::process::ExitCode::FAILURE;
                }
            };
            allowed.extend(
                inspection
                    .contributors
                    .into_iter()
                    .map(|c| format!("rulesets/Sources/Links/{}_sources.list", c.category)),
            );
        }
        return match rust_processor::pipeline::template_refresh::refresh(
            root,
            Path::new(&args[2]),
            &allowed,
        ) {
            Ok(id) => {
                println!("{id}");
                std::process::ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("{error}");
                std::process::ExitCode::FAILURE
            }
        };
    }
    if args[1] == "list" {
        for name in refs.names {
            println!("{name}");
        }
        return std::process::ExitCode::SUCCESS;
    }
    let name = &args[2];
    if !refs.names.contains(name) {
        eprintln!("The selected ruleset is not referenced by the bundled Surge template");
        return std::process::ExitCode::FAILURE;
    }
    let root = Path::new(&args[0]);
    let result = match args[1].as_str() {
        "inspect" => general_update::template_contributors(root, name).map(|inspection| {
            for contributor in inspection.contributors {
                println!("[{}]", contributor.category);
                for source in contributor.remote_sources {
                    println!("  {source}");
                }
                for source in contributor.local_sources {
                    println!("  local: {}", source.display());
                }
            }
            for warning in inspection.warnings {
                eprintln!("Warning: {warning}");
            }
        }),
        "add" => general_update::add_template_source(root, name, &args[3], &args[4]),
        "remove" => general_update::remove_template_source(root, name, &args[3], &args[4]),
        _ => unreachable!(),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
