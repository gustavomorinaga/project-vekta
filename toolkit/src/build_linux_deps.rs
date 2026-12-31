//! tools/release/build_linux_deps.py: builds and stages the Linux build's libraries into one prefix (default
//! work/linux-deps), from the pinned sources and packages `fetch-toolchain --host native` unpacked, with the pinned
//! Zig (port/cmake/zig-linux.cmake).
//!
//!   SDL2            built from source, shared, with no video or audio drivers: only to link against (its headers, its
//!                   CMake package and libSDL2-2.0.so). The game runs with the system's libSDL2-2.0.so.0, which
//!                   carries the system's X11, Wayland and audio drivers; SDL2 keeps one ABI across 2.x.
//!   zlib            built from source, static (lib/libz.a)
//!   glslang         built from source, static, HLSL front end on, no optimizer, no tools (as for Windows)
//!   Vulkan headers  include/vulkan, include/vk_video (the Vulkan loader is opened at run time)
//!   FFmpeg          include/lib* (the movie loader's headers) and ffmpeg/lib*.so.<major> (loaded at run time:
//!                   kzbuild puts them in <build>/lib, which tools/play.sh puts on LD_LIBRARY_PATH)
//!
//! The Vulkan headers and FFmpeg's libraries are hard links to the cache's files where the file system makes them
//! (fetch_toolchain::place), copies elsewhere: nothing writes to them after this.
//!
//! The prefix's stamp.json records the pins it was made from; a run with the same pins does nothing. CMake and Ninja:
//! the pinned ones (cmake-linux, ninja-linux). Exit 0 = staged, 1 = a step failed.
use crate::args::Spec;
use crate::build_win_deps::{
    Builder, GLSLANG_OPTIONS, copy, copy_tree, fresh, is_current, jobs, names, placed, write_stamp,
};
use crate::fetch_toolchain;
use crate::proc::Env;
use crate::py::*;
use crate::{errln, join, outln};
use regex_lite::Regex;
use serde_json::json;
use std::fs::{self, File};

const PARTS: [&str; 8] =
    ["zig", "cmake-linux", "ninja-linux", "sdl2-src", "zlib", "glslang", "vulkan-headers", "ffmpeg-linux"];
const FFMPEG_LIBS: [&str; 5] = ["libavcodec.", "libavformat.", "libavutil.", "libswscale.", "libswresample."];
/// -Os, not Release's -O3: the pinned Zig's clang takes about 18 GB and 20 s on glslang's SPIRV/doc.cpp at -O1 and
/// above (its inliner; -O2 -fno-inline or -Os: under 200 MB and 1 s, measured 2026-11-20), which killed release.yml's
/// linux job (exit 137) and would stop a 16 GB PC's first build of the Linux folder.
const GLSLANG_CXX_FLAGS: &str = "-DCMAKE_CXX_FLAGS_RELEASE=-Os -DNDEBUG";
/// SDL2 for linking only: every driver that would need the system's headers is off.
const SDL2_OPTIONS: &[&str] = &[
    "-DSDL_SHARED=ON",
    "-DSDL_STATIC=OFF",
    "-DSDL_TEST=OFF",
    "-DSDL2_DISABLE_SDL2MAIN=ON",
    "-DSDL_X11=OFF",
    "-DSDL_WAYLAND=OFF",
    "-DSDL_KMSDRM=OFF",
    "-DSDL_OPENGL=OFF",
    "-DSDL_OPENGLES=OFF",
    "-DSDL_VULKAN=ON",
    "-DSDL_ALSA=OFF",
    "-DSDL_PULSEAUDIO=OFF",
    "-DSDL_PIPEWIRE=OFF",
    "-DSDL_JACK=OFF",
    "-DSDL_SNDIO=OFF",
    "-DSDL_OSS=OFF",
    "-DSDL_LIBUDEV=OFF",
    "-DSDL_DBUS=OFF",
    "-DSDL_IBUS=OFF",
    "-DSDL_HIDAPI_LIBUSB=OFF",
    "-DSDL_RPATH=OFF",
    "-DSDL_LIBSAMPLERATE=OFF",
    "-DSDL_DIRECTFB=OFF",
    "-DSDL_RPI=OFF",
    "-DSDL_VIVANTE=OFF",
    "-DSDL_OFFSCREEN=ON",
];

