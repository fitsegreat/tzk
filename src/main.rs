use clap::{Parser, Subcommand};
use dialoguer::{Confirm, Input, Password, Select};
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::process;

// --- Multi-Supervisor CLI Definition with clap ---
#[derive(Parser)]
#[command(name = "tzk")]
#[command(about = "Multi-Supervisor Tanzu Kubeconfig Manager", long_about = None)]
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
        /// Shared AD username (bypasses prompt if provided)
        #[arg(long, short)]
        username: Option<String>,
    },
    /// Authenticate across all supervisors and merge configurations into ~/.kube/config
    Login {
        /// Shared AD password (can also be set via TZK_PASSWORD env var)
        #[arg(long, short, env = "TZK_PASSWORD")]
        password: Option<String>,
    },
    /// Check if the config file matches the required structural schema exactly
    Validate,
    /// Interactively switch the current-context of your active ~/.kube/config
    Use,
}

// --- Multi-Supervisor Data Structures ---
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SupervisorConfig {
    name: String,
    ip: String,
    clusters: Vec<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppConfig {
    username: String,
    supervisors: Vec<SupervisorConfig>,
}

#[derive(Serialize)]
struct LoginPayload {
    guest_cluster_name: String,
}

#[derive(Debug, Deserialize)]
struct LoginResponse {
    session_id: String,
    guest_cluster_server: Option<String>,
    guest_cluster_ca: Option<String>,
}

// --- Unified Kubeconfig Generation Structures ---
#[derive(Serialize, Deserialize)]
struct KubeConfig {
    #[serde(rename = "apiVersion")]
    api_version: String,
    kind: String,
    clusters: Vec<KubeClusterItem>,
    contexts: Vec<KubeContextItem>,
    users: Vec<KubeUserItem>,
    #[serde(rename = "current-context")]
    current_context: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct KubeClusterItem {
    name: String,
    cluster: KubeClusterData,
}

#[derive(Serialize, Deserialize, Clone)]
struct KubeClusterData {
    #[serde(rename = "certificate-authority-data")]
    certificate_authority_data: String,
    server: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct KubeContextItem {
    name: String,
    context: KubeContextData,
}

#[derive(Serialize, Deserialize, Clone)]
struct KubeContextData {
    cluster: String,
    user: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct KubeUserItem {
    name: String,
    user: KubeUserData,
}

#[derive(Serialize, Deserialize, Clone)]
struct KubeUserData {
    token: String,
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
        Commands::Init { username } => handle_init(resolved_config_path, username)?,
        Commands::Login { password } => handle_login(resolved_config_path, password).await?,
        Commands::Validate => handle_validate(resolved_config_path)?,
        Commands::Use => handle_use()?,
    }
    Ok(())
}

fn get_kubeconfig_path() -> PathBuf {
    let mut path = dirs::home_dir().expect("Could not resolve home directory.");
    path.push(".kube");
    fs::create_dir_all(&path).expect("Failed to create .kube directory.");
    path.push("config");
    path
}

// --- Dynamic Interactive / Flag Init ---
fn handle_init(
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

// --- Dynamic Concurrent Login Authenticator with Smart Merging ---
async fn handle_login(
    config_path: PathBuf,
    flag_password: Option<String>,
) -> Result<(), Box<dyn std::error::Error>> {
    let config_file = match File::open(&config_path) {
        Ok(file) => file,
        Err(_) => {
            eprintln!(
                "\x1B[31mError:\x1B[0m Configuration file not found at {:?}. Run 'tzk init' first.",
                config_path
            );
            process::exit(1);
        }
    };

    let app_config: AppConfig = serde_yaml::from_reader(config_file)?;

    // Resolve Password prioritizing flag/env-var -> interactive masked prompt
    let password = match flag_password {
        Some(pass) => pass,
        None => Password::new()
            .with_prompt(format!("Enter password for {}", app_config.username))
            .interact()?,
    };

    // Wrap client in an Arc if shared across threads, but reqwest::Client
    // already uses an internal Arc internally and clone() is cheap and safe.
    let client = reqwest::Client::builder()
        .danger_accept_invalid_certs(true)
        .build()?;

    // Accumulator maps to cleanly resolve out items on completed tasks
    let mut tanzu_clusters = Vec::new();
    let mut tanzu_contexts = Vec::new();
    let mut tanzu_users = Vec::new();
    let mut first_valid_context = String::new();

    // 1. Build a collection of futures to process concurrently
    let mut login_tasks = Vec::new();

    println!(
        "\nSpawning concurrent authentication workers using file: {:?}",
        config_path
    );

    for env in &app_config.supervisors {
        for cluster_name in &env.clusters {
            let client_clone = client.clone();
            let username_clone = app_config.username.clone();
            let password_clone = password.clone();
            let env_name = env.name.clone();
            let env_ip = env.ip.clone();
            let cluster_clone = cluster_name.clone();

            // Create an async task block for this specific cluster lookup path
            let task = async move {
                let login_url = format!("https://{}/wcp/login", env_ip);
                let payload = LoginPayload {
                    guest_cluster_name: cluster_clone.clone(),
                };

                let response = client_clone
                    .post(&login_url)
                    .basic_auth(&username_clone, Some(&password_clone))
                    .json(&payload)
                    .send()
                    .await;

                match response {
                    Ok(res) if res.status().is_success() => {
                        if let Ok(login_data) = res.json::<LoginResponse>().await {
                            if let (Some(server), Some(ca_data)) =
                                (login_data.guest_cluster_server, login_data.guest_cluster_ca)
                            {
                                return Some((
                                    env_name,
                                    cluster_clone,
                                    server,
                                    ca_data,
                                    login_data.session_id,
                                ));
                            }
                        }
                    }
                    _ => {}
                }
                None
            };
            login_tasks.push(task);
        }
    }

    // 2. Drive all async lookup futures to completion concurrently!
    let results = futures::future::join_all(login_tasks).await;

    // 3. Process outcomes sequentially into our structural mappings
    println!("\nAuthentication phase finalized. Resolving connection results:");
    for result in results {
        if let Some((env_name, cluster_name, server, ca_data, session_id)) = result {
            let dynamic_context_name = format!("{}-{}", env_name, cluster_name);
            println!(
                "  Cluster [\x1B[36m{}\x1B[0m] in \x1B[34m{}\x1B[0m ... \x1B[32mPASSED\x1B[0m",
                cluster_name, env_name
            );

            if first_valid_context.is_empty() {
                first_valid_context = dynamic_context_name.clone();
            }

            tanzu_clusters.push(KubeClusterItem {
                name: dynamic_context_name.clone(),
                cluster: KubeClusterData {
                    certificate_authority_data: ca_data,
                    server: format!("https://{}:6443", server),
                },
            });

            tanzu_contexts.push(KubeContextItem {
                name: dynamic_context_name.clone(),
                context: KubeContextData {
                    cluster: dynamic_context_name.clone(),
                    user: dynamic_context_name.clone(),
                },
            });

            tanzu_users.push(KubeUserItem {
                name: dynamic_context_name.clone(),
                user: KubeUserData { token: session_id },
            });
        }
    }

    if tanzu_clusters.is_empty() {
        eprintln!(
            "\n\x1B[31mError:\x1B[0m No valid cluster contexts verified successfully across any targeted Supervisor plane. Aborting merge."
        );
        process::exit(1);
    }

    // Build the complete temporary type-safe KubeConfig structure
    let fresh_tanzu_config = KubeConfig {
        api_version: "v1".to_string(),
        kind: "Config".to_string(),
        clusters: tanzu_clusters,
        contexts: tanzu_contexts,
        users: tanzu_users,
        current_context: first_valid_context,
    };

    // Convert our typed datasets directly into generic untyped values for surgical parsing integration
    let json_clusters = serde_json::to_value(&fresh_tanzu_config.clusters)?;
    let json_contexts = serde_json::to_value(&fresh_tanzu_config.contexts)?;
    let json_users = serde_json::to_value(&fresh_tanzu_config.users)?;

    let kubeconfig_file_path = get_kubeconfig_path();
    let mut existing_config: serde_json::Value = if kubeconfig_file_path.exists() {
        let file = File::open(&kubeconfig_file_path)?;
        serde_yaml::from_reader(file).unwrap_or_else(|_| {
            println!("\x1B[33mWarning:\x1B[0m Malformed kubeconfig encountered. Creating a fresh base configuration layout.");
            serde_json::json!({
                "apiVersion": "v1",
                "kind": "Config",
                "clusters": [],
                "contexts": [],
                "users": []
            })
        })
    } else {
        serde_json::json!({
            "apiVersion": "v1",
            "kind": "Config",
            "clusters": [],
            "contexts": [],
            "users": []
        })
    };

    // In-place generic mapping updater to overlay the array targets by name mapping
    let merge_items = |config: &mut serde_json::Value, key: &str, incoming: serde_json::Value| {
        if let Some(arr) = config.get_mut(key).and_then(|v| v.as_array_mut()) {
            let incoming_arr = incoming.as_array().unwrap();
            for item in incoming_arr {
                let name = item.get("name").and_then(|n| n.as_str()).unwrap_or("");
                if let Some(pos) = arr
                    .iter()
                    .position(|x| x.get("name").and_then(|n| n.as_str()) == Some(name))
                {
                    arr.remove(pos);
                }
                arr.push(item.clone());
            }
        }
    };

    // Surgical merge execution across target groups
    merge_items(&mut existing_config, "clusters", json_clusters);
    merge_items(&mut existing_config, "contexts", json_contexts);
    merge_items(&mut existing_config, "users", json_users);

    // Update active context pointer
    if let Some(map) = existing_config.as_object_mut() {
        map.insert(
            "current-context".to_string(),
            serde_json::Value::String(fresh_tanzu_config.current_context),
        );
    }

    // Safely commit variations back to terminal visibility
    let mut file = File::create(&kubeconfig_file_path)?;
    file.write_all(serde_yaml::to_string(&existing_config)?.as_bytes())?;

    println!(
        "\n\x1B[32mSuccess!\x1B[0m Tanzu clusters safely merged into: {:?}",
        kubeconfig_file_path
    );
    Ok(())
}

// --- Schema Validation Logic ---
fn handle_validate(config_path: PathBuf) -> Result<(), Box<dyn std::error::Error>> {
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

// --- Interactive Context Switcher Logic ---
fn handle_use() -> Result<(), Box<dyn std::error::Error>> {
    let kubeconfig_path = get_kubeconfig_path();

    if !kubeconfig_path.exists() {
        eprintln!(
            "\x1B[31mError:\x1B[0m No kubeconfig file found at {:?}",
            kubeconfig_path
        );
        process::exit(1);
    }

    // Read the current file into an untyped Value map to accommodate any existing schema variations
    let file = File::open(&kubeconfig_path)?;
    let mut kubeconfig: serde_json::Value = serde_yaml::from_reader(file)?;

    // Extract names from contexts array safely
    let contexts = kubeconfig
        .get("contexts")
        .and_then(|v| v.as_array())
        .ok_or("Malformed kubeconfig: 'contexts' field is either missing or not an array.")?;

    if contexts.is_empty() {
        println!("\x1B[33mNo contexts discovered inside your kubeconfig file.\x1B[0m");
        return Ok(());
    }

    let mut context_names: Vec<String> = Vec::new();
    let mut current_idx = 0;

    let current_context_str = kubeconfig
        .get("current-context")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    for (idx, ctx) in contexts.iter().enumerate() {
        if let Some(name) = ctx.get("name").and_then(|n| n.as_str()) {
            context_names.push(name.to_string());
            if name == current_context_str {
                current_idx = idx;
            }
        }
    }

    println!("=== tzk Context Switcher ===");
    let selection = Select::new()
        .with_prompt("Select active target Kubernetes context")
        .items(&context_names)
        .default(current_idx)
        .interact()?;

    let selected_context = &context_names[selection];

    // Modify the value in-memory securely
    if let Some(map) = kubeconfig.as_object_mut() {
        map.insert(
            "current-context".to_string(),
            serde_json::Value::String(selected_context.clone()),
        );
    }

    // Write modifications cleanly back into the same path configuration
    let mut file = File::create(&kubeconfig_path)?;
    file.write_all(serde_yaml::to_string(&kubeconfig)?.as_bytes())?;

    println!(
        "\n\x1B[32mSwitched successfully!\x1B[0m Active global context set to: \x1B[36m{}\x1B[0m",
        selected_context
    );

    Ok(())
}
