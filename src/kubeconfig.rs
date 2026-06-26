use dialoguer::Select;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;
use std::process;

// --- Unified Kubeconfig Generation Structures ---
#[derive(Serialize, Deserialize)]
pub struct KubeConfig {
    #[serde(rename = "apiVersion")]
    pub api_version: String,
    pub kind: String,
    pub clusters: Vec<KubeClusterItem>,
    pub contexts: Vec<KubeContextItem>,
    pub users: Vec<KubeUserItem>,
    #[serde(rename = "current-context")]
    pub current_context: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct KubeClusterItem {
    pub name: String,
    pub cluster: KubeClusterData,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct KubeClusterData {
    #[serde(rename = "certificate-authority-data")]
    pub certificate_authority_data: String,
    pub server: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct KubeContextItem {
    pub name: String,
    pub context: KubeContextData,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct KubeContextData {
    pub cluster: String,
    pub user: String,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct KubeUserItem {
    pub name: String,
    pub user: KubeUserData,
}

#[derive(Serialize, Deserialize, Clone)]
pub struct KubeUserData {
    pub token: String,
}

pub fn get_kubeconfig_path() -> PathBuf {
    let mut path = dirs::home_dir().expect("Could not resolve home directory.");
    path.push(".kube");
    fs::create_dir_all(&path).expect("Failed to create .kube directory.");
    path.push("config");
    path
}

// --- Interactive Context Switcher Logic ---
pub fn handle_use() -> Result<(), Box<dyn std::error::Error>> {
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

