use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

use outpost_platform::{ExtensionManifest, WorkspaceCapability, load_machine_policy};

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(output) => {
            if !output.is_empty() {
                println!("{output}");
            }
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("outpost-extensionctl: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Vec<String>) -> Result<String, Box<dyn std::error::Error>> {
    let manifests = discover_manifests(&manifest_directories())?;
    let config_path = config_path();
    let mut enabled = load_enabled(&config_path)?;
    match arguments.as_slice() {
        [command] if command == "list" => Ok(manifests
            .values()
            .map(|manifest| {
                format!(
                    "{}\t{}\t{}",
                    manifest.id.as_str(),
                    if enabled.contains(manifest.id.as_str()) {
                        "enabled"
                    } else {
                        "disabled"
                    },
                    manifest.name
                )
            })
            .collect::<Vec<_>>()
            .join("\n")),
        [command, id] if command == "enable" => {
            require_manifest(&manifests, id)?;
            require_shell_extensions()?;
            enabled.insert(id.clone());
            save_enabled(&config_path, &enabled)?;
            Ok(format!("enabled {id}"))
        }
        [command, id] if command == "disable" => {
            require_manifest(&manifests, id)?;
            stop_extension(id)?;
            enabled.remove(id);
            save_enabled(&config_path, &enabled)?;
            Ok(format!("disabled {id}"))
        }
        [command, id] if command == "start" => {
            let manifest = require_enabled_manifest(&manifests, &enabled, id)?;
            require_shell_extensions()?;
            start_extension(manifest)?;
            Ok(format!("started {id}"))
        }
        [command, id] if command == "stop" => {
            require_manifest(&manifests, id)?;
            stop_extension(id)?;
            Ok(format!("stopped {id}"))
        }
        [command, id] if command == "retry" => {
            let manifest = require_enabled_manifest(&manifests, &enabled, id)?;
            require_shell_extensions()?;
            stop_extension(id)?;
            start_extension(manifest)?;
            Ok(format!("restarted {id}"))
        }
        [command, id] if command == "status" => {
            require_manifest(&manifests, id)?;
            Ok(extension_status(id))
        }
        _ => Err(
            "usage: outpost-extensionctl list|enable|disable|start|stop|retry|status [id]".into(),
        ),
    }
}

fn manifest_directories() -> Vec<PathBuf> {
    if let Some(value) = env::var_os("OUTPOST_EXTENSION_DIRS") {
        return env::split_paths(&value).collect();
    }
    let mut directories = vec![PathBuf::from("/usr/share/outpost/extensions")];
    if let Some(data_home) = env::var_os("XDG_DATA_HOME") {
        directories.push(PathBuf::from(data_home).join("outpost/extensions"));
    } else if let Some(home) = env::var_os("HOME") {
        directories.push(PathBuf::from(home).join(".local/share/outpost/extensions"));
    }
    directories
}

fn config_path() -> PathBuf {
    if let Some(config_home) = env::var_os("XDG_CONFIG_HOME") {
        return PathBuf::from(config_home).join("outpost/extensions.conf");
    }
    PathBuf::from(env::var_os("HOME").unwrap_or_else(|| "/home/outpost".into()))
        .join(".config/outpost/extensions.conf")
}

fn discover_manifests(
    directories: &[PathBuf],
) -> Result<BTreeMap<String, ExtensionManifest>, Box<dyn std::error::Error>> {
    let mut manifests = BTreeMap::new();
    for directory in directories {
        let entries = match fs::read_dir(directory) {
            Ok(entries) => entries,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(error.into()),
        };
        for entry in entries {
            let path = entry?.path();
            if path.extension().and_then(|value| value.to_str()) != Some("toml") {
                continue;
            }
            let manifest = ExtensionManifest::parse(&fs::read_to_string(&path)?)?;
            if manifests
                .insert(manifest.id.as_str().to_owned(), manifest)
                .is_some()
            {
                return Err(format!("duplicate extension manifest in {}", path.display()).into());
            }
        }
    }
    Ok(manifests)
}

fn load_enabled(path: &Path) -> io::Result<BTreeSet<String>> {
    let contents = match fs::read_to_string(path) {
        Ok(contents) => contents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(BTreeSet::new()),
        Err(error) => return Err(error),
    };
    if contents.lines().next() != Some("version=1") {
        return Ok(BTreeSet::new());
    }
    Ok(contents
        .lines()
        .skip(1)
        .filter_map(|line| line.strip_prefix("enabled="))
        .map(str::to_owned)
        .collect())
}

fn save_enabled(path: &Path, enabled: &BTreeSet<String>) -> io::Result<()> {
    let directory = path
        .parent()
        .ok_or_else(|| io::Error::other("extension config has no parent"))?;
    fs::create_dir_all(directory)?;
    let mut contents = "version=1\n".to_owned();
    for id in enabled {
        contents.push_str(&format!("enabled={id}\n"));
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, contents)?;
    fs::rename(temporary, path)
}

fn require_manifest<'a>(
    manifests: &'a BTreeMap<String, ExtensionManifest>,
    id: &str,
) -> Result<&'a ExtensionManifest, Box<dyn std::error::Error>> {
    manifests
        .get(id)
        .ok_or_else(|| format!("unknown extension {id}").into())
}

