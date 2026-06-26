use crate::kubeconfig::get_kubeconfig_path;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{TimeZone, Utc};
use serde::Deserialize;
use std::fs::File;
use std::process;

#[derive(Debug, Deserialize)]
struct JwtClaims {
    exp: i64,
}

// Helper function to extract and parse the payload segment manually
fn parse_jwt_expiration(token: &str) -> Option<i64> {
    let parts: Vec<&str> = token.split('.').collect();
    // A standard JWT has 3 sections; some Tanzu/Pinniped tokens may pack 5 if wrapped.
    // We target the payload section safely.
    if parts.len() < 3 {
        return None;
    }

    // Typically the payload is the second element (index 1)
    let payload_segment = parts[1];

    // Decode utilizing URL-safe no-padding engine guidelines
    let decoded_bytes = URL_SAFE_NO_PAD.decode(payload_segment).ok()?;
    let claims: JwtClaims = serde_json::from_slice(&decoded_bytes).ok()?;

    Some(claims.exp)
}

// --- Inspect Kubeconfig JWT Claims and Print a Validity Countdown ---
pub fn handle_status() -> Result<(), Box<dyn std::error::Error>> {
    println!("=== tzk Context Token Status ===");

    let kubeconfig_path = get_kubeconfig_path();
    if !kubeconfig_path.exists() {
        eprintln!(
            "\x1B[31mError:\x1B[0m No active kubeconfig file found at {:?}",
            kubeconfig_path
        );
        process::exit(1);
    }

    // Load active settings from disk
    let file = File::open(&kubeconfig_path)?;
    let kubeconfig: serde_json::Value = serde_yaml::from_reader(file)?;

    let binding = vec![];
    let users = kubeconfig
        .get("users")
        .and_then(|v| v.as_array())
        .unwrap_or(&binding);

    let current_context = kubeconfig
        .get("current-context")
        .and_then(|v| v.as_str())
        .unwrap_or("None");

    if users.is_empty() {
        println!(
            "\x1B[33mNo authenticated user tokens discovered inside your active configuration.\x1B[0m"
        );
        return Ok(());
    }

    // Print a scannable table header
    // Column widths: 40 for context, 25 for expiration, 20 for validity
    println!(
        "\n{:<40} {:<25} {:<20}",
        "CONTEXT/USER PROFILE", "EXPIRATION TIME (UTC)", "REMAINING VALIDITY"
    );
    println!("{}", "-".repeat(85));

    let now = Utc::now().timestamp();

    for user_item in users {
        let name = user_item
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("Unknown");
        let token = user_item
            .get("user")
            .and_then(|u| u.get("token"))
            .and_then(|t| t.as_str());

        let token_str = match token {
            Some(t) => t,
            None => continue, // Skip contexts without raw token lines (e.g. static certs)
        };

        // Alignment Guard: Create the raw string without colors first to measure true length
        let base_display = if name == current_context {
            format!("* {}", name)
        } else {
            format!("  {}", name)
        };

        // Pad the raw string to exactly 40 visible characters wide
        let padded_profile = format!("{:<40}", base_display);

        // Track active context target points
        // Safely swap the raw name with the colored name *after* padding has stabilized the column boundaries
        let active_prefix = if name == current_context {
            padded_profile.replace(name, &format!("\x1B[36m{}\x1B[0m", name))
        } else {
            padded_profile
        };

        match parse_jwt_expiration(token_str) {
            Some(exp_timestamp) => {
                let exp_datetime = Utc.timestamp_opt(exp_timestamp, 0).unwrap();
                // Ensure expiration column is aligned to 25 spaces wide
                let exp_string = format!("{:<25}", exp_datetime.format("%Y-%m-%d %H:%M:%S"));

                let diff_seconds = exp_timestamp - now;

                if diff_seconds <= 0 {
                    // Print with explicit column spacing variables to bypass macro alignment width distortion
                    println!(
                        "{} {} \x1B[31m{:<20}\x1B[0m",
                        active_prefix, exp_string, "EXPIRED"
                    );
                } else {
                    let hours = diff_seconds / 3600;
                    let minutes = (diff_seconds % 3600) / 60;
                    let seconds = diff_seconds % 60;

                    let time_left = format!("{:02}h {:02}m {:02}s", hours, minutes, seconds);
                    // Standardize visible text length to 20 spaces prior to coloring
                    let padded_time = format!("{:<20}", time_left);

                    // Color code warning thresholds if expiration approaches under 30 minutes
                    let colored_time_left = if diff_seconds < 1800 {
                        format!("\x1B[33m{}\x1B[0m", padded_time)
                    } else {
                        format!("\x1B[32m{}\x1B[0m", padded_time)
                    };

                    // Combined print using fully pre-padded column items
                    println!("{} {} {}", active_prefix, exp_string, colored_time_left);
                }
            }
            None => {
                println!(
                    "{} {:<25} \x1B[31m{:<20}\x1B[0m",
                    active_prefix, "Non-standard Token/Cert", "PARSE ERROR"
                );
            }
        }
    }
    println!(
        "{}\n* Denotes your active shell context target point.\n",
        "-".repeat(85)
    );
    Ok(())
}
