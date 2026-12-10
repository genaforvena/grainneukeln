//! tools/release.sh keeps the rolling GitHub release `latest` at the newest CI-passed commit.
//! Real git against a local bare origin; `gh` is a stub that answers from files.
#![cfg(target_os = "linux")]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const GH: &str = r#"#!/bin/sh
d=$GH_STATE
[ -f "$d/down" ] && exit 1
case "$1 $2" in
"run list")
	case "$*" in
	*rust-release.yml*) cat "$d/builds" 2>/dev/null ;;
	*) cat "$d/green" 2>/dev/null ;;
	esac ;;
"release view") cat "$d/body" 2>/dev/null || exit 1 ;;
"workflow run") echo dispatched >>"$d/dispatched" ;;
esac
exit 0
"#;

/// A command free of the `GIT_*` variables a pre-commit hook exports: with them set, the temporary
/// repository's git would work on the index of the repository being committed.
fn clean(program: &str) -> Command {
    let mut cmd = Command::new(program);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(name);
        }
    }
    cmd
}

struct Plant {
    root: PathBuf,
}

impl Plant {
    fn new(name: &str) -> Plant {
        let root = std::env::temp_dir().join(format!("gk-release-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for sub in ["work/tools", "gh", "bin"] {
            fs::create_dir_all(root.join(sub)).unwrap();
        }
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/release.sh");
        fs::copy(script, root.join("work/tools/release.sh")).expect("tools/release.sh");
        fs::write(root.join("bin/gh"), GH).unwrap();
        fs::set_permissions(root.join("bin/gh"), fs::Permissions::from_mode(0o755)).unwrap();
        let plant = Plant { root };
        plant.git(&["init", "-q", "--bare", "../origin.git"]);
        plant.git(&["init", "-q", "-b", "master"]);
        plant.git(&["remote", "add", "origin", "../origin.git"]);
        plant
    }

    fn git(&self, args: &[&str]) -> String {
        self.git_dated(args, None)
    }

    fn git_dated(&self, args: &[&str], date: Option<&str>) -> String {
        let mut cmd = clean("git");
        cmd.current_dir(self.root.join("work"))
            .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args);
        if let Some(date) = date {
            cmd.env("GIT_COMMITTER_DATE", date);
        }
        let out = cmd.output().unwrap();
        assert!(out.status.success(), "git {args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_string()
    }

    fn commit(&self, date: Option<&str>) -> String {
        self.git_dated(&["commit", "-q", "--allow-empty", "-m", "c"], date);
        self.git(&["push", "-q", "origin", "master"]);
        self.git(&["rev-parse", "HEAD"])
    }

    fn say(&self, file: &str, text: &str) {
        fs::write(self.root.join("gh").join(file), text).unwrap();
    }

    fn tag(&self) -> String {
        self.git(&["ls-remote", "origin", "refs/tags/latest"])
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string()
    }

    fn run(&self) -> (i32, String) {
        let path = format!(
            "{}:{}",
            self.root.join("bin").display(),
            std::env::var("PATH").unwrap()
        );
        let out = clean("/bin/sh")
            .arg(self.root.join("work/tools/release.sh"))
            .env("PATH", path)
            .env("GH_STATE", self.root.join("gh"))
            .output()
            .unwrap();
        (
            out.status.code().unwrap(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
        )
    }
}

impl Drop for Plant {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn a_ci_passed_commit_that_is_not_released_moves_the_latest_tag() {
    let p = Plant::new("move");
    let sha = p.commit(None);
    p.say("green", &format!("{sha}\n"));
    let (code, out) = p.run();
    assert_eq!(code, 0, "{out}");
    assert_eq!(p.tag(), sha, "{out}");
}

#[test]
fn a_release_that_names_the_target_is_green_and_nothing_moves() {
    let p = Plant::new("current");
    let sha = p.commit(None);
    p.say("green", &format!("{sha}\n"));
    p.say("body", &format!("notes\r\nCommit: {sha}\r\n"));
    let (code, out) = p.run();
    assert_eq!(code, 0, "{out}");
    assert!(out.contains(&sha), "{out}");
    assert_eq!(p.tag(), "", "{out}");
}

#[test]
fn a_failed_build_is_red() {
    let p = Plant::new("failed");
    let sha = p.commit(None);
    p.say("green", &format!("{sha}\n"));
    p.say("builds", &format!("{sha} completed failure\n"));
    let (code, out) = p.run();
    assert_eq!(code, 2, "{out}");
}

#[test]
fn a_running_build_is_not_interrupted_by_a_newer_commit() {
    let p = Plant::new("busy");
    let old = p.commit(None);
    p.git(&["push", "-q", "origin", "HEAD:refs/tags/latest"]);
    let new = p.commit(None);
    p.say("green", &format!("{new}\n{old}\n"));
    p.say("builds", &format!("{old} in_progress \n"));
    let (code, out) = p.run();
    assert_eq!(code, 0, "{out}");
    assert_eq!(p.tag(), old, "{out}");
}

#[test]
fn a_tag_with_no_build_run_is_dispatched_again() {
    let p = Plant::new("dispatch");
    let sha = p.commit(None);
    p.git(&["push", "-q", "origin", "HEAD:refs/tags/latest"]);
    p.say("green", &format!("{sha}\n"));
    let (code, out) = p.run();
    assert_eq!(code, 0, "{out}");
    assert!(p.root.join("gh/dispatched").exists(), "{out}");
}

#[test]
fn a_release_left_behind_for_hours_is_red_even_when_ci_never_passes() {
    let p = Plant::new("stale");
    let released = p.commit(Some("2026-01-01T00:00:00Z"));
    p.commit(Some("2026-01-02T00:00:00Z"));
    p.say("green", &format!("{released}\n"));
    p.say("body", &format!("Commit: {released}\n"));
    let (code, out) = p.run();
    assert_eq!(code, 2, "{out}");
}

#[test]
fn github_not_answering_is_unknown() {
    let p = Plant::new("down");
    p.commit(None);
    p.say("down", "");
    let (code, out) = p.run();
    assert_eq!(code, 3, "{out}");
}
