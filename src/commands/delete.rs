use crate::config::AppConfig;
use dialoguer::{Confirm, Select};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process;

// --- Interactively Remove Decommissioned Clusters or Whole Environments ---
pub fn handle_delete(config_path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    println!("=== tzk Configuration Cleanup ===");

    if !config_path.exists() {
        eprintln!(
            "\x1B[31mError:\x1B[0m Configuration file not found at {:?}. Nothing to delete.",
            config_path
        );
        process::exit(1);
    }

    // Load existing app configuration profiles
    let file = File::open(&config_path)?;
    let mut app_config: AppConfig = serde_yaml::from_reader(file)?;

    if app_config.supervisors.is_empty() {
        println!(
            "\x1B[33mNo supervisor environments found inside your configuration tracking file.\x1B[0m"
        );
        return Ok(());
    }

    // 1. Let the user choose which Supervisor environment to target
    let mut env_choices: Vec<String> = app_config
        .supervisors
        .iter()
        .map(|s| format!("{} ({})", s.name, s.ip))
        .collect();
    env_choices.push("Cancel operation".to_string());

    let env_selection = Select::new()
        .with_prompt("Select the Supervisor environment to modify")
        .items(&env_choices)
        .default(0)
        .interact()?;

    // Exit gracefully if user chose to cancel
    if env_selection == app_config.supervisors.len() {
        println!("Operation cancelled. No profiles were modified.");
        return Ok(());
    }

    let target_env_name = app_config.supervisors[env_selection].name.clone();

    // 2. Decide deletion scope: Entire environment vs. specific cluster subset
    let scope_choices = vec![
        "Remove the ENTIRE supervisor environment profile block",
        "Selectively remove specific decommissioned guest clusters",
        "Cancel",
    ];

    let scope_selection = Select::new()
        .with_prompt(format!(
            "What action do you want to perform on [{}]?",
            target_env_name
        ))
        .items(&scope_choices)
        .default(1)
        .interact()?;

    match scope_selection {
        0 => {
            // Confirm wholesale deletion
            let confirm = Confirm::new()
                .with_prompt(format!(
                    "\x1B[31mWARNING:\x1B[0m Are you sure you want to completely erase environment '{}'?",
                    target_env_name
                ))
                .default(false)
                .interact()?;

            if confirm {
                app_config.supervisors.remove(env_selection);
                println!(
                    "\n\x1B[32mSuccessfully dropped environment profile:\x1B[0m {}",
                    target_env_name
                );
            } else {
                println!("Action aborted.");
                return Ok(());
            }
        }
        1 => {
            // Target the selected supervisor profile block
            let supervisor = &mut app_config.supervisors[env_selection];

            if supervisor.clusters.is_empty() {
                println!("\x1B[33mNo clusters tracked inside this environment section.\x1B[0m");
                return Ok(());
            }

            let mut cluster_choices = supervisor.clusters.clone();
            cluster_choices.push("Cancel".to_string());

            let cluster_selection = Select::new()
                .with_prompt("Select the decommissioned guest cluster to strip out")
                .items(&cluster_choices)
                .default(0)
                .interact()?;

            if cluster_selection == supervisor.clusters.len() {
                println!("Operation cancelled.");
                return Ok(());
            }

            let removed_cluster = supervisor.clusters.remove(cluster_selection);
            println!(
                "\n\x1B[32mSuccessfully stripped cluster context:\x1B[0m {} from environment {}",
                removed_cluster, supervisor.name
            );

            // Clean up the supervisor profile automatically if it no longer monitors any clusters
            if supervisor.clusters.is_empty() {
                println!(
                    "\x1B[33mNotice:\x1B[0m Environment '{}' now contains 0 tracked clusters. Dropping empty parent container block.",
                    supervisor.name
                );
                app_config.supervisors.remove(env_selection);
            }
        }
        _ => {
            println!("Operation cancelled.");
            return Ok(());
        }
    }

    // 3. Commit the cleaned variations back to the YAML file safely
    let mut file = File::create(&config_path)?;
    file.write_all(serde_yaml::to_string(&app_config)?.as_bytes())?;

    println!("\n\x1B[32mSuccess:\x1B[0m File structural profiles safely updated on disk.");
    Ok(())
}
