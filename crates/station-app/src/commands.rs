use crate::cli::{Cli, Command};
use anyhow::Result;
use station_core::config::resolve_data_dir_writable;
use station_core::hook_client::{HookArgs, run_hook_client, run_status_line};
use station_core::hooks_cli::{
    install_agent_hooks_with_data_dir, install_windows_service, is_agent_hooked,
    uninstall_agent_hooks_with_data_dir, uninstall_windows_service_in, windows_startup_dir,
};
use station_core::http::{AppState, HarnessApi, start_http_server};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn is_repo_root(dir: &Path) -> bool {
    dir.join("Cargo.toml").is_file() && dir.join("crates").join("station-app").is_dir()
}

fn is_cargo_target_output(dir: &Path) -> bool {
    let name_matches = dir
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| matches!(n.to_ascii_lowercase().as_str(), "debug" | "release" | "deps"));
    if name_matches {
        return true;
    }
    dir.ancestors().any(|a| {
        a.file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| matches!(n.to_ascii_lowercase().as_str(), "target" | "cargo-target"))
    })
}

fn resolve_install_root_from(exe_path: Option<&Path>, manifest_dir: Option<&Path>) -> PathBuf {
    let repo_from_manifest = manifest_dir
        .and_then(|m| m.parent())
        .and_then(|p| p.parent())
        .filter(|root| is_repo_root(root))
        .map(Path::to_path_buf);

    if let Some(exe_dir) = exe_path.and_then(Path::parent) {
        for ancestor in exe_dir.ancestors() {
            if is_repo_root(ancestor) {
                return ancestor.to_path_buf();
            }
        }
        if exe_dir.join("assets").join("fonts").is_dir() {
            return exe_dir.to_path_buf();
        }
        if is_cargo_target_output(exe_dir)
            && let Some(repo) = repo_from_manifest
        {
            return repo;
        }
        return exe_dir.to_path_buf();
    }

    repo_from_manifest.unwrap_or_else(|| PathBuf::from("."))
}

/// Anchors default runtime `data/` to the workspace repo root (during dev/cargo runs)
/// or the executable's parent directory (when installed/portable) — never arbitrary CWD.
pub fn resolve_install_root() -> PathBuf {
    let exe = std::env::current_exe().ok();
    let manifest = {
        #[cfg(debug_assertions)]
        {
            Some(Path::new(env!("CARGO_MANIFEST_DIR")))
        }
        #[cfg(not(debug_assertions))]
        {
            None
        }
    };
    resolve_install_root_from(exe.as_deref(), manifest)
}

pub fn resolve_runtime_data_dir_with(env_dir: Option<&str>, install_root: &Path) -> PathBuf {
    resolve_data_dir_writable(install_root, env_dir)
}

pub fn resolve_runtime_data_dir() -> PathBuf {
    let root = resolve_install_root();
    let env_dir = std::env::var("OFFICE_DATA_DIR").ok();
    resolve_runtime_data_dir_with(env_dir.as_deref(), &root)
}

pub fn run_cli_command(cli: &Cli, harnesses: Option<Arc<dyn HarnessApi>>) -> Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    rt.block_on(run_cli_async(cli, harnesses))
}

