use std::io::Write as _;
use std::os::unix::process::ExitStatusExt;
use std::process::{Command, Output};
use std::thread;
use std::time::Duration;

const CASE: &str = "SIG_COMM_PANIC_CASE";
const SECRET: &str = "SECRET-panic-message";
const CONTAINED: &str = "the contained panic was caught";
const ABORTED: i32 = 6;

/// Runs only in the processes started by the tests below, and must end them.
#[test]
fn child_panics() {
    let Ok(case) = std::env::var(CASE) else {
        return;
    };
    sig_comm_daemon::panic_hook::install();
    match case.as_str() {
        "task" => {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .expect("a runtime");
            runtime.block_on(async {
                let _caught_by_tokio = tokio::spawn(async { panic!("{SECRET}") }).await;
            });
        }
        "after-a-contained-one" => {
            let contained = sig_comm_daemon::panic_hook::contain(|| panic!("{SECRET}"));
            if contained.is_none() {
                writeln!(std::io::stdout(), "{CONTAINED}").expect("written");
            }
            panic!("{SECRET}");
        }
        _ => {
            let _caught_by_join = thread::spawn(|| panic!("{SECRET}")).join();
        }
    }
    thread::sleep(Duration::from_secs(1));
    std::process::exit(0);
}

fn run(case: &str) -> Output {
    Command::new(std::env::current_exe().expect("the test program"))
        .args(["child_panics", "--exact", "--nocapture", "--test-threads=1"])
        .env(CASE, case)
        .env("RUST_BACKTRACE", "1")
        .output()
        .expect("the child runs")
}

#[test]
fn a_stray_panic_ends_the_process_and_prints_nothing() {
    for case in ["task", "thread"] {
        let output = run(case);
        assert_eq!(
            output.status.signal(),
            Some(ABORTED),
            "{case}: {:?}",
            output.status
        );
        assert_eq!(String::from_utf8_lossy(&output.stderr), "", "{case}");
        assert!(
            !String::from_utf8_lossy(&output.stdout).contains(SECRET),
            "{case}"
        );
    }
}

#[test]
fn only_the_panic_inside_the_boundary_unwinds_and_the_next_one_on_that_thread_ends_the_process() {
    let output = run("after-a-contained-one");
    let printed = String::from_utf8_lossy(&output.stdout);

    assert!(printed.contains(CONTAINED), "{printed}");
    assert_eq!(output.status.signal(), Some(ABORTED), "{:?}", output.status);
    assert_eq!(String::from_utf8_lossy(&output.stderr), "");
    assert!(!printed.contains(SECRET));
}
