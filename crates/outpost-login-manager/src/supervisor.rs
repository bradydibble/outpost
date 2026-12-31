use std::{
    collections::BTreeMap,
    ffi::{CString, OsStr},
    fs, io,
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::process::CommandExt,
    },
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    thread,
    time::{Duration, Instant},
};

use crate::{AuthenticatedIdentity, Session};

pub const ACTIVE_SESSION_PATH: &str = "/run/outpost/active-session-v1";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActiveSession {
    pub pid: u32,
    pub uid: u32,
    pub start_time: u64,
}

pub fn session_environment(
    identity: &AuthenticatedIdentity,
    inherited: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let runtime = inherited
        .get("XDG_RUNTIME_DIR")
        .cloned()
        .unwrap_or_else(|| format!("/run/user/{}", identity.uid));
    BTreeMap::from([
        ("HOME".to_owned(), identity.home.clone()),
        ("LOGNAME".to_owned(), identity.username.clone()),
        ("USER".to_owned(), identity.username.clone()),
        ("SHELL".to_owned(), identity.shell.clone()),
        (
            "PATH".to_owned(),
            "/usr/sbin:/usr/bin:/usr/local/sbin:/usr/local/bin".to_owned(),
        ),
        ("XDG_RUNTIME_DIR".to_owned(), runtime),
        ("XDG_SESSION_TYPE".to_owned(), "wayland".to_owned()),
        ("XDG_CURRENT_DESKTOP".to_owned(), "Outpost".to_owned()),
        ("XDG_SESSION_DESKTOP".to_owned(), "outpost".to_owned()),
        ("LIBSEAT_BACKEND".to_owned(), "logind".to_owned()),
    ])
}

pub fn spawn_session(session: &Session, identity: &AuthenticatedIdentity) -> io::Result<Child> {
    let mut command = Command::new(session.program());
    command
        .args(&session.command[1..])
        .current_dir(&identity.home)
        .env_clear()
        .envs(&identity.environment)
        .envs(session_environment(identity, &identity.environment))
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());

    let username = CString::new(identity.username.as_bytes())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "invalid username"))?;
    let uid = identity.uid;
    let gid = identity.gid;
    let manager_pid = i32::try_from(std::process::id())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid manager PID"))?;
    // SAFETY: this closure runs after fork and before exec. It performs only
    // libc identity operations using captured POD/CString storage.
    unsafe {
        command.pre_exec(move || {
            if libc::setpgid(0, 0) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::initgroups(username.as_ptr(), gid) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::setgid(gid) != 0 || libc::setuid(uid) != 0 {
                return Err(io::Error::last_os_error());
            }
            // Linux clears a parent-death signal when credentials change, so
            // arm it only after the final UID/GID transition.
            if libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM) != 0 {
                return Err(io::Error::last_os_error());
            }
            if libc::getppid() != manager_pid {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    "login manager exited during session startup",
                ));
            }
            Ok(())
        });
    }
    command.spawn()
}

pub fn terminate_session(child: &mut Child) -> io::Result<ExitStatus> {
    let descendants = session_descendants(child.id())?;
    let process_group = i32::try_from(child.id())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid child PID"))?;
    // SAFETY: a negative PID targets the session process group created before exec.
    if unsafe { libc::kill(-process_group, libc::SIGTERM) } != 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(error);
        }
    }
    let deadline = Instant::now() + Duration::from_millis(500);
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            child.kill()?;
            break child.wait()?;
        }
        thread::sleep(Duration::from_millis(10));
    };
    let group_result = cleanup_session_process_group(process_group);
    cleanup_descendants(&descendants)?;
    group_result?;
    Ok(status)
}