/// libSDL2.so -> libSDL2-2.0.so in SDL2's build folder, before its install (issue #195). SDL2's install makes that
/// link with execute_process(COMMAND ${CMAKE_COMMAND} ...), the CMake path unquoted (SDL2 2.32.10 CMakeLists.txt, the
/// install(CODE) under SDL_SHARED): our CMake is in work/toolchain-cache, so a folder with a space in its path
/// ("Recomp Library") splits it, the link is silently not made and install(FILES libSDL2.so) stops the build.
fn sdl2_dev_link(build: &str) -> Res<()> {
    let link = join2(build, "libSDL2.so");
    if lexists(&link) { Ok(()) } else { fetch_toolchain::symlink("libSDL2-2.0.so", &link).at(&link) }
}
/// A wheel (Zig's) and a zip (Ninja's) may carry no file modes: the programs must run.
fn make_executable(cache: &str) -> Res<()> {
    #[cfg(not(unix))]
    let _ = cache;
    #[cfg(unix)]
    for p in [join!(cache, "zig", "zig"), join!(cache, "ninja-linux", "ninja")] {
        use std::os::unix::fs::PermissionsExt;
        if isfile(&p) {
            let mut m = fs::metadata(&p).at(&p)?.permissions();
            m.set_mode(m.mode() | 0o755);
            fs::set_permissions(&p, m).at(&p)?;
        }
    }
    Ok(())
}
/// "libavcodec.so.63" for "libavcodec.so.63.1.102": the name the loader asks for.
fn soname(f: &str) -> Option<String> {
    let rx = Regex::new(r"^(lib\w+\.so\.\d+)\.\d+\.\d+$").unwrap();
    rx.captures(f).filter(|_| FFMPEG_LIBS.iter().any(|l| f.starts_with(l))).map(|m| m[1].to_string())
}
fn stage(c: &dyn Fn(&str) -> String, prefix: &str, tmp: &str, b: &mut Builder) -> Res<()> {
    // 23 MB of headers, only read: links to the cache's files
    for name in ["vk_video", "vulkan"] {
        copy_tree(&join!(c("vulkan-headers"), "include", name), &join!(prefix, "include", name), placed, true)?;
    }
    outln!("vulkan-headers: staged");
    b.cmake("sdl2", &c("sdl2-src"), &join2(tmp, "sdl2"), SDL2_OPTIONS, Some(sdl2_dev_link))?;
    b.cmake("zlib", &c("zlib"), &join2(tmp, "zlib"), &["-DZLIB_BUILD_EXAMPLES=OFF"], None)?;
    // zlib linked statically: no shared library for find_package(ZLIB) to prefer
    let lib = join2(prefix, "lib");
    for f in names(&lib)?.iter().filter(|f| f.starts_with("libz.so")) {
        let p = join2(&lib, f);
        fs::remove_file(&p).at(&p)?;
    }
    let glslang: Vec<&str> = GLSLANG_OPTIONS.iter().copied().chain([GLSLANG_CXX_FLAGS]).collect();
    b.cmake("glslang", &c("glslang"), &join2(tmp, "glslang"), &glslang, None)?;
    let (include, libs) = (join2(&c("ffmpeg-linux"), "include"), join2(&c("ffmpeg-linux"), "lib"));
    for d in names(&include)? {
        copy_tree(&join2(&include, &d), &join!(prefix, "include", d), copy, true)?;
    }
    let ff = join2(prefix, "ffmpeg");
    fs::create_dir(&ff).at(&ff)?;
    // each library under the name the loader asks for (libavcodec.so.63): the real file, whether the tree still has
    // the package's symlinks or (a release folder) only libavcodec.so.63.1.102
    for f in names(&libs)? {
        let src = join2(&libs, &f);
        if let Some(n) = soname(&f).filter(|_| !islink(&src)) {
            placed(&src, &join2(&ff, &n))?;
        }
    }
    outln!("ffmpeg: staged");
    Ok(())
}
pub fn main(argv: &[String]) -> i32 {
    let root = root();
    let work = fetch_toolchain::work_dir(&root);
    let spec = Spec::new(
        "vekta build-linux-deps",
        "Build and stage the Linux build's libraries into one prefix (default work/linux-deps), from the pinned \
         sources and\npackages vekta fetch-toolchain --host native unpacked, with the pinned Zig.",
    )
    .opt("--cache", "default: work/toolchain-cache")
    .opt("--prefix", "default: work/linux-deps")
    .opt("--jobs", "default: KZ_JOBS, else every thread")
    .int();
    let a = match spec.parse(argv) {
        Ok(a) => a,
        Err(rc) => return rc,
    };
    let cache = a.get("--cache").map_or_else(|| join2(&work, "toolchain-cache"), String::from);
    let prefix = a.get("--prefix").map_or_else(|| join2(&work, "linux-deps"), String::from);
    let c = |name: &str| join2(&cache, name);
    let need: Vec<&str> = PARTS.iter().filter(|n| !isdir(&c(n))).copied().collect();
    if !need.is_empty() {
        errln!(
            "build_linux_deps: not fetched yet: {} (tools/release/fetch_toolchain.py --host native and --only \
             zlib,glslang,vulkan-headers)",
            need.join(", ")
        );
        return 1;
    }
    let toolchain = join!(&root, "port", "cmake", "zig-linux.cmake");
    let wrapper = join!(&root, "tools", "release", "zig", "cc");
    let run = || -> Res<i32> {
        make_executable(&cache)?;
        let want = json!({
            "pins": fetch_toolchain::pins(&fetch_toolchain::load(&fetch_toolchain::manifest())?, &PARTS),
            "toolchain_file": sha256_file(&toolchain).at(&toolchain)?,
            "wrapper": sha256_file(&wrapper).at(&wrapper)?,
        });
        if is_current(&prefix, &want) {
            outln!("build_linux_deps: {prefix} is current");
            return Ok(0);
        }
        let beside = fresh(&prefix)?;
        let (tmp, log_path) = (join2(&beside, "linux-deps-build"), join2(&beside, "linux-deps.log"));
        // PATH with the pinned CMake and Ninja first; the Zig wrappers find Zig in the cache
        let mut env = Env::os();
        let path = env.text("PATH").to_string();
        env.set("PATH", format!("{}:{}:{path}", join!(&cache, "cmake-linux", "bin"), c("ninja-linux")));
        env.set("KZ_ZIG", join!(&cache, "zig", "zig"));
        env.set("KZ_WORK", work.as_str());
        let done = File::create(&log_path).at(&log_path).and_then(|log| {
            let defines = vec![format!("-DCMAKE_TOOLCHAIN_FILE={toolchain}"), format!("-DKZ_LINUX_DEPS={prefix}")];
            let mut b = Builder { log, env, prefix: prefix.clone(), jobs: jobs(&a), defines };
            stage(&c, &prefix, &tmp, &mut b)
        });
        if let Err(e) = done {
            errln!("build_linux_deps: {e}\n(the whole log: {log_path})");
            return Ok(1);
        }
        rmtree(&tmp);
        write_stamp(&prefix, &want)?;
        outln!("build_linux_deps: {prefix}");
        Ok(0)
    };
    run().unwrap_or_else(|e| {
        errln!("build_linux_deps: {e}");
        1
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_of_libraries() {
        assert_eq!(soname("libavcodec.so.63.1.102").as_deref(), Some("libavcodec.so.63"));
        for f in ["libavcodec.so.63", "libavcodec.so", "libavfilter.so.1.2.3", "libavcodec.so.63.1.102.1"] {
            assert_eq!(soname(f), None, "{f}");
        }
    }
    #[cfg(unix)]
    #[test]
    fn the_link_before_sdl2s_install() {
        let d = join!(std::env::temp_dir().to_string_lossy(), format!("Recomp Library {}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        sdl2_dev_link(&d).unwrap();
        sdl2_dev_link(&d).unwrap();
        assert_eq!(fs::read_link(join2(&d, "libSDL2.so")).unwrap().to_str(), Some("libSDL2-2.0.so"));
        rmtree(&d);
    }
}
