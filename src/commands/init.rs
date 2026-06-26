use crate::config::{AppConfig, SupervisorConfig};
use dialoguer::{Confirm, Input, Select};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

// --- Dynamic Interactive / Flag Init ---
pub fn handle_init(
    config_path: PathBuf,
    flag_username: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    println!("=== tzk Configuration Setup ===");
    println!("Target configuration path: {:?}\n", config_path);

    let mut existing_config: Option<AppConfig> = None;

    // 1. Check if a config file already exists
    if config_path.exists() && flag_username.is_none() {
        println!("\x1B[33mAn existing configuration file was found.\x1B[0m");

        let choices = vec![
            "Append new environments to the existing config",
            "Overwrite completely and start fresh",
            "Cancel and exit",
        ];

        let selection = Select::new()
            .with_prompt("How would you like to proceed?")
            .items(&choices)
            .default(0)
            .interact()?;

        match selection {
            0 => {
                // Read and parse the existing config to append to it later
                let file = File::open(&config_path)?;
                if let Ok(parsed) = serde_yaml::from_reader::<File, AppConfig>(file) {
                    existing_config = Some(parsed);
                    println!(
                        "\n-> Appending mode active. Shared username will remain: {}",
                        existing_config.as_ref().unwrap().username
                    );
                } else {
                    println!(
                        "\x1B[31mError reading existing config schema. Forcing fresh overwrite.\x1B[0m"
                    );
                }
            }
            1 => println!("\n-> Fresh overwrite mode active."),
            _ => {
                println!("Operation cancelled. Existing configuration left untouched.");
                return Ok(());
            }
        }
    }

    // Resolve Username prioritizing flag -> existing config -> interactive prompt
    let username = match flag_username {
        Some(user) => user,
        None => match &existing_config {
            Some(config) => config.username.clone(),
            None => Input::new()
                .with_prompt("Enter your Username (e.g., user@domain.local)")
                .interact_text()?,
        },
    };

    // 3. Resolve the Supervisors list (either new or starting with existing ones)
    let mut supervisors = match existing_config {
        Some(config) => config.supervisors,
        None => Vec::new(),
    };

    loop {
        println!(
            "\n--- Adding Supervisor Environment #{} ---",
            supervisors.len() + 1
        );

        let name: String = Input::new()
            .with_prompt("Environment Name/Alias (e.g., production-dc1)")
            .interact_text()?;

        let ip: String = Input::new()
            .with_prompt(format!("Enter Supervisor IP or FQDN for [{}]", name))
            .interact_text()?;

        let mut clusters = Vec::new();
        println!("Add TKG guest clusters for this supervisor:");

        loop {
            let cluster: String = Input::new()
                .with_prompt(format!("  Cluster #{}", clusters.len() + 1))
                .interact_text()?;

            if !cluster.trim().is_empty() {
                clusters.push(cluster.trim().to_string());
            }

            let add_more_clusters = Confirm::new()
                .with_prompt("  Add another cluster to this environment?")
                .default(false)
                .interact()?;

            if !add_more_clusters {
                if clusters.is_empty() {
                    println!("  \x1B[33mWarning:\x1B[0m You must add at least one cluster.");
                    continue;
                }
                break;
            }
        }

        supervisors.push(SupervisorConfig { name, ip, clusters });

        let add_more_envs = Confirm::new()
            .with_prompt("\nWould you like to add another separate Supervisor IP/Environment?")
            .default(false)
            .interact()?;

        if !add_more_envs {
            break;
        }
    }

    // 4. Save back to disk securely
    let config_data = AppConfig {
        username,
        supervisors,
    };
    let mut file = File::create(&config_path)?;
    file.write_all(serde_yaml::to_string(&config_data)?.as_bytes())?;

    println!(
        "\n\x1B[32mSuccess:\x1B[0m Configuration profiles saved safely to: {:?}",
        config_path
    );
    println!(
        "Total environments tracked: {}",
        config_data.supervisors.len()
    );

    Ok(())
}
