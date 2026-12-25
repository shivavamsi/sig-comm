# Set up the development tools

**Want to use sig-comm?** The [prebuilt Mac preview](install.md#install) needs no development
tools. To build from source on macOS, use steps 2, 3 and 5 below. Return to the
installation guide after step 5.

**Working on the project?** Follow steps 1–6 on Apple Silicon macOS or Debian-based Linux.
Steps 7 and 8 cover code inspections and Sonar rules. CI builds and tests on both platforms.
The first release targets macOS. Linux compatibility is planned for later releases.

## Step 1: Before you start

- You need a copy of the project, permission to install software and an internet connection for downloads.
- Run every command yourself, from the project folder. Read what it changes first. Nothing installs by itself.
- Download only from the sources named here: Apple, [rustup.rs](https://rustup.rs),
  [crates.io](https://crates.io), [Homebrew](https://brew.sh) and your Debian distribution's `apt`
  repositories.
- You need no Signal account, message or password.
- If setup stops partway, run `bash scripts/verify-tools.sh` and continue at the step it names. Each step is
  safe to repeat.

## Step 2: C compiler, libclang and Make

**macOS.** Installs Apple's Command Line Tools in `/Library/Developer`:

```bash
xcode-select --install
```

macOS already has `sqlite3`, which one test runs.

**Linux.** Installs system packages with administrator rights:

```bash
sudo apt-get update
sudo apt-get install build-essential clang libclang-dev make curl sqlite3
```

## Step 3: Rust

Installs `rustup` in `~/.rustup` and `~/.cargo`, and adds `~/.cargo/bin` to your shell profile. Skip the
first command if `rustup` is already installed.

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
```

Open a new terminal, then install the version named in `rust-toolchain.toml`. This downloads a toolchain into
`~/.rustup`:

```bash
rustup toolchain install
```

Run this before any other `cargo` command in the project, or `rustup` downloads the toolchain without asking.

## Step 4: cargo-deny and cargo-audit

Downloads source code from crates.io, compiles it for several minutes and adds two programs to `~/.cargo/bin`:

```bash
cargo install --locked cargo-deny@0.22.3 cargo-audit@0.23.0
```

## Step 5: CMake and protoc

**macOS.** Install [Homebrew](https://brew.sh) first if you don't have it. This adds packages under
`/opt/homebrew`:

```bash
brew install cmake protobuf
```

**Linux.** Installs system packages with administrator rights:

```bash
sudo apt-get install cmake protobuf-compiler libprotobuf-dev
```

Building BoringSSL also runs git, which you have if you cloned the project.

## Step 6: Verify

```bash
bash scripts/verify-tools.sh
```

It reads only, works offline and finishes within 60 seconds. The exit status is 0 when every tool is ready.
The accepted versions are in [`scripts/tool-versions.txt`](../scripts/tool-versions.txt).

| Result | What to do |
| --- | --- |
| `ready` | Nothing |
| `missing` | Follow the step shown. If the tool is installed, add its folder to `PATH` (`~/.cargo/bin` for Rust tools) and open a new terminal |
| `wrong version` | Follow the step shown. If your package manager only offers a version outside the range, report it. The ranges change only after review |
| `not checked` | The tool did not answer within 5 seconds. Run it with `--version` to find out why, then verify again |

## Step 7: JetBrains inspections

Every changed file must be inspected and every warning resolved. Use RustRover, or IntelliJ IDEA with the Rust
plugin, from [jetbrains.com](https://www.jetbrains.com).

**In the IDE:** open the project folder, choose **Code | Inspect Code** and select the files you changed.

**Through a connected agent:**

1. Open **Settings | AI | MCP Server** and select **Enable MCP Server**. Read the access it grants first.
2. Under external client setup, configure your agent, then restart it.
3. Ask the agent to inspect the changed files. It uses the IDE's `lint_files` or `get_file_problems` tool.

An empty result doesn't always mean the file was inspected. RustRover reports nothing for a `.rs` file outside
a Cargo project, and reported nothing for faulty shell scripts in our test. Record such files as not checked.

**Try it:** create `sample.toml` in the project folder with these lines and inspect it.

```toml
[tool]
name = "a"
name = "b"
```

The IDE reports "Property redefinition is not allowed" on lines 2 and 3. Delete the file afterwards.

## Step 8: Sonar's Rust rules

The code must follow Sonar's published Rust rules. You need no Sonar server, cloud service or account. Sonar
has closed its public rules website, so read the rules in its analyzer's repository:

- [The rules](https://github.com/SonarSource/sonar-rust/tree/master/sonar-rust-plugin/src/main/resources/org/sonar/l10n/rust/rules/rust).
  Each rule key has a `.json` file with the title and an `.html` file with the description.
- [The Clippy mapping](https://github.com/SonarSource/sonar-rust/blob/master/sonar-rust-plugin/src/main/resources/org/sonar/l10n/rust/rules/clippy/rules.json).
  It names the lint (`lintId`) that covers a rule key (`ruleKey`).

[docs/sonar-rules.md](sonar-rules.md) lists how each rule is checked. Nearly all are Clippy lints, some of
them off by default until `Cargo.toml` turns them on, so `scripts/check.sh` covers them. Cognitive complexity
(S3776) also needs review.

**Try it:** make a throwaway project outside the sig-comm folder. `--vcs none` stops Cargo from creating a git
repository.

```bash
cargo new --vcs none --lib sonar-sample
cd sonar-sample
```

Replace `src/lib.rs` with this and run `cargo clippy`:

```rust
pub fn retry_delay(seconds: u32) -> u32 {
    let mut delay = seconds;
    delay = delay;
    delay
}
```

Clippy stops with the error `` self-assignment of `delay` to `delay` `` at `src/lib.rs:3:5`, and the compiler
warns about the same line. The mapping lists `clippy::self_assignment` under S1656,
[Variables should not be self-assigned](https://github.com/SonarSource/sonar-rust/blob/master/sonar-rust-plugin/src/main/resources/org/sonar/l10n/rust/rules/rust/S1656.html).
Delete the `sonar-sample` folder afterwards.
