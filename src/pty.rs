//! PTY (pseudo-terminal) management for SigmaOS-terminal.
//!
//! Real kernel PTY via `openpty(3)`: the child becomes a session leader
//! with the slave as its controlling terminal, then `execvp`s the shell.
//! The parent keeps the master fd for read/write/resize.
//!
//! Safety: `unsafe` is confined to the libc FFI boundary; all public API
//! is safe. The child path `_exit`s on any failure so it can never return
//! to Rust code running in a half-forked state.

use crate::{Result, TermError};
use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};

/// A live pseudo-terminal pair: master fd + child pid.
#[derive(Debug)]
pub struct Pty {
    /// Master file descriptor (parent side).
    master: OwnedFd,
    /// Child process id.
    pid: libc::pid_t,
    pub cols: u16,
    pub rows: u16,
    pub shell: String,
}

impl Pty {
    /// Open a PTY and spawn `shell` (looked up on PATH) as a login shell
    /// attached to the slave side.
    pub fn open(shell: &str, args: &[&str]) -> Result<Self> {
        let cols: u16 = 80;
        let rows: u16 = 24;
        Self::open_sized(shell, args, cols, rows)
    }

    /// Open a PTY with an explicit window size.
    pub fn open_sized(shell: &str, args: &[&str], cols: u16, rows: u16) -> Result<Self> {
        if cols == 0 || rows == 0 {
            return Err(TermError::Pty("cols and rows must be > 0".into()).into());
        }
        unsafe {
            let mut master_fd: libc::c_int = -1;
            let mut slave_fd: libc::c_int = -1;
            let ws = libc::winsize {
                ws_row: rows,
                ws_col: cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            if libc::openpty(
                &mut master_fd,
                &mut slave_fd,
                std::ptr::null_mut(),
                std::ptr::null(),
                &ws,
            ) != 0
            {
                return Err(TermError::Pty(format!(
                    "openpty failed: {}",
                    io::Error::last_os_error()
                ))
                .into());
            }
            let master = OwnedFd::from_raw_fd(master_fd);
            let slave = OwnedFd::from_raw_fd(slave_fd);

            let pid = libc::fork();
            if pid < 0 {
                return Err(
                    TermError::Pty(format!("fork failed: {}", io::Error::last_os_error())).into(),
                );
            }
            if pid == 0 {
                // ── child: never returns ──────────────────────────────
                child_setup(slave.as_raw_fd(), shell, args);
            }
            // ── parent ────────────────────────────────────────────────
            drop(slave); // parent keeps only the master
            Ok(Self {
                master,
                pid,
                cols,
                rows,
                shell: shell.to_string(),
            })
        }
    }

    /// Read up to `buf.len()` bytes from the master (blocks until data or
    /// EOF). Returns 0 on child exit.
    pub fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let n = unsafe { libc::read(self.master.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) };
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() == io::ErrorKind::Interrupted {
                return Ok(0);
            }
            return Err(TermError::Pty(format!("pty read: {e}")).into());
        }
        Ok(n as usize)
    }

    /// Write bytes to the master (input to the shell).
    pub fn write(&mut self, data: &[u8]) -> Result<()> {
        let mut off = 0;
        while off < data.len() {
            let n = unsafe {
                libc::write(
                    self.master.as_raw_fd(),
                    data[off..].as_ptr().cast(),
                    data.len() - off,
                )
            };
            if n < 0 {
                let e = io::Error::last_os_error();
                if e.kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err(TermError::Pty(format!("pty write: {e}")).into());
            }
            off += n as usize;
        }
        Ok(())
    }

    /// Resize the PTY window (TIOCSWINSZ) — the child gets SIGWINCH.
    pub fn resize(&mut self, cols: u16, rows: u16) -> Result<()> {
        if cols == 0 || rows == 0 {
            return Err(TermError::Pty("cols and rows must be > 0".into()).into());
        }
        unsafe {
            let ws = libc::winsize {
                ws_row: rows,
                ws_col: cols,
                ws_xpixel: 0,
                ws_ypixel: 0,
            };
            if libc::ioctl(self.master.as_raw_fd(), libc::TIOCSWINSZ, &ws) != 0 {
                return Err(
                    TermError::Pty(format!("TIOCSWINSZ: {}", io::Error::last_os_error())).into(),
                );
            }
        }
        self.cols = cols;
        self.rows = rows;
        Ok(())
    }

    /// Child pid (for waitpid integration by callers).
    pub fn pid(&self) -> libc::pid_t {
        self.pid
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        unsafe {
            // HUP the session, then ensure the child is reaped.
            libc::kill(self.pid, libc::SIGHUP);
            let mut status: libc::c_int = 0;
            // brief grace period, then SIGKILL if still alive
            for _ in 0..10 {
                let r = libc::waitpid(self.pid, &mut status, libc::WNOHANG);
                if r == self.pid || r < 0 {
                    return;
                }
                libc::usleep(10_000);
            }
            libc::kill(self.pid, libc::SIGKILL);
            libc::waitpid(self.pid, &mut status, 0);
        }
    }
}

/// Child-side setup after fork: new session, slave as ctty + stdio, exec.
/// Diverges — never returns to the caller.
unsafe fn child_setup(slave_fd: RawFd, shell: &str, args: &[&str]) {
    unsafe {
        libc::setsid();
        // Acquire the slave as controlling terminal.
        libc::ioctl(slave_fd, libc::TIOCSCTTY, 0);
        // stdio = slave
        libc::dup2(slave_fd, 0);
        libc::dup2(slave_fd, 1);
        libc::dup2(slave_fd, 2);
        if slave_fd > 2 {
            libc::close(slave_fd);
        }
        // argv: shell [args...] — prepend shell as argv[0]
        let shell_c = match CString::new(shell) {
            Ok(c) => c,
            Err(_) => libc::_exit(127),
        };
        // Build all CStrings first — Vec growth would invalidate argv ptrs.
        let mut owned: Vec<CString> = Vec::with_capacity(args.len());
        for a in args {
            match CString::new(*a) {
                Ok(c) => owned.push(c),
                Err(_) => libc::_exit(127),
            }
        }
        let mut argv: Vec<*const libc::c_char> = Vec::with_capacity(args.len() + 2);
        argv.push(shell_c.as_ptr());
        argv.extend(owned.iter().map(|c| c.as_ptr()));
        argv.push(std::ptr::null());
        libc::execvp(shell_c.as_ptr(), argv.as_ptr());
        libc::_exit(127);
    }
}