fn require_enabled_manifest<'a>(
    manifests: &'a BTreeMap<String, ExtensionManifest>,
    enabled: &BTreeSet<String>,
    id: &str,
) -> Result<&'a ExtensionManifest, Box<dyn std::error::Error>> {
    let manifest = require_manifest(manifests, id)?;
    if !enabled.contains(id) {
        return Err(format!("extension {id} is disabled").into());
    }
    Ok(manifest)
}

fn require_shell_extensions() -> Result<(), Box<dyn std::error::Error>> {
    require_shell_extensions_from(Path::new("/etc/outpost/policy.conf"), 0)
}

fn require_shell_extensions_from(
    policy_path: &Path,
    trusted_uid: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    let allowed = match load_machine_policy(policy_path, trusted_uid) {
        Ok(policy) => policy.capability_allowed(WorkspaceCapability::ShellExtensions),
        Err(error) if error.kind() == io::ErrorKind::NotFound => true,
        Err(error) => return Err(error.into()),
    };
    if !allowed {
        return Err("shell extensions are not allowed by the machine policy".into());
    }
    Ok(())
}

fn unit_name(id: &str) -> String {
    format!("outpost-extension-{}", id.replace(['.', '_'], "-"))
}

fn start_extension(manifest: &ExtensionManifest) -> Result<(), Box<dyn std::error::Error>> {
    let capabilities = manifest
        .capabilities
        .iter()
        .map(|capability| capability.label())
        .collect::<Vec<_>>()
        .join(",");
    let status = Command::new("systemd-run")
        .args(["--user", "--quiet"])
        .arg(format!("--unit={}", unit_name(manifest.id.as_str())))
        .args([
            "--property=NoNewPrivileges=yes",
            "--property=PrivateTmp=yes",
            "--property=ProtectSystem=strict",
            "--property=ProtectHome=read-only",
        ])
        .arg(format!(
            "--setenv=OUTPOST_EXTENSION_ID={}",
            manifest.id.as_str()
        ))
        .arg(format!(
            "--setenv=OUTPOST_EXTENSION_CAPABILITIES={capabilities}"
        ))
        .arg(&manifest.executable)
        .status()?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("extension start exited with {status}").into())
    }
}

fn stop_extension(id: &str) -> Result<(), Box<dyn std::error::Error>> {
    let unit = unit_name(id);
    let current = extension_status(id);
    if current == "inactive" || current == "failed" {
        let _ = Command::new("systemctl")
            .args(["--user", "reset-failed", &unit])
            .output();
        return Ok(());
    }
    let status = Command::new("systemctl")
        .args(["--user", "stop", &unit])
        .output()?;
    if status.status.success() || extension_status(id) == "inactive" {
        let _ = Command::new("systemctl")
            .args(["--user", "reset-failed", &unit])
            .output();
        Ok(())
    } else {
        Err(format!("extension stop exited with {}", status.status).into())
    }
}

fn extension_status(id: &str) -> String {
    let output = Command::new("systemctl")
        .args(["--user", "is-active", &unit_name(id)])
        .output();
    output
        .ok()
        .and_then(|output| String::from_utf8(output.stdout).ok())
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "inactive".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt as _;

    #[test]
    fn discovery_is_disabled_by_default_and_config_is_atomic() {
        let root = env::temp_dir().join(format!("outpost-extension-test-{}", std::process::id()));
        let manifests = root.join("manifests");
        fs::create_dir_all(&manifests).unwrap();
        fs::write(
            manifests.join("example.toml"),
            "version=1\nid='org.resf.outpost.Example'\nname='Example'\nexecutable='/bin/true'\ncapabilities=['notifications']\n",
        )
        .unwrap();
        let discovered = discover_manifests(&[manifests]).unwrap();
        assert!(discovered.contains_key("org.resf.outpost.Example"));
        let config = root.join("config/extensions.conf");
        assert!(load_enabled(&config).unwrap().is_empty());
        let enabled = BTreeSet::from(["org.resf.outpost.Example".to_owned()]);
        save_enabled(&config, &enabled).unwrap();
        assert_eq!(load_enabled(&config).unwrap(), enabled);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unit_names_are_bounded_to_valid_manifest_characters() {
        assert_eq!(
            unit_name("org.resf_outpost.Example"),
            "outpost-extension-org-resf-outpost-Example"
        );
    }

    #[test]
    fn extensions_need_the_machine_policy_right() {
        let path = env::temp_dir().join(format!("outpost-extension-policy-{}", std::process::id()));
        let allowed = |contents: String| {
            fs::write(&path, contents).unwrap();
            let owner = fs::metadata(&path).unwrap().uid();
            require_shell_extensions_from(&path, owner).is_ok()
        };
        let policy = |capabilities| {
            format!(
                "version=2\nallowed-profiles=host-access\nallowed-capabilities={capabilities}\nallow-root=no\nallow-network=no\nallow-read-write-shares=no\nrequire-selinux-enforcing=no\nrequired-selinux-policy=any\n"
            )
        };
        assert!(allowed(policy("shell-extensions,theming")));
        assert!(!allowed(policy("theming")));
        assert!(!allowed("version=2\n".to_owned()));
        fs::remove_file(&path).unwrap();
        assert!(require_shell_extensions_from(&path, 0).is_ok());
    }
}
