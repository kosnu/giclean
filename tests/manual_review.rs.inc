#[cfg(unix)]
fn manual_interactive(command: &std::process::Command, args: &[&str], mutation: &str, response: &str) -> std::process::Output {
    let script = r#"
import os, pty, select, subprocess, sys, time
binary, mutation, response, *args = sys.argv[1:]
master, slave = pty.openpty()
child = subprocess.Popen([binary, *args], stdin=slave, stdout=slave, stderr=slave)
os.close(slave)
data = b""
sent = False
deadline = time.monotonic() + 30
try:
    while time.monotonic() < deadline:
        if select.select([master], [], [], .1)[0]:
            try:
                chunk = os.read(master, 65536)
            except OSError:
                break
            if not chunk:
                break
            data += chunk
        if not sent and b"Type discard: " in data:
            if mutation:
                subprocess.run(["/bin/sh", "-c", mutation], check=True)
            os.write(master, b"\x04" if response == "EOF" else (response + "\n").encode())
            sent = True
        if child.poll() is not None:
            break
    else:
        child.kill()
        raise RuntimeError("manual review timed out: " + repr(data))
    code = child.wait(timeout=5)
    sys.stdout.buffer.write(data)
    sys.exit(code)
finally:
    if child.poll() is None:
        child.kill()
        child.wait()
    os.close(master)
"#;
    let mut python = std::process::Command::new("python3");
    python.arg("-c").arg(script).arg(command.get_program()).arg(mutation).arg(response).args(args);
    if let Some(cwd) = command.get_current_dir() { python.current_dir(cwd); }
    for (key, value) in command.get_envs() {
        if let Some(value) = value { python.env(key, value); } else { python.env_remove(key); }
    }
    python.output().unwrap()
}
