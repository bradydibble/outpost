//! The compositor stops a Workspace program as soon as its readiness descriptor closes.
use std::{
    io::{self, Read, Write},
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    process::{Command, Stdio},
    time::Duration,
};

use outpost_workspace::clear_close_on_exec;

fn reason_comes_before_readiness_closes(program: &str) {
    let (_control, child_control) = UnixStream::pair().unwrap();
    let (mut readiness, child_readiness) = UnixStream::pair().unwrap();
    clear_close_on_exec(child_control.as_raw_fd()).unwrap();
    clear_close_on_exec(child_readiness.as_raw_fd()).unwrap();
    // A full error stream holds the program at the write of its reason.
    let (mut errors, mut child_errors) = UnixStream::pair().unwrap();
    child_errors.set_nonblocking(true).unwrap();
    let mut filled = 0;
    let full = loop {
        match child_errors.write(&[b'.'; 4096]) {
            Ok(written) => filled += written,
            Err(error) => break error,
        }
    };
    assert_eq!(full.kind(), io::ErrorKind::WouldBlock);
    child_errors.set_nonblocking(false).unwrap();
    let mut child = Command::new(program)
        .env("OUTPOST_TEST_WORKSPACE_SUPERVISOR", "/nonexistent")
        .env(
            "OUTPOST_WORKSPACE_CONTROL_FD",
            child_control.as_raw_fd().to_string(),
        )
        .env(
            "OUTPOST_WORKSPACE_READY_FD",
            child_readiness.as_raw_fd().to_string(),
        )
        .env("OUTPOST_WORKSPACE_POLICY", "not a policy")
        .stdin(Stdio::null())
        .stderr(OwnedFd::from(child_errors))
        .spawn()
        .unwrap();
    drop((child_control, child_readiness));

    readiness
        .set_read_timeout(Some(Duration::from_millis(500)))
        .unwrap();
    let mut byte = [0];
    let early = readiness.read(&mut byte);
    let mut reason = vec![0; filled];
    errors.read_exact(&mut reason).unwrap();
    reason.clear();
    errors.read_to_end(&mut reason).unwrap();
    assert!(!child.wait().unwrap().success());
    assert!(!reason.is_empty(), "{program} gave no reason");
    assert!(
        early.is_err_and(|error| error.kind() == io::ErrorKind::WouldBlock),
        "{program} closed readiness before its reason was written"
    );
    readiness.set_read_timeout(None).unwrap();
    assert_eq!(readiness.read(&mut byte).unwrap(), 0);
}

#[test]
fn launcher_writes_the_reason_first() {
    reason_comes_before_readiness_closes(env!("CARGO_BIN_EXE_outpost-workspace-launcher"));
}

#[test]
fn supervisor_writes_the_reason_first() {
    reason_comes_before_readiness_closes(env!("CARGO_BIN_EXE_outpost-workspace-supervisor"));
}
