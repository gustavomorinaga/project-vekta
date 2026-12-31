//! tools/release/build_win_deps.py: builds and stages the Windows build's libraries into one prefix (default
//! work/win-deps), from the pinned sources and packages fetch_toolchain unpacked, with the pinned llvm-mingw.
//!
//!   SDL2            the MinGW package's x86_64 tree, copied (headers, import library, SDL2.dll, its CMake package)
//!   zlib            built from source, static (lib/libz.a; no DLL)
//!   glslang         built from source, static, HLSL front end on, no optimizer, no tools: ps3recomp compiles the guest
//!                   shaders with its C++ API, which must be built with the exe's own libc++
//!   Vulkan headers  include/vulkan, include/vk_video
//!   FFmpeg          include/lib* (the headers the movie loader compiles against) and bin/*.dll (loaded at run time),
//!                   when the ffmpeg entry has been fetched
//!
//! The Vulkan headers and FFmpeg's DLLs are hard links to the cache's files where the file system makes them
//! (fetch_toolchain::place), copies elsewhere: nothing writes to them after this.
//!
//! The prefix's stamp.json records the pins it was made from; a run with the same pins and llvm-mingw does nothing.
//! CMake and Ninja: the ones on PATH. Exit 0 = staged, 1 = a step failed.
//!
//! What build_linux_deps shares with it (the runner, the copy, the glslang options) is here.
use crate::args::{Args, Spec};
use crate::fetch_toolchain::{self, place};
use crate::proc::{self, Cmd, Env, Out};
use crate::py::*;
use crate::{errln, join, outln};
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::Write;

const PARTS: [&str; 5] = ["sdl2", "zlib", "glslang", "vulkan-headers", "ffmpeg"];
pub const GLSLANG_OPTIONS: [&str; 7] = [
    "-DBUILD_SHARED_LIBS=OFF",
    "-DENABLE_OPT=OFF",
    "-DENABLE_HLSL=ON",
    "-DGLSLANG_TESTS=OFF",
    "-DENABLE_GLSLANG_BINARIES=OFF",
    "-DBUILD_EXTERNAL=OFF",
    "-DENABLE_SPVREMAPPER=OFF",
];