// Snapshot exact process identities before killing the leader/supervisors.
// Applications may have their own process group and become reparented at exit.
fn session_descendants(leader: u32) -> io::Result<Vec<ActiveSession>> {
    let mut pending = vec![leader];
    let mut result = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    while let Some(parent) = pending.pop() {
        let tasks = match fs::read_dir(format!("/proc/{parent}/task")) {
            Ok(tasks) => tasks,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        for task in tasks {
            let children = match fs::read_to_string(task?.path().join("children")) {
                Ok(children) => children,
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                Err(e) => return Err(e),
            };
            for pid in children
                .split_ascii_whitespace()
                .filter_map(|p| p.parse::<u32>().ok())
            {
                if !seen.insert(pid) {
                    continue;
                }
                let stat = match fs::read_to_string(format!("/proc/{pid}/stat")) {
                    Ok(stat) => stat,
                    Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                    Err(e) => return Err(e),
                };
                let fields: Vec<_> = stat
                    .rsplit_once(") ")
                    .map(|(_, s)| s.split_ascii_whitespace().collect())
                    .unwrap_or_default();
                // A PID from the children listing could have exited/recycled.
                // Only record it if it still belongs to the traversed parent.
                if fields.get(1).and_then(|s| s.parse::<u32>().ok()) != Some(parent) {
                    continue;
                }
                if let Some(start_time) = fields.get(19).and_then(|s| s.parse().ok()) {
                    result.push(ActiveSession {
                        pid,
                        uid: 0,
                        start_time,
                    });
                    pending.push(pid);
                }
            }
        }
    }
    Ok(result)
}

fn cleanup_descendants(descendants: &[ActiveSession]) -> io::Result<()> {
    for process in descendants.iter().rev() {
        signal_recorded_process(process, libc::SIGTERM)?;
    }
    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline
        && descendants
            .iter()
            .any(|p| process_start_time(p.pid).is_ok_and(|start| start == p.start_time))
    {
        thread::sleep(Duration::from_millis(10));
    }
    for process in descendants.iter().rev() {
        terminate_recorded_process(process)?;
    }
    Ok(())
}

pub fn cleanup_session_process_group(process_group: i32) -> io::Result<()> {
    if process_group <= 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid session group",
        ));
    }
    let descendants = session_descendants(process_group as u32)?;
    if !process_group_exists(process_group)? {
        return cleanup_descendants(&descendants);
    }
    signal_process_group(process_group, libc::SIGTERM)?;
    let exited = wait_for_process_group_exit(process_group, Duration::from_millis(500))?;
    // Independent application groups must not outlive the desktop even when
    // the compositor's own group has already disappeared.
    cleanup_descendants(&descendants)?;
    if exited {
        return Ok(());
    }
    signal_process_group(process_group, libc::SIGKILL)?;
    if wait_for_process_group_exit(process_group, Duration::from_millis(500))? {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "session process group did not exit",
        ))
    }
}

fn signal_process_group(process_group: i32, signal: i32) -> io::Result<()> {
    // SAFETY: the negative PID targets only the dedicated session process group.
    if unsafe { libc::kill(-process_group, signal) } == 0 {
        return Ok(());
    }
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(libc::ESRCH) {
        Ok(())
    } else {
        Err(error)
    }
}

fn process_group_exists(process_group: i32) -> io::Result<bool> {
    // SAFETY: signal zero performs a permission/existence probe without delivery.
    if unsafe { libc::kill(-process_group, 0) } == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ESRCH) => Ok(false),
        Some(libc::EPERM) => Ok(true),
        _ => Err(error),
    }
}

fn wait_for_process_group_exit(process_group: i32, timeout: Duration) -> io::Result<bool> {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !process_group_exists(process_group)? {
            return Ok(true);
        }
        thread::sleep(Duration::from_millis(10));
    }
    Ok(!process_group_exists(process_group)?)
}

pub fn process_start_time(pid: u32) -> io::Result<u64> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let (_, remainder) = stat
        .rsplit_once(") ")
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid process stat"))?;
    remainder
        .split_ascii_whitespace()
        .nth(19)
        .and_then(|value| value.parse().ok())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "missing process start time"))
}

pub fn write_active_session(path: &Path, session: &ActiveSession) -> io::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "record has no parent"))?;
    fs::create_dir_all(parent)?;
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    fs::write(
        &temporary,
        format!(
            "v1\npid={}\nuid={}\nstart_time={}\n",
            session.pid, session.uid, session.start_time
        ),
    )?;
    fs::set_permissions(
        &temporary,
        std::os::unix::fs::PermissionsExt::from_mode(0o644),
    )?;
    fs::rename(temporary, path)
}

pub fn read_active_session(path: &Path) -> io::Result<ActiveSession> {
    let contents = fs::read_to_string(path)?;
    let mut pid = None;
    let mut uid = None;
    let mut start_time = None;
    for line in contents.lines().skip(1) {
        if let Some(value) = line.strip_prefix("pid=") {
            pid = value.parse().ok();
        } else if let Some(value) = line.strip_prefix("uid=") {
            uid = value.parse().ok();
        } else if let Some(value) = line.strip_prefix("start_time=") {
            start_time = value.parse().ok();
        }
    }
    match (contents.lines().next(), pid, uid, start_time) {
        (Some("v1"), Some(pid), Some(uid), Some(start_time)) => Ok(ActiveSession {
            pid,
            uid,
            start_time,
        }),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid active-session record",
        )),
    }
}

