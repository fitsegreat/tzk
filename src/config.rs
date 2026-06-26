use serde::{Deserialize, Serialize};
use std::fs::File;
use std::path::PathBuf;
use std::process;

// --- Multi-Supervisor Data Structures ---
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SupervisorConfig {
    pub name: String,
    pub ip: String,
    pub clusters: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppConfig {
    pub username: String,
    pub supervisors: Vec<SupervisorConfig>,
}

// --- Schema Validation Logic ---
pub fn handle_validate(config_path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
    println!("Checking configuration at: {:?}\n", config_path);

    let config_file = match File::open(&config_path) {
        Ok(file) => file,
        Err(_) => {
            println!(
                "\x1B[31mFAIL\x1B[0m: Configuration file does not exist. Run 'tzk init' to create one."
            );
            process::exit(1);
        }
    };

    // Attempt type-strict validation using serde deserializer bounds
    match serde_yaml::from_reader::<File, AppConfig>(config_file) {
        Ok(config) => {
            // Further business logic semantic verification if formatting structure parses clean
            if config.username.trim().is_empty() {
                println!(
                    "\x1B[31mFAIL\x1B[0m: Schema structure is valid, but 'username' field cannot be blank."
                );
                process::exit(1);
            }
            if config.supervisors.is_empty() {
                println!(
                    "\x1B[31mFAIL\x1B[0m: Schema structure is valid, but the 'supervisors' target array list is empty."
                );
                process::exit(1);
            }

            for (idx, supervisor) in config.supervisors.iter().enumerate() {
                if supervisor.name.trim().is_empty() || supervisor.ip.trim().is_empty() {
                    println!(
                        "\x1B[31mFAIL\x1B[0m: Supervisor entries at Index [{}] contain empty structural name/ip parameters.",
                        idx
                    );
                    process::exit(1);
                }
                if supervisor.clusters.is_empty() {
                    println!(
                        "\x1B[31mFAIL\x1B[0m: Supervisor environment [{}] has no clusters defined.",
                        supervisor.name
                    );
                    process::exit(1);
                }
            }

            println!("\x1B[32mVALID\x1B[0m: Config format matches the layout schema exactly!");
            println!(
                "- Total Environments Configured: {}",
                config.supervisors.len()
            );
            println!("- Target User Profile Bound: {}", config.username);
        }
        Err(err) => {
            println!("\x1B[31mINVALID SCHEMA\x1B[0m");
            println!("Error Details:\n----------------------------------------");
            println!("{}", err);
            println!("----------------------------------------");
            process::exit(1);
        }
    }

    Ok(())
}
