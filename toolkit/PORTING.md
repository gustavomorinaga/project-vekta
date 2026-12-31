# The Rust CLI (experiment X5)

One program, `vekta`, in place of the Python tools and scripts a player's package carries. Ported from the tree at
c7cf134 (`release/v0.9.1`): when a Python tool changes after that commit, its Rust module needs the same change.

`python tools/release/X.py ARGS` and `vekta x ARGS` must give the same exit code, the same text and the same files.
`toolkit/src/main.rs` has the table of tools and the short words (`vekta play`, `vekta repair`).

**Python is still needed for one thing**: the lift (ps3recomp's `ppu_loader.py`, `ppu_lifter.py`, `spu_lifter.py` and
their helpers). `kzbuild lift` runs them with KZ_PY. The `patch` step and `work/venv` belong to a source clone and stay
with `tools/kzbuild.py` and `tools/release/firstrun.py`.

## Rules for a module

- One Rust module for each Python module, with the same function names where another module calls them. The signatures
  other modules use are fixed in the stubs; more functions are fine, a changed signature needs both sides.
- The texts are the Python tool's, word for word: players' reports and the tests look for them. Dates, order of lines
  and of keys, stdout or stderr: the same too.
- Take from `py.rs` (paths, files, JSON as `json.dumps`, times, errors with Python's names), `proc.rs` (child
  processes, `which`, quoting), `args.rs` (argparse), `stop.rs` (Ctrl+C) before writing anything new. Paths are
  `String`; `join!(a, b, c)` is `os.path.join`.
- An answer that is a dict in Python is a `Dict` (keys keep their order); read it with `text`, `int`, `truthy`.
- Where Python ran `[sys.executable, "tools/release/x.py", ...]`, run `proc::myself("x")` + the same arguments.
- `ROOT` is `py::root()`; every tool that has `--root` or `KZ_WORK` keeps it.
- Nothing panics on what a player gives: no `unwrap` on input, no slice that a short or damaged file can overrun.
  A path is data: never a shell line made from one.
- Keys: the key the game passes (`kzbuild data`) goes from the game's pipe to RPCS3's input and nowhere else: no log,
  file, argument, environment variable or error text, and no test holds a real one. The port never opens a `.rap`.
- Comments say why, in simple English, as in the rest of the repository. Keep the reasons and issue numbers that explain
  a rule; leave out what only explained the Python.
- No new dependency without its licence in NOTICE.md; prefer the standard library.

## Checks

    cargo test                                    unit tests, beside the code
    python3 toolkit/tests/parity/parity.py x      the Python tool and the Rust one on the same files (case_x.py)
    cargo clippy --all-targets                    no warnings, also with --target x86_64-pc-windows-gnullvm
    cargo fmt                                     rustfmt.toml: 120 columns

The Python tests in `tools/tests/` say what each tool must do; a behaviour they check has a unit test or a parity case.
