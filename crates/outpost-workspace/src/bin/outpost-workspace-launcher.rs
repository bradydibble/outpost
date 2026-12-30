use std::{
    env,
    ffi::OsString,
    fs,
    io::Write,
    os::fd::{AsRawFd, OwnedFd},
    os::unix::process::CommandExt,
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
    std::process::exit(run_and_report(&mut std::io::stderr()));
}

fn run_and_report(stderr: &mut impl Write) -> i32 {
    // The parent treats readiness EOF as failed startup and kills the launcher.
    // Keep this descriptor alive across run() returning Err so the diagnostic
    // reaches stderr before EOF can trigger that cleanup.
    let mut readiness = None;
    match run(&mut readiness) {
        Ok(Some(code)) => code,
        Ok(None) => 0,
        Err(error) => {
            let _ = stderr.write_all(format!("outpost-workspace-launcher: {error}\n").as_bytes());
            1
        }
    }
}

fn run(startup_readiness: &mut Option<OwnedFd>) -> Result<Option<i32>, Box<dyn std::error::Error>> {
    verify_session_parent()?;
    let control = env::var_os("OUTPOST_WORKSPACE_CONTROL_FD")
        .ok_or("missing Workspace control descriptor")?;
    let control = owned_fd_from_argument(&control)?;
    set_close_on_exec(control.as_raw_fd())?;
    let readiness = env::var_os("OUTPOST_WORKSPACE_READY_FD")
        .ok_or("missing Workspace readiness descriptor")?;
    *startup_readiness = Some(owned_fd_from_argument(&readiness)?);
    let readiness = startup_readiness
        .as_ref()
        .expect("readiness descriptor set");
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
        drop(startup_readiness.take());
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

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;
    use std::{
        io::{self, Read},
        os::unix::net::UnixStream,
    };

    struct ErrorSink {
        readiness_peer: UnixStream,
        diagnostic: Vec<u8>,
    }

    impl Write for ErrorSink {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            // Pause exactly where stderr would be written. EOF here lets the
            // parent kill us before this diagnostic is delivered. No sleeps or
            // scheduler-dependent racing are needed to expose that ordering.
            let mut byte = [0];
            let result = self.readiness_peer.read(&mut byte);
            assert!(
                matches!(result, Err(ref error) if error.kind() == io::ErrorKind::WouldBlock),
                "readiness closed before diagnostic delivery: {result:?}"
            );
            self.diagnostic.extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn startup_error_is_reported_before_readiness_eof() {
        const CHILD_PEER: &str = "OUTPOST_TEST_ERROR_READINESS_PEER";
        if let Some(peer) = env::var_os(CHILD_PEER) {
            // Parent releases its duplicate descriptors before this assertion.
            io::stdin().read_exact(&mut [0]).unwrap();
            let peer = UnixStream::from(owned_fd_from_argument(&peer).unwrap());
            peer.set_nonblocking(true).unwrap();
            let mut sink = ErrorSink {
                readiness_peer: peer,
                diagnostic: Vec::new(),
            };
            assert_eq!(run_and_report(&mut sink), 1);
            assert!(
                String::from_utf8(sink.diagnostic)
                    .unwrap()
                    .starts_with("outpost-workspace-launcher: ")
            );
            // Reporting completion releases readiness, allowing normal parent
            // failure cleanup to proceed rather than waiting for its timeout.
            assert_eq!(sink.readiness_peer.read(&mut [0]).unwrap(), 0);
            return;
        }

        // Isolate descriptor/environment setup from parallel Cargo tests. The
        // child exercises the real run() error path, failing policy parsing
        // before any privileged namespace or filesystem operation.
        let (peer, readiness) = UnixStream::pair().unwrap();
        let (_control_peer, control) = UnixStream::pair().unwrap();
        for fd in [peer.as_raw_fd(), readiness.as_raw_fd(), control.as_raw_fd()] {
            clear_close_on_exec(fd).unwrap();
        }
        let mut child = Command::new(env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::startup_error_is_reported_before_readiness_eof",
                "--nocapture",
            ])
            .env(CHILD_PEER, peer.as_raw_fd().to_string())
            .env(
                "OUTPOST_WORKSPACE_READY_FD",
                readiness.as_raw_fd().to_string(),
            )
            .env(
                "OUTPOST_WORKSPACE_CONTROL_FD",
                control.as_raw_fd().to_string(),
            )
            .env("OUTPOST_WORKSPACE_POLICY", "invalid-policy")
            .env(
                "OUTPOST_TEST_WORKSPACE_SUPERVISOR",
                "/unused-test-supervisor",
            )
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        drop(readiness);
        drop(control);
        drop(peer);
        child.stdin.take().unwrap().write_all(b"g").unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