async fn run_cli_async(cli: &Cli, harnesses: Option<Arc<dyn HarnessApi>>) -> Result<()> {
    let bin_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("agents-station.exe"));
    let data_dir = resolve_runtime_data_dir();

    match &cli.command {
        Some(Command::Serve { lan }) => {
            let bind_lan = *lan || cli.lan;
            let host = if bind_lan { "0.0.0.0" } else { cli.host.as_str() };
            let state = Arc::new(AppState::new(data_dir, harnesses)?);
            let handle = start_http_server(state.clone(), host, cli.port).await?;
            println!("Agents Station server listening on http://{}", handle.addr);
            if cli.tunnel {
                let snap = state.tunnel.start(state.clone()).await;
                if let Some(url) = snap.url {
                    println!("Cloudflare quick tunnel: {url}");
                }
            }

            let _ = tokio::signal::ctrl_c().await;
            let _ = handle.shutdown.send(true);
            state.flush_all()?;
            Ok(())
        }
        Some(Command::Hook(args)) => {
            let mut stdin_bytes = Vec::new();
            let _ = std::io::stdin().read_to_end(&mut stdin_bytes);
            let env: HashMap<String, String> = std::env::vars().collect();
            let out = run_hook_client(
                &HookArgs {
                    url: args.url.clone(),
                    r#async: args.r#async,
                    fast: args.fast,
                    wait: args.wait,
                    job: args.job,
                    agent: args.agent.clone(),
                    event: args.event.clone(),
                    response_json: args.response_json,
                },
                &stdin_bytes,
                &env,
            )
            .await;
            if !out.is_empty() {
                print!("{out}");
            }
            Ok(())
        }
        Some(Command::StatusLine) => {
            let mut stdin_bytes = Vec::new();
            let _ = std::io::stdin()
                .take(1024 * 1024)
                .read_to_end(&mut stdin_bytes);
            let out = run_status_line(cli.port, &data_dir, &stdin_bytes).await;
            if !out.is_empty() {
                print!("{out}");
            }
            Ok(())
        }
        Some(Command::Install {
            agent,
            settings,
            service,
            lan,
            no_hooks,
            no_vsix,
            no_service,
        }) => {
            if !*no_hooks {
                let rep = install_agent_hooks_with_data_dir(
                    agent,
                    settings.as_deref(),
                    Some(&data_dir),
                    &bin_path,
                    cli.port,
                )?;
                println!(
                    "{}: installed {} hook(s) in {}",
                    rep.agent,
                    rep.added,
                    rep.settings_path.display()
                );
            }
            if !*no_vsix {
                let home = station_core::config::home_dir();
                let ide_targets = [
                    (".vscode", Some("code")),
                    (".cursor", Some("cursor")),
                    (".windsurf", Some("windsurf")),
                    (".antigravity", None),
                    (".antigravity-ide", None),
                ];
                let mut vsix_installed = 0usize;
                for (dot_dir, cli_bin) in ide_targets {
                    let ide_home = home.join(dot_dir);
                    if ide_home.is_dir()
                        && let Ok(dest) = station_core::store::vsix::install_vsix_via_cli(
                            cli_bin, &ide_home, cli.port,
                        )
                    {
                        println!("VSIX panel installed: {}", dest.display());
                        vsix_installed += 1;
                    }
                }
                if vsix_installed == 0 {
                    println!("VSIX: no local IDE extension directory detected");
                }
            }
            if *service && !*no_service {
                let host = if *lan || cli.lan {
                    "0.0.0.0"
                } else {
                    cli.host.as_str()
                };
                let log_path = data_dir.join("server.log");
                let file = install_windows_service(&bin_path, host, cli.port, &log_path)?;
                println!("Service installed: {}", file.display());
            }
            Ok(())
        }
        Some(Command::Uninstall { agent, settings }) => {
            let removed = uninstall_agent_hooks_with_data_dir(
                agent,
                settings.as_deref(),
                Some(&data_dir),
                cli.port,
            )?;
            println!(
                "{}: {}",
                agent,
                if removed {
                    "hooks removed"
                } else {
                    "no Agents Station hooks found"
                }
            );
            Ok(())
        }
        Some(Command::Service { action, lan }) => {
            let host = if *lan { "0.0.0.0" } else { cli.host.as_str() };
            let log_path = data_dir.join("server.log");
            match action.as_str() {
                "install" => {
                    let file = install_windows_service(&bin_path, host, cli.port, &log_path)?;
                    println!("Service installed: {}", file.display());
                }
                "uninstall" => {
                    let ok = uninstall_windows_service_in(&windows_startup_dir())?;
                    println!(
                        "Service {}",
                        if ok { "removed" } else { "not installed" }
                    );
                }
                _ => {
                    let exists = windows_startup_dir().join("Agents Station.vbs").exists();
                    println!("Service: {}", if exists { "installed" } else { "missing" });
                }
            }
            Ok(())
        }
        Some(Command::Doctor) => {
            println!("Agents Station Doctor (port {})", cli.port);
            let url = format!("http://127.0.0.1:{}/api/doctor", cli.port);
            let live_doc = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(2))
                .build()
                .ok()
                .map(|c| c.get(&url).send());
            let mut printed_live = false;
            if let Some(fut) = live_doc
                && let Ok(resp) = fut.await
                && resp.status().is_success()
                && let Ok(v) = resp.json::<serde_json::Value>().await
            {
                printed_live = true;
                println!("  server:      online ({})", v["platform"].as_str().unwrap_or("unknown"));
                println!("  sessions:    {}", v["sessions"].as_u64().unwrap_or(0));
                println!("  vsix:        {}", v["vsix"].as_u64().unwrap_or(0));
                println!("  antigravity: {} recent run(s)", v["antigravityRuns"].as_u64().unwrap_or(0));
                if let Some(hooks) = v.get("hooks").and_then(|h| h.as_object()) {
                    for (k, ok) in hooks {
                        println!(
                            "  {k:<12} hooks: {}",
                            if ok.as_bool().unwrap_or(false) { "ok" } else { "missing" }
                        );
                    }
                }
            }
            if !printed_live {
                println!("  server:      offline");
                for agent in ["claude", "codex", "antigravity", "opencode"] {
                    let hooked = is_agent_hooked(agent, None, cli.port);
                    println!("  {agent:<12} hooks: {}", if hooked { "ok" } else { "missing" });
                }
            }
            Ok(())
        }
        Some(Command::Hooks { action, agent, settings }) => {
            match action.as_str() {
                "install" => {
                    let rep = install_agent_hooks_with_data_dir(
                        agent,
                        settings.as_deref(),
                        Some(&data_dir),
                        &bin_path,
                        cli.port,
                    )?;
                    println!(
                        "{}: installed {} hook(s) in {}",
                        rep.agent,
                        rep.added,
                        rep.settings_path.display()
                    );
                }
                "uninstall" | "remove" => {
                    let removed = uninstall_agent_hooks_with_data_dir(
                        agent,
                        settings.as_deref(),
                        Some(&data_dir),
                        cli.port,
                    )?;
                    println!(
                        "{}: {}",
                        agent,
                        if removed {
                            "hooks removed"
                        } else {
                            "no Agents Station hooks found"
                        }
                    );
                }
                _ => {
                    for a in ["claude", "codex", "antigravity", "opencode"] {
                        let hooked = is_agent_hooked(a, None, cli.port);
                        println!("  {a:<12} {}", if hooked { "installed" } else { "missing" });
                    }
                }
            }
            Ok(())
        }
        Some(Command::Pin) => {
            let auth = station_core::auth::AuthStore::load_or_init(&data_dir)?;
            println!("Current pairing PIN: {}", auth.current_pin());
            Ok(())
        }
        Some(Command::ResetPin) => {
            let auth = station_core::auth::AuthStore::load_or_init(&data_dir)?;
            let pin = auth.regenerate_pin()?;
            println!("New pairing PIN: {pin}");
            Ok(())
        }
        None | Some(Command::Gui) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_CWD_TEST_LOCK: Mutex<()> = Mutex::new(());

    struct RestoreCwd(PathBuf);
    impl Drop for RestoreCwd {
        fn drop(&mut self) {
            let _ = std::env::set_current_dir(&self.0);
        }
    }

    #[test]
    fn resolve_runtime_data_dir_ignores_unrelated_temp_cwd_when_env_unset() {
        let _serial = ENV_CWD_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let orig = std::env::current_dir().unwrap();
        let _guard = RestoreCwd(orig);
        let tmp = tempfile::tempdir().unwrap();
        std::env::set_current_dir(tmp.path()).unwrap();

        let install_root = resolve_install_root();
        let resolved = resolve_runtime_data_dir_with(None, &install_root);

        assert_ne!(
            resolved,
            tmp.path().join("data"),
            "data_dir must not anchor to arbitrary CWD"
        );
        assert_eq!(resolved, install_root.join("data"));

        let custom = tmp.path().join("override-data");
        assert_eq!(
            resolve_runtime_data_dir_with(custom.to_str(), &install_root),
            custom
        );
    }

    #[test]
    fn resolve_install_root_anchors_installed_exe_to_exe_parent() {
        let tmp = tempfile::tempdir().unwrap();
        let installed_exe = tmp.path().join("agents-station.exe");
        let root = resolve_install_root_from(Some(&installed_exe), None);
        assert_eq!(root, tmp.path());
    }

    #[test]
    fn resolve_runtime_data_dir_falls_back_when_install_root_unwritable() {
        let tmp = tempfile::tempdir().unwrap();
        let blocking_file = tmp.path().join("readonly-root");
        std::fs::write(&blocking_file, b"file").unwrap();
        assert_eq!(
            resolve_runtime_data_dir_with(None, &blocking_file),
            station_core::config::fallback_user_data_dir()
        );
    }
}
