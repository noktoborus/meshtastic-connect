# AGENTS

LANG   this file uses the notation below. keep writing it in this notation.
FORM   RULE <topic> = <value>        hard rule
       RULE <topic> : <predicate>    hard rule, predicate form
       WHY  <reason>                 why the rule exists
       THEN <action>                 what to do when the rule triggers
       EX+  <good example>
       EX-  <bad example>
       REF  <path>                   where to look
       EXC  <exception>              where a rule is broken, and on whose word
READ   RULE is binding. WHY is context, not negotiable. EX is literal.

## Project

RULE product = a Meshtastic protocol library and Softnode
RULE lang = Rust

## Files

RULE file.max_lines = 1000
THEN split into modules
EXC  generated Meshtastic protobuf bindings
RULE module.subject : one module is one subject
EX+  error.rs, params.rs, supervisor.rs
EX-  util.rs, helpers.rs, misc.rs

## Comments

RULE comment.place : a comment stands over a file, a type or a function,
     never in the body of a function
WHY  a line that needs an explanation needs a name instead
THEN name the value, or split the function
RULE comment.lang = simplified english: short sentences, common words,
     one idea per sentence

## Dependencies

RULE dep.search : before code for a general problem, look for a library
     that solves it
RULE dep.version = the latest release on crates.io
EXC  use the latest compatible release when crates share a public type

## Build environment

RULE build.env : keep `flake.nix` and `flake.lock` at the root; the dev
     shell provides the tools and system libraries for builds and checks
THEN run the project commands with `nix develop --command` or from the
     dev shell
RULE build.native : build only native binaries for the host platform
THEN build the debug profile locally and the release profile only in GitHub Actions
THEN run `cargo clean` before each build, in the same environment as Cargo
RULE build.release.linux : GitHub Actions uses the Ubuntu runner toolchain
     for Linux release binaries
WHY  Linux releases use the system loader and libraries
THEN reject Nix paths in the ELF loader and library entries before packaging
RULE build.cache : take cache settings from the caller's environment

## Commits

RULE commit : one commit per subject; the subject line says what the work
     does, the body what it does it for
RULE commit.clean : a message carries nothing of the machine it was
     written on
WHY  a secret written into the history stays there
EX-  a session identifier, a password, a token, a key, the name of a local
     user, a path under a home directory, the address of a machine

## Language

RULE api.inspect : the API of a crate is looked up, not guessed
THEN cargo brief, ruskel, docs.rs

## Unsafe and FFI

RULE ffi : as little `unsafe` and FFI as can be; what a crate does, a crate
     does
WHY  an `unsafe` block is a promise the compiler cannot check, kept by
     whoever reads it next
THEN a call of C is through a crate, `-sys` or a safe one; never an
     `extern "C"` block of its own
THEN `unsafe` stays only where no safe crate and no safe shape of the code
     is: in one module, behind a safe type, the block as small as the call
THEN that module alone has `#![allow(unsafe_code)]`; `unsafe_code` is
     `deny` in Cargo.toml
EX+  a `-sys` crate called from one module, which gives a safe type
EX-  an `extern "C"` block of its own

RULE unix.calls = `rustix`; never `libc` itself, never `nix`
EXC  `libc` or `nix` taken in by a dependency is not a call of the code
WHY  `rustix` gives a call of the system as a safe function with typed
     flags, `OwnedFd` and `Errno`; a call it cannot make safe it does not
     give; on Linux it needs no libc
THEN a call `rustix` lacks is taken from std or from a safe crate of its
     subject, not from `nix`
EX+  rustix::process::kill_process_group(pgid, Signal::TERM)
EX+  a handler of a signal: `signal-hook`, or `tokio::signal` in tokio
EX+  a child in a process group of its own: `std::process::Command` with
     `process_group(0)`
EX+  a session of its own: `rustix::process::setsid`, called by the
     program that is the child, at its start
EX-  unsafe { libc::kill(pid, libc::SIGHUP) }
EX-  nix::unistd::fork(), nix::sys::signal::sigaction()

## Errors

RULE error.enum : a crate has one error enum in error.rs and a
     `Result<T>` alias
RULE error.shape : the enum is closed, one variant per failure, with what
     is needed to act on it
RULE error.source : an error of a lower layer is wrapped in a variant of
     its own with `#[source]`
EX+  #[error("instance slot error")] Instance { #[source] source: std::io::Error }
EX-  Err(format!("{error}"))
RULE error.message : an error message is english and for diagnostics;
     a text for the user is not built from it

## Documentation

RULE comment.form : a comment documents an item, by `///` and `//!`
THEN `missing_docs` is `deny` in Cargo.toml


RULE dep.declare : in a workspace, versions are in `[workspace.dependencies]`,
     the lints in `[workspace.lints]`, the profile in the root Cargo.toml
EX+  serde.workspace = true, lints.workspace = true

## Checks

RULE checks : all are clean before the work is reported done
THEN cargo fmt --all
     cargo clippy --workspace --all-targets
     cargo clean
     cargo build --workspace
     cargo test --workspace
     ! cargo tree --workspace -e normal,build --depth 1 --prefix none \
         | grep -E '^(libc|nix) v'
WHY  the last one: no `libc` or `nix` as a direct dependency (`unix.calls`)
RULE format.tool = rustfmt with its defaults, no `rustfmt.toml`
