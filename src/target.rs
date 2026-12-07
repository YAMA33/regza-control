use crate::config::{
    load_creds_file, resolve_input_path, save_creds_file, DEFAULT_CREDS_FILENAME,
};
use anyhow::Result;
use std::path::Path;

pub enum TargetAction {
    List,
    Default(Option<String>),
    Remove(String),
}

pub fn run_target(creds_arg: Option<&Path>, action: TargetAction) -> Result<()> {
    let creds_path = resolve_input_path(creds_arg, DEFAULT_CREDS_FILENAME);

    match action {
        TargetAction::List => {
            if !creds_path.exists() {
                println!(
                    "No targets registered (credentials file not found: {}).",
                    creds_path.display()
                );
                println!("Run `regza_control pair` first to pair a TV.");
                return Ok(());
            }

            let file = load_creds_file(&creds_path, creds_arg.is_none())?;
            if file.targets.is_empty() {
                println!("No targets registered in {}.", creds_path.display());
                println!("Run `regza_control pair` first to pair a TV.");
                return Ok(());
            }

            let effective_default = file.effective_default_name();
            let max_name_len = file
                .targets
                .keys()
                .map(|k| k.chars().count())
                .max()
                .unwrap_or(0);

            for (name, creds) in &file.targets {
                let marker = if effective_default == Some(name.as_str()) {
                    "*"
                } else {
                    " "
                };
                let pad = max_name_len.saturating_sub(name.chars().count());
                let spaces = " ".repeat(pad);
                println!(
                    "{marker} {name}{spaces}  {}:{}  (user_id={})",
                    creds.host, creds.port, creds.user_id
                );
            }
            Ok(())
        }
        TargetAction::Default(maybe_name) => {
            let mut file = load_creds_file(&creds_path, creds_arg.is_none())?;
            let Some(name) = maybe_name else {
                if let Some(def) = file.effective_default_name() {
                    println!("{def}");
                } else {
                    println!("No default target is set.");
                }
                return Ok(());
            };

            let trimmed = name.trim();
            file.set_default_target(trimmed)?;
            save_creds_file(&creds_path, &file)?;
            println!(
                "Default target set to '{trimmed}' ({}).",
                creds_path.display()
            );
            Ok(())
        }
        TargetAction::Remove(name) => {
            let mut file = load_creds_file(&creds_path, creds_arg.is_none())?;
            let trimmed = name.trim();
            let (_, default_changed) = file.remove_target(trimmed)?;
            save_creds_file(&creds_path, &file)?;
            println!(
                "Removed target '{trimmed}' from {}.",
                creds_path.display()
            );
            if let Some(new_default) = default_changed {
                match new_default {
                    Some(next) => println!("Default target switched to '{next}'."),
                    None => println!("No targets remaining; default target cleared."),
                }
            }
            Ok(())
        }
    }
}
