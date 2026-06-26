use crate::config::AppConfig;
use crate::kubeconfig::{
    KubeClusterData, KubeClusterItem, KubeConfig, KubeContextData, KubeContextItem, KubeUserData,
    KubeUserItem, get_kubeconfig_path,
};
use dialoguer::Password;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::process;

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

// --- Dynamic Concurrent Login Authenticator with Smart Merging ---
pub async fn handle_login(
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
