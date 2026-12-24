use sig_comm_platform::macos::system_version::major_version;

#[test]
fn reads_the_major_version_and_nothing_else() {
    for (answer, major) in [
        ("27.3\n", Some(27)),
        ("27\n", Some(27)),
        ("26.4.1\n", Some(26)),
        ("", None),
        ("macOS 27\n", None),
    ] {
        assert_eq!(major_version(answer), major, "{answer:?}");
    }
}
