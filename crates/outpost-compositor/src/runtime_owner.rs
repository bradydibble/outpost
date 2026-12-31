//! One compositor owns an account's runtime state. Never replace a live owner's socket.
use std::{
    fs::{self, File, OpenOptions},
    io,
    os::unix::{fs::OpenOptionsExt, io::AsRawFd},
    path::Path,
};

pub fn acquire(runtime: &Path) -> io::Result<File> {
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
        .open(runtime.join("outpost-session.lock"))?;
    // Keep this descriptor open for the compositor lifetime. Do not unlink it:
    // a replacement inode would permit a second owner.
    if unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "An Outpost session already owns this runtime directory",
        ));
    }
    // No previous window inventory may appear while the new clients start.
    for entry in fs::read_dir(runtime)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(|name| {
            name.strip_prefix("outpost-windows-v2-")
                .is_some_and(|id| !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit()))
        }) {
            fs::remove_file(entry.path())?;
        }
    }
    Ok(lock)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_owner_cannot_be_replaced_and_restart_clears_inventory() {
        let root =
            std::env::temp_dir().join(format!("outpost-runtime-owner-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("outpost-windows-v2-1");
        fs::write(&path, "stale").unwrap();
        let owner = acquire(&root).unwrap();
        assert!(!path.exists());
        fs::write(&path, "live").unwrap();
        assert!(acquire(&root).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "live");
        drop(owner);
        let next = acquire(&root).unwrap();
        assert!(!path.exists());
        drop(next);
        fs::remove_dir_all(root).unwrap();
    }
}
