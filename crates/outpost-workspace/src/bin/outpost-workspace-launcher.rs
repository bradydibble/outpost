use std::{
    env, ffi::OsString, fs, io::Write, os::fd::AsRawFd, os::unix::process::CommandExt,
    process::Command,
};

use outpost_platform::WorkspacePolicy;
use outpost_workspace::{
    clear_close_on_exec,
    isolation::{
        IsolationPlan, apply, finalize_privileges, fork_pid_namespace_child,
        prepare_system_bus_proxy, wait_for_namespace_child,
    },
    network::NetworkLease,
    owned_fd_from_argument,
    portals::{PRIVATE_FLATPAK_DIR, PortalSession, SERVICE_PIDS_ENV},
    set_close_on_exec,
};

fn main() {
    match run() {
        Ok(Some(code)) => std::process::exit(code),
        Ok(None) => {}
        Err(error) => {
            let _ = std::io::stderr()
                .write_all(format!("outpost-workspace-launcher: {error}\n").as_bytes());
            std::process::exit(1);
        }
    }
}

fn run() -> Result<Option<i32>, Box<dyn std::error::Error>> {
    verify_session_parent()?;
    let control = env::var_os("OUTPOST_WORKSPACE_CONTROL_FD")
        .ok_or("missing Workspace control descriptor")?;
    let control = owned_fd_from_argument(&control)?;
    set_close_on_exec(control.as_raw_fd())?;
    let readiness = env::var_os("OUTPOST_WORKSPACE_READY_FD")
        .ok_or("missing Workspace readiness descriptor")?;
    let readiness = owned_fd_from_argument(&readiness)?;
    set_close_on_exec(readiness.as_raw_fd())?;
    let policy = env::var("OUTPOST_WORKSPACE_POLICY").map_err(|_| "missing Workspace policy")?;
    let policy = WorkspacePolicy::parse(&policy)?;
    let plan = IsolationPlan::from_policy(&policy)?;
    let mut network_lease = plan
        .network_broker
        .then(|| NetworkLease::authorize(policy.workspace().get()))
        .transpose()
        .map_err(|e| format!("authorize Workspace network: {e}"))?;
    apply(plan, policy.workspace().get(), policy.shares())
        .map_err(|e| format!("prepare Workspace isolation: {e}"))?;
    if let Some(network_lease) = network_lease.as_mut() {
        network_lease
            .attach_namespace()
            .map_err(|e| format!("attach Workspace network: {e}"))?;
    }
    let system_bus_proxy = prepare_system_bus_proxy(plan, &policy)
        .map_err(|e| format!("prepare Workspace system bus: {e}"))?;
    if let Some(child) = fork_pid_namespace_child(plan.pid_namespace)
        .map_err(|e| format!("start Workspace process namespace: {e}"))?
    {
        drop(control);
        drop(readiness);
        #[cfg(target_os = "linux")]
        drop(network_lease);
        #[cfg(not(target_os = "linux"))]
        let _ = network_lease;
        finalize_privileges(plan).map_err(|e| format!("seal Workspace privileges: {e}"))?;
        let status = wait_for_namespace_child(child)?;
        return Ok(Some(wait_status_code(status)));
    }
    let portals =
        PortalSession::prepare(plan, system_bus_proxy.as_ref().map(|proxy| proxy.address()))
            .map_err(|e| format!("prepare Workspace portals: {e}"))?;
    finalize_privileges(plan).map_err(|e| format!("seal Workspace privileges: {e}"))?;

    let mut command = Command::new(supervisor_program()?);
    command
        .env_remove("OUTPOST_TEST_WORKSPACE_SUPERVISOR")
        .env_remove(SERVICE_PIDS_ENV)
        .env(
            "OUTPOST_WORKSPACE_CONTROL_FD",
            control.as_raw_fd().to_string(),
        )
        .env(
            "OUTPOST_WORKSPACE_READY_FD",
            readiness.as_raw_fd().to_string(),
        )
        .env("OUTPOST_WORKSPACE_POLICY", policy.canonical());
    if let Some(network_lease) = network_lease.as_ref() {
        command.env(
            "OUTPOST_WORKSPACE_NETWORK_LEASE_FD",
            network_lease.as_raw_fd().to_string(),
        );
    }
    if let Some(system_bus_proxy) = system_bus_proxy.as_ref() {
        command.env("DBUS_SYSTEM_BUS_ADDRESS", system_bus_proxy.address());
    }
    if plan.private_writable_paths {
        // Never retain a host-user installation path inside a private home.
        command.env_remove("FLATPAK_USER_DIR");
        if std::path::Path::new(PRIVATE_FLATPAK_DIR).is_dir() {
            command.env("FLATPAK_USER_DIR", PRIVATE_FLATPAK_DIR);
        }
    }
    if let Some(portals) = portals.as_ref() {
        portals.configure(&mut command);
    }
    // Only the supervisor keeps these, the bus proxy and portals started above do not.
    clear_close_on_exec(control.as_raw_fd())?;
    clear_close_on_exec(readiness.as_raw_fd())?;
    let error = command.exec();
    Err(error.into())
}

fn verify_session_parent() -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(debug_assertions)]
    if env::var_os("OUTPOST_TEST_WORKSPACE_SUPERVISOR").is_some() {
        return Ok(());
    }
    let parent = unsafe { libc::getppid() };
    let comm = fs::read_to_string(format!("/proc/{parent}/comm"))?;
    if comm.trim() != "outpost-composi" {
        return Err("Workspace launcher parent is not the Outpost compositor".into());
    }
    let record = active_session_record()?;
    if record.0 != parent || record.1 != process_start_time(parent)? {
        return Err("Workspace launcher is outside the active Outpost session".into());
    }
    Ok(())
}

fn active_session_record() -> Result<(i32, u64), Box<dyn std::error::Error>> {
    let contents = fs::read_to_string("/run/outpost/active-session-v1")?;
    let pid = contents
        .lines()
        .find_map(|line| line.strip_prefix("pid="))
        .ok_or("active session PID is absent")?
        .parse()?;
    let start_time = contents
        .lines()
        .find_map(|line| line.strip_prefix("start_time="))
        .ok_or("active session start time is absent")?
        .parse()?;
    Ok((pid, start_time))
}

fn process_start_time(pid: i32) -> Result<u64, Box<dyn std::error::Error>> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    stat.rsplit_once(") ")
        .and_then(|(_, fields)| fields.split_ascii_whitespace().nth(19))
        .ok_or_else(|| std::io::Error::other("process start time is absent"))?
        .parse()
        .map_err(Into::into)
}

fn supervisor_program() -> Result<OsString, Box<dyn std::error::Error>> {
    #[cfg(debug_assertions)]
    if let Some(program) = env::var_os("OUTPOST_TEST_WORKSPACE_SUPERVISOR") {
        if !std::path::Path::new(&program).is_absolute() {
            return Err("test Workspace supervisor path must be absolute".into());
        }
        return Ok(program);
    }
    Ok(OsString::from(
        "/usr/local/bin/outpost-workspace-supervisor",
    ))
}
fn wait_status_code(status: i32) -> i32 {
    if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else if libc::WIFSIGNALED(status) {
        128 + libc::WTERMSIG(status)
    } else {
        1
    }
}