pub fn remove_active_session(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn cleanup_recorded_session(path: &Path) -> io::Result<Option<ActiveSession>> {
    let record = match read_active_session(path) {
        Ok(record) => record,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            remove_active_session(path)?;
            return Err(error);
        }
    };
    // Apply the same PID-reuse and replacement-record protection on service
    // restart as on normal logout. Never kill an unrelated recycled group.
    cleanup_ended_session(path, &record)?;
    Ok(Some(record))
}

/// Signal the exact broker process through a pidfd, never a recycled PID.
pub fn terminate_recorded_process(record: &ActiveSession) -> io::Result<()> {
    signal_recorded_process(record, libc::SIGKILL)
}

fn signal_recorded_process(record: &ActiveSession, signal: i32) -> io::Result<()> {
    if record.pid <= 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid child PID",
        ));
    }
    // SAFETY: pidfd_open has no pointer arguments; a successful fd is newly owned.
    let raw = unsafe { libc::syscall(libc::SYS_pidfd_open, record.pid, 0) };
    if raw < 0 {
        let error = io::Error::last_os_error();
        return if error.raw_os_error() == Some(libc::ESRCH) {
            Ok(())
        } else {
            Err(error)
        };
    }
    let fd = unsafe { OwnedFd::from_raw_fd(raw as i32) };
    match process_start_time(record.pid) {
        Ok(start) if start != record.start_time => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    }
    // The worker normally reaps its child. On worker death init inherits it.
    // SIGKILL is the same bounded final teardown used by terminate_child.
    if unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            fd.as_raw_fd(),
            signal,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    } < 0
    {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(libc::ESRCH) {
            return Err(error);
        }
    }
    Ok(())
}

/// Final cleanup belongs to the surviving manager, not only the PAM worker.
/// The manager is the sole cycle owner; no next worker starts during this call.
/// Never signal a reused leader PID or remove a replacement session record.
pub fn cleanup_ended_session(path: &Path, expected: &ActiveSession) -> io::Result<()> {
    match read_active_session(path) {
        Ok(current) if current != *expected => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let same_group = match process_start_time(expected.pid) {
        Ok(start) => start == expected.start_time,
        // A dead leader can leave descendants in its original process group.
        Err(error) if error.kind() == io::ErrorKind::NotFound => true,
        Err(error) => return Err(error),
    };
    if same_group {
        let group = i32::try_from(expected.pid)
            .ok()
            .filter(|pid| *pid > 1)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "invalid session PID"))?;
        cleanup_session_process_group(group)?;
    }
    match read_active_session(path) {
        Ok(current) if current == *expected => remove_active_session(path),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

pub fn validate_active_session(record: &ActiveSession, expected_parent: u32) -> io::Result<()> {
    if record.pid != expected_parent || process_start_time(record.pid)? != record.start_time {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "process is outside the active Outpost session",
        ));
    }
    Ok(())
}

