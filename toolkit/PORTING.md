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

## Where it does more than the Python

Found in a review for the player's side; each has a test. The parity cases do not reach them.

- **A signal while the game runs** (Linux: Ctrl+C, SIGTERM, a closed terminal): the game gets the time to end, the
  session is written as ended by the player (`quit`), and the launcher then ends as that signal ends a program. Python
  ended at once, and the next start said the PC had lost power. On Windows the game is on no console: as before.
- **A save is finished**: the game says that it is quitting before it waits for a save. The launcher gives it 10 s from
  there; Python killed it within a second.
- **Nothing goes on alone**: the first run, Ninja, the lifters and RPCS3 end with the program that started them, also
  when that one is killed (`Cmd::tree`).
- **The player's files**: a hard link's attributes are never changed; a copy that is read-only or a link is replaced,
  not written through; an archive in another install's folder is used there, not moved; a move to another drive takes
  the old name away before it deletes anything; `vekta-install.ini` is written aside.
- **Logs**: the user's name also goes from `/media/<name>`, `/run/media/<name>`, `/var/home/<name>` and the short
  Windows form (`JANEDO~1`).
- **An error in the program itself** is shown in a window when there is no terminal.
