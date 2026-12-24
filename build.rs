fn main() {
    println!("cargo:rerun-if-changed=migrations");
    println!("cargo:rerun-if-changed=web/dist");
    println!("cargo:rustc-check-cfg=cfg(with_ui)");
    println!("cargo:rustc-check-cfg=cfg(pug_release)");
    // Only optimized builds from an upstream tag offer online updates.
    for name in [
        "GITHUB_ACTIONS",
        "GITHUB_REPOSITORY",
        "GITHUB_REF",
        "PUG_VERSION",
    ] {
        println!("cargo:rerun-if-env-changed={name}");
    }
    let env = |name| std::env::var(name).unwrap_or_default();
    let version = env("PUG_VERSION");
    if env("PROFILE") == "release"
        && env("GITHUB_ACTIONS") == "true"
        && env("GITHUB_REPOSITORY") == "mebtte/pug"
        && !version.is_empty()
        && env("GITHUB_REF") == format!("refs/tags/{version}")
    {
        println!("cargo:rustc-cfg=pug_release");
    }
    // Development can use the separate Vite server. A release always ships its UI.
    if std::path::Path::new("web/dist/index.html").is_file() {
        println!("cargo:rustc-cfg=with_ui");
    } else if std::env::var("PROFILE").as_deref() == Ok("release") {
        panic!("Build the frontend first: npm --prefix web run build");
    }
}
