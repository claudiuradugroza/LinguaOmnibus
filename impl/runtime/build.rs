fn main() {
    // One GC implementation: the same C file the code generators embed.
    cc::Build::new()
        .compiler("clang")
        .file("../../stdlib/core/gc_kernels.c")
        .warnings(false)
        .compile("lo_gc_kernels");
    println!("cargo:rerun-if-changed=../../stdlib/core/gc_kernels.c");
}
