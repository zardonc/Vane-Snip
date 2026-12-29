use anyhow::{Context, bail};
use std::{collections::HashSet, process::Command};

fn main() -> anyhow::Result<()> {
    if std::env::args().nth(1).as_deref() != Some("licenses") {
        bail!("Usage: cargo run -p xtask -- licenses");
    }
    let output = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--filter-platform",
            "x86_64-pc-windows-msvc",
        ])
        .output()
        .context("cargo metadata could not start")?;
    if !output.status.success() {
        bail!(
            "cargo metadata failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout)?;
    let nodes = metadata["resolve"]["nodes"]
        .as_array()
        .context("missing dependency graph")?;
    let mut active = HashSet::new();
    let mut queue: Vec<_> = metadata["workspace_members"]
        .as_array()
        .context("missing members")?
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    while let Some(id) = queue.pop() {
        if !active.insert(id) {
            continue;
        }
        let node = nodes
            .iter()
            .find(|n| n["id"].as_str() == Some(id))
            .context("missing dependency node")?;
        for dependency in node["deps"].as_array().context("missing dependencies")? {
            queue.push(dependency["pkg"].as_str().context("missing package id")?);
        }
    }
    let mut failures = Vec::new();
    for package in metadata["packages"]
        .as_array()
        .context("missing packages")?
    {
        if !active.contains(package["id"].as_str().context("missing id")?) {
            continue;
        }
        let license = package["license"].as_str().unwrap_or("");
        if !xtask::permitted_license(license) {
            failures.push(format!(
                "{} {}: {:?}",
                package["name"], package["version"], license
            ));
        }
    }
    if !failures.is_empty() {
        bail!(
            "Dependency license guard rejected:\n{}",
            failures.join("\n")
        );
    }
    println!(
        "{} active Windows packages have a permitted SPDX license branch; no GPL-family requirement.",
        active.len()
    );
    Ok(())
}
