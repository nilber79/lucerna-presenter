//! Compiles OMT's picture codec, `vendor/libvmx`.

use std::path::Path;

fn main() {
    let source = Path::new("../../vendor/libvmx/src");
    println!("cargo:rerun-if-changed={}", source.display());
    let is_arm = std::env::var("CARGO_CFG_TARGET_ARCH").is_ok_and(|a| a == "aarch64");
    // Only the files that need newer instructions are compiled with them:
    // the program must still start on a processor without. What asks for
    // them is `codec::is_supported`.
    let files: &[(&str, &[&str], &[&str])] = if is_arm {
        &[("vmxcodec", &[], &[]), ("vmxcodec_arm", &[], &[])]
    } else {
        &[
            ("vmxcodec", &[], &[]),
            ("vmxcodec_x86", &["-msse4.1", "-mbmi", "-mlzcnt"], &[]),
            (
                "vmxcodec_avx2",
                &["-mavx2", "-mbmi", "-mbmi2", "-mlzcnt"],
                &["/arch:AVX2"],
            ),
        ]
    };
    for (name, flags, microsoft_flags) in files {
        let mut build = cc::Build::new();
        build
            .cpp(true)
            .std("c++17")
            .warnings(false)
            // Unoptimized it is far too slow for video, also in debug builds.
            .opt_level(3)
            .file(source.join(name).with_extension("cpp"));
        if build.get_compiler().is_like_msvc() {
            build.flags(*microsoft_flags);
        } else {
            // Microsoft's way to align things, for compilers that don't know
            // it.
            build
                .flag("-D__declspec(x)=__declspec_##x")
                .flag("-D__declspec_align(n)=__attribute__((aligned(n)))")
                .flags(*flags);
        }
        build.compile(name);
    }
}
