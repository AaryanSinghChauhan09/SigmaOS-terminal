fn main() {
    let mut p =
        sigmaos_terminal::pty::Pty::open("/bin/sh", &["-c", "echo PTY-WORKS; tty; exit"]).unwrap();
    let mut buf = [0u8; 4096];
    let n = p.read(&mut buf).unwrap();
    print!("{}", String::from_utf8_lossy(&buf[..n]));
    p.resize(120, 40).unwrap();
}
