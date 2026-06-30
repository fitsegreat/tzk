mod commands;
mod config;
mod kubeconfig;

use clap::{Parser, Subcommand};
use std::fs;
use std::path::PathBuf;

// --- Multi-Supervisor CLI Definition with clap ---
#[derive(Parser)]
#[command(name = "tzk")]
#[command(about = "Multi-Supervisor Tanzu Kubeconfig Manager", long_about = None)]
#[command(version)]
struct Cli {
    /// Specify a custom config file path [default: ~/.config/tzk/config.yaml]
    #[arg(long, short, global = true, env = "TZK_CONFIG_FILE")]
    config_file: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Interactively initialize environments and clusters
    Init {
        /// username (bypasses prompt if provided)
        #[arg(long, short)]
        username: Option<String>,
    },
    /// Authenticate across all supervisors and merge configurations into ~/.kube/config
    Login {
        /// password (can also be set via TZK_PASSWORD env var)
        #[arg(long, short, env = "TZK_PASSWORD")]
        password: Option<String>,
    },
    /// Check if the config file matches the required structural schema exactly
    Validate,
    /// Interactively switch the current-context of your active ~/.kube/config
    Use,
    /// Interactively delete an environment or individual guest clusters
    Delete,
    /// Check the remaining authentication validity lifetime for your contexts
    Status,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    // Resolve what the configuration file target path should be globally
    let resolved_config_path = match cli.config_file {
        Some(custom_path) => custom_path,
        None => {
            let mut path = dirs::config_dir().expect("Could not resolve user config directory.");
            path.push("tzk");
            fs::create_dir_all(&path).expect("Failed to create config folder.");
            path.push("config.yaml");
            path
        }
    };

    match cli.command {
        Commands::Init { username } => commands::init::handle_init(resolved_config_path, username)?,
        Commands::Login { password } => {
            commands::login::handle_login(resolved_config_path, password).await?
        }
        Commands::Validate => config::handle_validate(resolved_config_path)?,
        Commands::Use => kubeconfig::handle_use()?,
        Commands::Delete => commands::delete::handle_delete(resolved_config_path)?,
        Commands::Status => commands::status::handle_status()?,
    }
    Ok(())
}
