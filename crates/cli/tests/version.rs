use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::process::{Command, Output};

const PROGRAM: &str = env!("CARGO_BIN_EXE_sig-comm");

fn run(arguments: &[&OsStr]) -> Output {
    Command::new(PROGRAM)
        .args(arguments)
        .output()
        .expect("the program starts")
}

#[test]
fn reports_its_version() {
    let output = run(&["--version".as_ref()]);
    assert_eq!(output.status.code(), Some(0));
    let expected = concat!("sig-comm ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(output.stdout, expected.as_bytes());
}

#[test]
fn refuses_everything_else() {
    let not_text = OsStr::from_bytes(&[0xff, 0xfe]);
    let refused: [&[&OsStr]; 4] = [
        &[],
        &["--quiet".as_ref()],
        &["status".as_ref(), "extra".as_ref()],
        &[not_text],
    ];
    for arguments in refused {
        let output = run(arguments);
        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert_eq!(output.stdout, b"", "{arguments:?}");
        assert!(!output.stderr.is_empty(), "{arguments:?}");
    }
}

#[test]
fn lists_its_commands_on_request() {
    let output = run(&["--help".as_ref()]);
    assert_eq!(output.status.code(), Some(0));
    let help = String::from_utf8(output.stdout).expect("text");
    for command in ["status", "reload", "--base-folder", "--version"] {
        assert!(help.contains(command), "{command} is missing from {help}");
    }
}

#[test]
fn fails_without_panicking_when_output_is_closed() {
    let (reader, writer) = std::io::pipe().expect("a pipe opens");
    drop(reader);
    let output = Command::new(PROGRAM)
        .arg("--version")
        .stdout(writer)
        .output()
        .expect("the program starts");
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(output.stderr, b"");
}
