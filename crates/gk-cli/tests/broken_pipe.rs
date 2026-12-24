//! A closed stdout pipe (`gk patterns | head -1`, `gk --list-inputs | true`) must end quietly:
//! no Rust panic message on stderr and no exit 101.

use std::process::{Command, Stdio};

fn run_with_closed_stdout(args: &[&str]) -> (Option<i32>, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn gk");
    // Close the read end before the child writes, so its stdout write fails with EPIPE.
    drop(child.stdout.take().expect("piped stdout"));
    let out = child.wait_with_output().expect("wait for gk");
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn closed_stdout_pipe_is_not_a_panic() {
    for args in [&["patterns"][..], &["--help"][..], &["--list-inputs"][..]] {
        let (code, stderr) = run_with_closed_stdout(args);
        assert!(
            !stderr.contains("panicked"),
            "gk {args:?} panicked on a closed stdout pipe: {stderr}"
        );
        assert_ne!(
            code,
            Some(101),
            "gk {args:?} exited 101 on a closed stdout pipe: {stderr}"
        );
    }
}
