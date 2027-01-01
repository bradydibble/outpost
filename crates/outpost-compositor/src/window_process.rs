//! Bind force-quit to the Wayland peer, never an app name or an untrusted PID.
use super::*;
use std::os::{fd::FromRawFd, unix::fs::MetadataExt};

pub fn authorized(requesting: Option<usize>, workspace: usize, locked: bool) -> bool {
    requesting == Some(workspace) && !locked
}

pub enum Target {
    InheritedSocket(u64),
    Peer { pid: u32, handle: OwnedFd },
    Unavailable,
}

impl Target {
    pub fn inherited(stream: &UnixStream) -> Self {
        fs::metadata(format!("/proc/self/fd/{}", stream.as_raw_fd()))
            .map(|stat| Self::InheritedSocket(stat.ino()))
            .unwrap_or(Self::Unavailable)
    }

    pub fn peer(stream: &UnixStream, pid: u32) -> Self {
        let mut fd: libc::c_int = -1;
        let mut len = std::mem::size_of_val(&fd) as libc::socklen_t;
        // Linux SO_PEERPIDFD (77) returns a stable handle to the actual socket
        // peer, including when it has already exited. No PID lookup/reuse race.
        let result = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                77,
                (&mut fd as *mut libc::c_int).cast(),
                &mut len,
            )
        };
        if result == 0 && fd >= 0 {
            Self::Peer {
                pid,
                handle: unsafe { OwnedFd::from_raw_fd(fd) },
            }
        } else {
            Self::Unavailable
        }
    }

    pub fn kill(&self, supervisor: u32) -> io::Result<()> {
        let processes = read_process_tree()?;
        let members = process_tree_members(supervisor, &processes);
        let mut targets = Vec::new();
        match self {
            Self::Peer { pid, handle } if *pid != supervisor && members.contains(pid) => {
                signal(handle, 0)?;
                targets.push((*pid, handle.try_clone()?));
            }
            Self::InheritedSocket(inode) => {
                // Socket-pair credentials describe the compositor that created
                // it, not the launched application. Resolve only holders inside
                // this Workspace, pin each PID, then recheck socket ownership.
                for pid in members.iter().copied().filter(|pid| *pid != supervisor) {
                    if owns_socket(pid, *inode) {
                        let Ok(handle) = pin(pid) else { continue };
                        if owns_socket(pid, *inode) {
                            targets.push((pid, handle));
                        }
                    }
                }
            }
            _ => {}
        }
        if targets.is_empty() {
            return Err(io::Error::other(
                "The application's process is no longer available.",
            ));
        }
        // Signal only the verified application connection owners.
        for (_, handle) in targets {
            if let Err(error) = signal(&handle, libc::SIGKILL)
                && error.raw_os_error() != Some(libc::ESRCH)
            {
                return Err(error);
            }
        }
        Ok(())
    }
}

fn owns_socket(pid: u32, inode: u64) -> bool {
    let target = PathBuf::from(format!("socket:[{inode}]"));
    fs::read_dir(format!("/proc/{pid}/fd")).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| fs::read_link(entry.path()).is_ok_and(|link| link == target))
    })
}

fn pin(pid: u32) -> io::Result<OwnedFd> {
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, pid, 0) };
    if fd < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
    }
}

fn signal(handle: &OwnedFd, signal: i32) -> io::Result<()> {
    let result = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            handle.as_raw_fd(),
            signal,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    };
    if result < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::process::ExitStatusExt;

    struct TestChild(Child);
    impl Drop for TestChild {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn actions_require_unlocked_owning_workspace() {
        assert!(authorized(Some(1), 1, false));
        assert!(!authorized(Some(0), 1, false));
        assert!(!authorized(None, 1, false));
        assert!(!authorized(Some(1), 1, true));
    }

    #[test]
    fn kill_targets_socket_owner_and_preserves_neighbor() {
        let (_server, socket) = UnixStream::pair().unwrap();
        let target = Target::inherited(&socket);
        let mut child = TestChild(
            Command::new("/bin/sleep")
                .arg("30")
                .stdin(Stdio::from(OwnedFd::from(socket)))
                .spawn()
                .unwrap(),
        );
        let mut neighbor = TestChild(Command::new("/bin/sleep").arg("30").spawn().unwrap());
        assert!(
            target.kill(neighbor.0.id()).is_err(),
            "another process tree cannot target this app"
        );
        assert!(child.0.try_wait().unwrap().is_none());
        target.kill(std::process::id()).unwrap();
        assert_eq!(child.0.wait().unwrap().signal(), Some(libc::SIGKILL));
        assert!(neighbor.0.try_wait().unwrap().is_none());
        assert!(
            target.kill(std::process::id()).is_err(),
            "stale windows cannot kill a later process"
        );
        assert!(Target::Unavailable.kill(std::process::id()).is_err());
    }

    #[test]
    fn process_peer_fixture() {
        if let Ok(path) = env::var("OUTPOST_KILL_TEST_SOCKET") {
            let _socket = UnixStream::connect(path).unwrap();
            thread::sleep(Duration::from_secs(30));
        }
    }

    #[test]
    fn named_peer_handle_survives_exit_without_pid_reuse() {
        let path = env::temp_dir().join(format!(
            "outpost-kill-peer-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let listener = UnixListener::bind(&path).unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut child = TestChild(
            Command::new(env::current_exe().unwrap())
                .args(["--exact", "window_process::tests::process_peer_fixture"])
                .env("OUTPOST_KILL_TEST_SOCKET", &path)
                .stdout(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        let stream = loop {
            if let Ok((stream, _)) = listener.accept() {
                break stream;
            }
            assert!(Instant::now() < deadline, "peer did not connect");
            thread::sleep(Duration::from_millis(10));
        };
        fs::remove_file(&path).unwrap();
        let target = Target::peer(&stream, child.0.id());
        target.kill(std::process::id()).unwrap();
        assert_eq!(child.0.wait().unwrap().signal(), Some(libc::SIGKILL));
        assert!(target.kill(std::process::id()).is_err());
    }
}
