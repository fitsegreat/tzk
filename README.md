# tzk — Multi-Supervisor Tanzu Kubeconfig Manager

`tzk` is a high-performance, concurrent vSphere Tanzu Kubernetes Grid (TKG) environment utility written in Rust. It simplifies authentication across multiple isolated Supervisor planes, parses active session JWT lifetimes entirely offline, manages cluster connection metadata, and performs safe, surgical, transactional merges directly into your native `~/.kube/config` file.

## Architecture & Design Goals

* **Zero-Dependency Session Auditing**: `tzk` decodes native JWT token lifespans directly from your `~/.kube/config` offline via safe, custom base64-url string isolation, protecting you from slow network delays.
* **Highly Concurrent Authentication**: Authenticates against multiple geographically separated vSphere Supervisor namespaces simultaneously using async task-spawning engines.
* **Transactional Merge Safety**: Merges fresh login clusters, contexts, and user profiles into your existing Kubernetes configs surgically by matching names. It never wipes out unrelated clusters or configurations.
* **Automated Pipeline Compatibility**: Implements non-interactive overrides for secure, automated CI/CD pipelines through pipeline arguments and environment variables (e.g., `TZK_PASSWORD`, `TZK_CONFIG_FILE`).

## Installation

You can install `tzk` by downloading the pre-compiled binary for your architecture directly from the GitHub Releases page, or by compiling it from source.

```bash
# Detect OS architecture and fetch the binary from GitHub Releases
OS_TYPE=$(uname -s | tr '[:upper:]' '[:lower:]')
ARCH_TYPE=$(uname -m)

if [ "$ARCH_TYPE" = "x86_64" ]; then ARCH_TYPE="amd64"; fi
if [ "$ARCH_TYPE" = "aarch64" ]; then ARCH_TYPE="arm64"; fi

# Download the specific binary asset matching your environment
curl -sL "https://github.com/fitsegreat/tzk/releases/latest/download/tzk-${OS_TYPE}-${ARCH_TYPE}" -o tzk

# Grant executable rights and move it into your local path routing
chmod +x tzk
sudo mv tzk /usr/local/bin/
```

## Configuration File Schema

By default, the platform looks for profiles at `~/.config/tzk/config.yaml`.

You can override this globally at runtime using the global `--config-file` / `-c` flags, or by setting the `TZK_CONFIG_FILE` environment variable.

```yaml
username: operations-engineer@domain.local
supervisors:
  - name: supervisor-prod-us
    ip: 10.240.10.10
    clusters:
      - tkc-payment-prod-01
      - tkc-auth-prod-02
  - name: supervisor-staging-us
    ip: 10.240.20.15
    clusters:
      - tkc-payment-stage-01

```

## Command Reference

### 1. `tzk init`

Triggers an interactive terminal wizard to generate your profile config, or to safely append new supervisor planes onto an existing file.

```bash
# Interactive wizard
tzk init

# Automated/non-interactive initialization (useful for bootstrap scripts)
tzk init --username admin@domain.local

```

### 2. `tzk login`

Launches fast, parallel async tasks to fetch fresh identity provider session tokens across all configured supervisors, merging credentials back to your kubeconfig instantly.

```bash
# Authenticate using interactive password mask
tzk login

# Authenticate non-interactively using pipeline variables
TZK_PASSWORD="SuperSecretPassword" tzk login

# Specify alternative configuration profiles
tzk --config-file ~/.config/tzk/staging.yaml login

```

### 3. `tzk use`

Scans context mappings stored in your active `~/.kube/config` file and lets you cleanly switch your active global context with an interactive selector.

```bash
tzk use

```

### 4. `tzk status`

Inspects matching JWT entries directly on the filesystem, extracting the `exp` claims manually to compute precise expiration countdowns.

```bash
tzk status

```

#### Visual Shell Output

```text
=== tzk Context Token Status ===

CONTEXT/USER PROFILE                     EXPIRATION TIME (UTC)     REMAINING VALIDITY  
-------------------------------------------------------------------------------------
* supervisor-prod-us-tkc-payment-prod-01  2026-06-26 19:42:00       07h 59m 12s         
  supervisor-prod-us-tkc-auth-prod-02     2026-06-26 19:42:00       07h 59m 12s         
  supervisor-staging-us-tkc-payment-01    2026-06-26 11:30:15       EXPIRED             

-------------------------------------------------------------------------------------
* Denotes your active shell context target point.

```

*Visual details: Expired contexts are highlighted in Red, warnings under 30 minutes glow Yellow, and active shell pointers are explicitly marked with a Cyan asterisk (`*`). Terminal columns remain perfectly aligned irrespective of ANSI escape tags.*

### 5. `tzk delete`

An interactive tool that lets you safely prune retired guest clusters or completely delete obsolete supervisor configurations from your tracker.

```bash
tzk delete

```

### 6. `tzk validate`

Runs offline syntactic syntax and schema validation checks on files to intercept configuration issues before initiating network traffic.

```bash
tzk validate

```

## Technology Stack

* **[Tokio](https://tokio.rs/)**: High-performance multi-threaded processing loop.
* **[Clap](https://docs.rs/clap/)**: Declarative CLI parsing with native environment variable integration.
* **[Reqwest](https://docs.rs/reqwest/)**: Optimized HTTP client designed for connection pooling.
* **[Serde](https://serde.rs/)**: Fast compile-time structural transformations (YAML/JSON).
* **[Dialoguer](https://www.google.com/search?q=https://docs.rs/dialoguer/)**: Interactive console menus and selection panels.
* **[Chrono](https://www.google.com/search?q=https://docs.rs/chrono/)**: Safe date, time, and UTC computations.

