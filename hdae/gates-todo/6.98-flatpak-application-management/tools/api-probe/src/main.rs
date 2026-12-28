use libflatpak::{gio, prelude::*};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args()
        .nth(1)
        .expect("temporary installation path required");
    let installation = libflatpak::Installation::for_path(
        &gio::File::for_path(path),
        true,
        gio::Cancellable::NONE,
    )?;
    let transaction =
        libflatpak::Transaction::for_installation(&installation, gio::Cancellable::NONE)?;
    assert!(transaction.operations().is_empty());
    println!(
        "libflatpak Rust API: temporary installation and empty transaction constructed; no transaction run"
    );
    Ok(())
}
