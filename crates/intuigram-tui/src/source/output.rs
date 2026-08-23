#[cfg(unix)]
use std::fs::{File, OpenOptions};
use std::io;
#[cfg(not(unix))]
use std::io::Stdout;
#[cfg(unix)]
use std::path::Path;

#[cfg(unix)]
pub(super) type TerminalOutput = File;
#[cfg(not(unix))]
pub(super) type TerminalOutput = Stdout;

#[cfg(unix)]
pub(super) fn open_terminal_output() -> io::Result<TerminalOutput> {
    // Keep output on a distinct file description from nonblocking terminal input.
    open_terminal_output_at("/dev/tty")
}

#[cfg(unix)]
fn open_terminal_output_at(path: impl AsRef<Path>) -> io::Result<TerminalOutput> {
    OpenOptions::new().write(true).open(path)
}

#[cfg(not(unix))]
pub(super) fn open_terminal_output() -> io::Result<TerminalOutput> {
    Ok(io::stdout())
}

#[cfg(all(test, unix))]
mod tests {
    use std::ffi::OsStr;
    use std::os::unix::ffi::OsStrExt;

    use rustix::fs::{Mode, OFlags, fcntl_getfl, fcntl_setfl, open};
    use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};

    use super::open_terminal_output_at;

    #[test]
    fn terminal_output_input_nonblocking_remains_blocking() -> std::io::Result<()> {
        let controller = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY)?;
        grantpt(&controller)?;
        unlockpt(&controller)?;
        let path = ptsname(&controller, Vec::new())?;
        let path = std::path::Path::new(OsStr::from_bytes(path.to_bytes()));
        let input = open(path, OFlags::RDWR | OFlags::NOCTTY, Mode::empty())?;
        let output = open_terminal_output_at(path)?;

        let flags = fcntl_getfl(&input)?;
        fcntl_setfl(&input, flags | OFlags::NONBLOCK)?;

        assert!(fcntl_getfl(&input)?.contains(OFlags::NONBLOCK));
        assert!(!fcntl_getfl(&output)?.contains(OFlags::NONBLOCK));
        Ok(())
    }
}
