//! A closed stdout or stderr pipe (`gk patterns | head -1`, `gk --bogus 2>&1 | true`) must end
//! quietly: no Rust panic message and no exit 101.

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

fn run_with_closed_stderr(args: &[&str]) -> Option<i32> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_gk"))
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn gk");
    // Close the read end before the child writes, so its stderr write fails with EPIPE.
    drop(child.stderr.take().expect("piped stderr"));
    child.wait().expect("wait for gk").code()
}

#[test]
fn closed_stderr_pipe_is_not_a_panic() {
    for args in [&["--bogus"][..], &["-e", "zz"][..]] {
        let code = run_with_closed_stderr(args);
        assert_eq!(
            code,
            Some(2),
            "gk {args:?} did not exit with its ordinary error code on a closed stderr pipe"
        );
    }
}
