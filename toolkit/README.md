# vekta: the player's tools as one program

An experiment. `vekta` does what the Python tools and scripts of a player's package do today: the install, the build,
the start, repair and support. `PORTING.md` has the rules of the port. The normal package does not use it: only
`assemble_payload.py --cli` puts it in one.

## Build

It needs the Rust targets `x86_64-unknown-linux-musl` (and the system's `musl-gcc`) and `x86_64-pc-windows-gnullvm`,
and, for Windows, the pinned llvm-mingw of `tools/release/toolchain.json`. From the repository's folder:

    export PATH=<cache>/llvm-mingw-linux/bin:$PATH
    cd toolkit
    for t in x86_64-unknown-linux-musl x86_64-pc-windows-gnullvm; do
      cargo build --release --target $t \
        --config "target.$t.rustflags=[\"--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo\"]"
    done
    cd ..

The `--config` part keeps your home folder's name out of the program (`assemble_payload.py` refuses a file that has
one). Do not use `RUSTFLAGS` for it: that would drop the flags in `.cargo/config.toml`.

## A test package

It needs the submodule, `work/ps3recomp-patched` and the toolchain cache, as the normal package does (docs/BUILDING.md).

    T=toolkit/target
    python3 tools/release/assemble_payload.py --platform linux --replace \
      --cli $T/x86_64-unknown-linux-musl/release/vekta --out work/pkg/linux --tar work/pkg/linux.tar.xz

    python3 tools/release/build_launcher.py --out work/pkg
    python3 tools/release/assemble_payload.py --replace --launcher "work/pkg/Project Vekta.exe" \
      --cli $T/x86_64-pc-windows-gnullvm/release/vekta.exe --out work/pkg/windows --zip work/pkg/windows.zip
    python3 tools/release/build_setup.py --payload work/pkg/windows    # finds vekta.exe by itself

On Linux the program is `project-vekta`, the one file at the top that starts. On Windows it is `tools/vekta.exe`, and
`Project Vekta.exe` starts it. The scripts in `scripts/` keep their names and only call the program.

Check a Linux package (it unpacks into a folder with a space and an accent in its name; no game needed):

    toolkit/tests/package-smoke.sh work/pkg/linux.tar.xz

"Waiting" lines are commands that are not ported yet; only "failed" lines make it fail.

## What still needs Python

- The lift: ps3recomp's lifters and `tools/extract_spu_modules.py`, run by `vekta kzbuild lift` with the package's
  Python (Windows) or the system's Python 3.10 or newer (Linux).
- The build's NID table: `port/kz1hd/CMakeLists.txt` runs ps3recomp's `gen_hle_nids.py`.
- `tools/release/build_ffmpeg.py` is not run on a player's PC. It stays because `toolchain.json` names it as the way
  the bundled FFmpeg was built.
- Linux only: ps3recomp's `make_smoke_elf.py`, for `tools/release/check_linux_folder.sh`. No player runs it.

`assemble_payload.py` lists each file (`CLI_REPLACES`, `CLI_KEEPS`, `CLI_LIFT`, `CLI_PYTHON`) and refuses a script that
is in none of the lists.

## Licences

After a change in `Cargo.lock`, run `python3 toolkit/licences.py`: it writes `licenses/Rust-crates-LICENSES.txt`, which
the package carries. `NOTICE.md` has the table of crates.