pub fn command_name(command: &OsStr) -> String {
    Path::new(command)
        .file_name()
        .unwrap_or(command)
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::CommandExt;

    fn identity() -> AuthenticatedIdentity {
        AuthenticatedIdentity {
            username: "alice".to_owned(),
            uid: 1001,
            gid: 1002,
            home: "/home/alice".to_owned(),
            shell: "/bin/bash".to_owned(),
            environment: BTreeMap::from([(
                "XDG_RUNTIME_DIR".to_owned(),
                "/run/user/1001".to_owned(),
            )]),
        }
    }

    #[test]
    fn environment_is_owned_by_the_authenticated_identity() {
        let environment = session_environment(&identity(), &identity().environment);
        assert_eq!(environment["HOME"], "/home/alice");
        assert_eq!(environment["USER"], "alice");
        assert_eq!(environment["XDG_RUNTIME_DIR"], "/run/user/1001");
        assert_eq!(environment["XDG_SESSION_TYPE"], "wayland");
    }

    #[test]
    fn active_session_record_round_trips_and_rejects_corruption() {
        let directory = std::env::temp_dir().join(format!(
            "outpost-active-session-test-{}",
            std::process::id()
        ));
        let path = directory.join("active");
        let record = ActiveSession {
            pid: 42,
            uid: 1001,
            start_time: 99,
        };
        write_active_session(&path, &record).unwrap();
        assert_eq!(read_active_session(&path).unwrap(), record);
        fs::write(&path, "broken\n").unwrap();
        assert_eq!(
            read_active_session(&path).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn ended_session_cleanup_preserves_replacement_and_reused_pid() {
        let directory =
            std::env::temp_dir().join(format!("outpost-ended-session-test-{}", std::process::id()));
        let path = directory.join("active");
        // Deliberately target this test process with a mismatching start time.
        // Cleanup must neither signal it nor remove a newer registration.
        let current = ActiveSession {
            pid: std::process::id(),
            uid: unsafe { libc::getuid() },
            start_time: process_start_time(std::process::id()).unwrap(),
        };
        let old = ActiveSession {
            start_time: current.start_time + 1,
            ..current.clone()
        };
        write_active_session(&path, &current).unwrap();
        cleanup_ended_session(&path, &old).unwrap();
        assert_eq!(read_active_session(&path).unwrap(), current);
        write_active_session(&path, &old).unwrap();
        cleanup_recorded_session(&path).unwrap();
        assert!(!path.exists());
        cleanup_ended_session(&path, &old).unwrap();
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn broker_cleanup_targets_exact_process_identity() {
        let mut child = Command::new("/bin/sleep").arg("30").spawn().unwrap();
        let record = ActiveSession {
            pid: child.id(),
            uid: unsafe { libc::getuid() },
            start_time: process_start_time(child.id()).unwrap(),
        };
        let wrong = ActiveSession {
            start_time: record.start_time + 1,
            ..record.clone()
        };
        terminate_recorded_process(&wrong).unwrap();
        assert!(child.try_wait().unwrap().is_none());
        terminate_recorded_process(&record).unwrap();
        assert!(!child.wait().unwrap().success());
        terminate_recorded_process(&record).unwrap();
    }

    #[test]
    fn cleanup_removes_applications_in_independent_process_groups() {
        let dir =
            std::env::temp_dir().join(format!("outpost-detached-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let pidfile = dir.join("app");
        let mut leader = Command::new("python3")
            .args(["-c", "import os,signal,subprocess,sys,time; p=subprocess.Popen(['sleep','60'],start_new_session=True); signal.signal(signal.SIGTERM,lambda *a: (p.wait(),sys.exit(0))); open(sys.argv[1],'w').write(str(p.pid)); time.sleep(60)"])
            .arg(&pidfile).process_group(0).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !pidfile.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        let app: u32 = fs::read_to_string(&pidfile).unwrap().parse().unwrap();
        let record = ActiveSession {
            pid: leader.id(),
            uid: unsafe { libc::getuid() },
            start_time: process_start_time(leader.id()).unwrap(),
        };
        let path = dir.join("active");
        write_active_session(&path, &record).unwrap();
        // Reap the leader concurrently, just as the PAM worker does.
        let reap = thread::spawn(move || leader.wait().unwrap());
        cleanup_recorded_session(&path).unwrap();
        let _status = reap.join().unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while process_start_time(app).is_ok() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!path.exists());
        assert!(
            process_start_time(app).is_err(),
            "independent application survived session stop"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn current_process_start_time_is_stable() {
        let first = process_start_time(std::process::id()).unwrap();
        assert!(first > 0);
        assert_eq!(process_start_time(std::process::id()).unwrap(), first);
    }

    #[test]
    fn session_process_group_cleanup_removes_orphaned_descendants() {
        let directory = std::env::temp_dir().join(format!(
            "outpost-session-cleanup-test-{}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        let descendant_path = directory.join("descendant");
        let script = format!(
            "sleep 30 & printf '%s' $! > '{}'",
            descendant_path.display()
        );
        let mut command = Command::new("/bin/sh");
        command.arg("-c").arg(script);
        // SAFETY: the test child creates a private process group before exec.
        unsafe {
            command.pre_exec(|| {
                if libc::setpgid(0, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut leader = command.spawn().unwrap();
        let process_group = i32::try_from(leader.id()).unwrap();
        let leader_start_time = process_start_time(leader.id()).unwrap();
        assert!(leader.wait().unwrap().success());
        let descendant = fs::read_to_string(&descendant_path)
            .unwrap()
            .parse::<i32>()
            .unwrap();
        assert!(process_group_exists(process_group).unwrap());

        let active_path = directory.join("active");
        write_active_session(
            &active_path,
            &ActiveSession {
                pid: u32::try_from(process_group).unwrap(),
                uid: unsafe { libc::getuid() },
                start_time: leader_start_time,
            },
        )
        .unwrap();
        let cleaned = read_active_session(&active_path).unwrap();
        cleanup_ended_session(&active_path, &cleaned).unwrap();
        assert!(cleanup_recorded_session(&active_path).unwrap().is_none());

        assert!(!process_group_exists(process_group).unwrap());
        assert_eq!(cleaned.pid, u32::try_from(process_group).unwrap());
        assert!(!active_path.exists());
        // SAFETY: signal zero checks whether the recorded descendant still exists.
        assert_eq!(unsafe { libc::kill(descendant, 0) }, -1);
        assert_eq!(io::Error::last_os_error().raw_os_error(), Some(libc::ESRCH));
        fs::remove_dir_all(directory).unwrap();
    }
}