pub fn copy(src: &str, dst: &str) -> Res<()> {
    copy2(src, dst).at(src)
}
pub fn placed(src: &str, dst: &str) -> Res<()> {
    place(src, dst).map(|_| ())
}
/// Every file under src to the same place under dst with `put`; `links`: a link stays a link.
pub fn copy_tree(src: &str, dst: &str, put: fn(&str, &str) -> Res<()>, links: bool) -> Res<()> {
    for (d, _, files) in walk(src) {
        let to = match relpath(&d, src).as_deref() {
            None | Some(".") => dst.to_string(),
            Some(rel) => join2(dst, rel),
        };
        fs::create_dir_all(&to).at(&to)?;
        for f in files {
            let (s, t) = (join2(&d, &f), join2(&to, &f));
            if links && let Ok(name) = fs::read_link(&s) {
                if lexists(&t) {
                    fs::remove_file(&t).at(&t)?;
                }
                fetch_toolchain::symlink(&name.to_string_lossy(), &t).at(&t)?;
            } else {
                put(&s, &t)?;
            }
        }
    }
    Ok(())
}
/// Runs CMake steps: every line goes to a log, and the end of it into the error of one that fails.
pub struct Builder {
    pub log: File,
    pub env: Env,
    pub prefix: String,
    pub jobs: i64,
    /// What every configure gets after its folders (the toolchain file and where it finds things).
    pub defines: Vec<String>,
}
impl Builder {
    pub fn run(&mut self, argv: &[&str]) -> Res<()> {
        writeln!(self.log, "$ {}", argv.join(" "))?;
        // the environment's own PATH decides, also on Windows
        let exe = proc::which_in(argv[0], self.env.text("PATH")).unwrap_or_else(|| argv[0].to_string());
        let line: Vec<&str> = std::iter::once(exe.as_str()).chain(argv[1..].iter().copied()).collect();
        let (rc, out) = Cmd::new(&line).env(&self.env).stdout(Out::Pipe).merge().tree().output(None).at(argv[0])?;
        let out = newlines(&String::from_utf8_lossy(&out));
        self.log.write_all(out.as_bytes())?;
        if rc != 0 {
            let lines = splitlines(out.trim());
            let tail = lines[lines.len().saturating_sub(15)..].join("\n");
            let text = format!("{} failed (exit {}):\n{tail}", argv[0], proc::code_text(rc));
            return Err(Error::new("RuntimeError", text));
        }
        Ok(())
    }
    /// Configure, build and install one source tree into the prefix.
    pub fn cmake(
        &mut self,
        name: &str,
        src: &str,
        build: &str,
        options: &[&str],
        before_install: Option<fn(&str) -> Res<()>>,
    ) -> Res<()> {
        rmtree(build);
        let into = format!("-DCMAKE_INSTALL_PREFIX={}", self.prefix);
        let defines = self.defines.clone();
        let mut a = vec!["cmake", "-G", "Ninja", "-S", src, "-B", build];
        a.extend(defines.iter().map(String::as_str));
        a.extend(["-DCMAKE_BUILD_TYPE=Release", &into]);
        a.extend(options);
        self.run(&a)?;
        self.run(&["cmake", "--build", build, "-j", &self.jobs.to_string()])?;
        if let Some(f) = before_install {
            f(build)?;
        }
        self.run(&["cmake", "--install", build])?;
        outln!("{name}: built");
        Ok(())
    }
}
/// The names in a folder; an error names the folder.
pub fn names(d: &str) -> Res<Vec<String>> {
    listdir(d).at(d)
}
/// --jobs: KZ_JOBS, else every thread of the CPU.
pub fn jobs(a: &Args) -> i64 {
    let env = proc::getenv("KZ_JOBS").trim().parse().ok();
    a.int("--jobs").or(env).unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get() as i64))
}
/// The prefix has a stamp equal to `want`.
pub fn is_current(prefix: &str, want: &Value) -> bool {
    fetch_toolchain::load(&join2(prefix, "stamp.json")).is_ok_and(|v| v == *want)
}
pub fn write_stamp(prefix: &str, want: &Value) -> Res<()> {
    let p = join2(prefix, "stamp.json");
    write_text(&p, &dumps_indent(want, 1)).at(&p)
}
/// An empty prefix; its parent folder, for the build folder and the log.
pub fn fresh(prefix: &str) -> Res<String> {
    rmtree(prefix);
    let beside = dirname(prefix);
    fs::create_dir_all(&beside).and_then(|_| fs::create_dir(prefix)).at(prefix)?;
    Ok(beside)
}

