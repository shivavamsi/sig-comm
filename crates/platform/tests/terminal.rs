//! Showing an unfinished line again, in a pseudo-terminal of the test's own.

use std::process::Stdio;

use sig_comm_platform::terminal::show_typed_line_again;

#[test]
fn does_nothing_but_say_so_without_a_terminal() {
    assert!(!show_typed_line_again(Stdio::null()));
}

/// Linux's `stty` has another way, so there the line may not come back.
#[cfg(target_os = "macos")]
#[allow(clippy::panic, reason = "a test fails by panicking")]
mod in_a_terminal {
    use std::fs::File;
    use std::io::{Read, Write};
    use std::process::{Command, Stdio};
    use std::sync::mpsc::{Receiver, channel};
    use std::thread;
    use std::time::Duration;

    use sig_comm_platform::terminal::show_typed_line_again;

    const DEADLINE: Duration = Duration::from_secs(10);

    /// Everything the terminal shows, up to and including `end`.
    fn shown_until(shown: &Receiver<Vec<u8>>, end: &str) -> String {
        let mut all = Vec::new();
        while !String::from_utf8_lossy(&all).contains(end) {
            match shown.recv_timeout(DEADLINE) {
                Ok(chunk) => all.extend(chunk),
                Err(error) => panic!("{error}: no {end:?} in {:?}", String::from_utf8_lossy(&all)),
            }
        }
        String::from_utf8_lossy(&all).into_owned()
    }

    /// Types `typed`, writes a message over it, asks for the line, then finishes it with ` end`.
    /// Gives back what was shown from the message on.
    fn interrupted(typed: &str) -> String {
        let pair = nix::pty::openpty(None, None).expect("a pseudo-terminal");
        let (mut keyboard, mut screen) = (
            File::from(pair.master.try_clone().expect("cloned")),
            File::from(pair.master),
        );
        let terminal = File::from(pair.slave);
        let side = || Stdio::from(terminal.try_clone().expect("cloned"));
        // Stands for a program that reads whole lines, as `chat` does.
        let mut reader = Command::new("/bin/sh")
            .args(["-c", r#"read -r line; printf 'GOT<%s>\n' "$line""#])
            .stdin(side())
            .stdout(side())
            .spawn()
            .expect("a shell");
        let (sender, shown) = channel();
        thread::spawn(move || {
            let mut chunk = [0; 1_024];
            while let Ok(length @ 1..) = screen.read(&mut chunk) {
                if sender.send(chunk[..length].to_vec()).is_err() {
                    return;
                }
            }
        });

        keyboard.write_all(typed.as_bytes()).expect("typed");
        if !typed.is_empty() {
            shown_until(&shown, typed);
        }
        (&terminal)
            .write_all(b"\r\x1b[Kmessage\n")
            .expect("written");
        shown_until(&shown, "message");
        assert!(show_typed_line_again(side()));
        keyboard.write_all(b" end\n").expect("typed");
        // Only the shell's answer has this.
        let all = shown_until(&shown, ">\r\n");
        assert!(reader.wait().expect("ended").success());
        all
    }

    #[test]
    fn shows_the_unfinished_line_again_and_loses_nothing_of_it() {
        for typed in ["half a li", "caf\u{e9} \u{1f600} x"] {
            let shown = interrupted(typed);

            let whole = format!("{typed} end");
            assert!(shown.starts_with(&whole), "{shown:?}");
            assert!(shown.contains(&format!("GOT<{whole}>")), "{shown:?}");
        }
    }

    #[test]
    fn shows_nothing_more_when_nothing_was_typed() {
        let shown = interrupted("");

        assert!(shown.starts_with(" end"), "{shown:?}");
        assert!(shown.contains("GOT<end>"), "{shown:?}");
    }
}