fn stage(c: &dyn Fn(&str) -> String, prefix: &str, tmp: &str, b: &mut Builder) -> Res<()> {
    let remove = |d: &str, f: &str| {
        let p = join!(prefix, d, f);
        fs::remove_file(&p).at(&p)
    };
    copy_tree(&join2(&c("sdl2"), "x86_64-w64-mingw32"), prefix, copy, false)?;
    // SDL2 stays a DLL: without its static archive, the exe's -static link cannot pick it by mistake (it would need a
    // dozen more system libraries and lose the DLL's own updates).
    for f in ["libSDL2.a", "libSDL2.la", "libSDL2_test.a", "libSDL2_test.la"] {
        remove("lib", f)?;
    }
    outln!("sdl2: staged");
    // 23 MB of headers, only read: links to the cache's files
    for name in ["vk_video", "vulkan"] {
        copy_tree(&join!(c("vulkan-headers"), "include", name), &join!(prefix, "include", name), placed, false)?;
    }
    outln!("vulkan-headers: staged");
    b.cmake("zlib", &c("zlib"), &join2(tmp, "zlib"), &["-DZLIB_BUILD_EXAMPLES=OFF"], None)?;
    // zlib linked statically: only libzlibstatic.a, under the name find_package(ZLIB) looks for.
    remove("lib", "libzlib.dll.a")?;
    remove("bin", "libzlib.dll")?;
    let z = join!(prefix, "lib", "libzlibstatic.a");
    replace(&z, &join!(prefix, "lib", "libz.a")).at(&z)?;
    b.cmake("glslang", &c("glslang"), &join2(tmp, "glslang"), &GLSLANG_OPTIONS, None)?;
    if !isdir(&c("ffmpeg")) {
        outln!("ffmpeg: not fetched: the exe builds with the host's headers and plays no movies");
        return Ok(());
    }
    let (include, bin) = (join2(&c("ffmpeg"), "include"), join2(&c("ffmpeg"), "bin"));
    for d in names(&include)? {
        copy_tree(&join2(&include, &d), &join!(prefix, "include", d), copy, false)?;
    }
    let to = join2(prefix, "bin");
    fs::create_dir_all(&to).at(&to)?;
    for f in names(&bin)?.iter().filter(|f| f.ends_with(".dll")) {
        place(&join2(&bin, f), &join2(&to, f))?;
    }
    outln!("ffmpeg: staged");
    Ok(())
}
pub fn main(argv: &[String]) -> i32 {
    let root = root();
    let work = fetch_toolchain::work_dir(&root);
    let spec = Spec::new(
        "vekta build-win-deps",
        "Build and stage the Windows build's libraries into one prefix (default work/win-deps), from the pinned \
         sources\nand packages vekta fetch-toolchain unpacked, with the pinned llvm-mingw.",
    )
    .opt("--cache", "default: work/toolchain-cache")
    .opt("--prefix", "default: work/win-deps")
    .opt("--llvm-mingw", "default: <cache>/llvm-mingw-linux (llvm-mingw on Windows)")
    .opt("--jobs", "default: KZ_JOBS, else every thread")
    .int();
    let a = match spec.parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let cache = a.get("--cache").map_or_else(|| join2(&work, "toolchain-cache"), String::from);
    let prefix = a.get("--prefix").map_or_else(|| join2(&work, "win-deps"), String::from);
    let c = |name: &str| join2(&cache, name);
    let own = if WINDOWS { "llvm-mingw" } else { "llvm-mingw-linux" };
    let llvm = a.get("--llvm-mingw").filter(|l| !l.is_empty()).map_or_else(|| c(own), String::from);
    let mut need: Vec<String> = PARTS[..4].iter().filter(|n| !isdir(&c(n))).map(|n| n.to_string()).collect();
    if !isdir(&join2(&llvm, "bin")) {
        need.insert(0, basename(&llvm));
    }
    if !need.is_empty() {
        errln!("build_win_deps: not fetched yet: {} (tools/release/fetch_toolchain.py)", need.join(", "));
        return 1;
    }
    let toolchain = join!(&root, "port", "cmake", "llvm-mingw.cmake");
    let run = || -> Res<i32> {
        let want = json!({
            "pins": fetch_toolchain::pins(&fetch_toolchain::load(&fetch_toolchain::manifest())?, &PARTS),
            "llvm_mingw": realpath(&llvm),
            "toolchain_file": sha256_file(&toolchain).at(&toolchain)?,
        });
        if is_current(&prefix, &want) {
            outln!("build_win_deps: {prefix} is current");
            return Ok(0);
        }
        let beside = fresh(&prefix)?;
        let (tmp, log_path) = (join2(&beside, "win-deps-build"), join2(&beside, "win-deps.log"));
        let done = File::create(&log_path).at(&log_path).and_then(|log| {
            let defines = vec![
                format!("-DCMAKE_TOOLCHAIN_FILE={toolchain}"),
                format!("-DLLVM_MINGW_ROOT={llvm}"),
                format!("-DKZ_WIN_DEPS={prefix}"),
            ];
            let mut b = Builder { log, env: Env::os(), prefix: prefix.clone(), jobs: jobs(&a), defines };
            stage(&c, &prefix, &tmp, &mut b)
        });
        if let Err(e) = done {
            errln!("build_win_deps: {e}\n(the whole log: {log_path})");
            return Ok(1);
        }
        rmtree(&tmp);
        write_stamp(&prefix, &want)?;
        outln!("build_win_deps: {prefix}");
        Ok(0)
    };
    run().unwrap_or_else(|e| {
        errln!("build_win_deps: {e}");
        1
    })
}
