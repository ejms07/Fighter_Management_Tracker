fn main() {
    slint_build::compile("ui/app.slint").expect("Slint UI failed to compile");

    #[cfg(windows)]
    build_windows_icon();
}

#[cfg(windows)]
fn build_windows_icon() {
    use std::fs::File;
    use std::io::BufWriter;
    use std::path::PathBuf;

    use ico::{IconDir, IconDirEntry, IconImage, ResourceType};

    let source = image::open("assets/Fighter_Management_Tracker.png")
        .expect("Application icon PNG failed to load")
        .into_rgba8();
    let icon_path = PathBuf::from(std::env::var_os("OUT_DIR").expect("OUT_DIR is unavailable"))
        .join("fighter-management-tracker.ico");
    let mut directory = IconDir::new(ResourceType::Icon);
    for size in [16, 32, 48, 64, 128, 256] {
        let resized =
            image::imageops::resize(&source, size, size, image::imageops::FilterType::Lanczos3);
        let icon = IconImage::from_rgba_data(size, size, resized.into_raw());
        directory.add_entry(
            IconDirEntry::encode(&icon).expect("Application icon entry failed to encode"),
        );
    }
    directory
        .write(BufWriter::new(
            File::create(&icon_path).expect("Application icon file failed to create"),
        ))
        .expect("Application icon file failed to write");

    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("gnu") {
        compile_windows_icon_gnu(&icon_path);
    } else {
        winresource::WindowsResource::new()
            .set_icon(icon_path.to_string_lossy().as_ref())
            .compile()
            .expect("Application icon resource failed to compile");
    }

    println!("cargo:rerun-if-changed=assets/Fighter_Management_Tracker.png");
}

#[cfg(windows)]
fn compile_windows_icon_gnu(icon_path: &std::path::Path) {
    let staging =
        std::env::temp_dir().join(format!("fighter-management-icon-{}", std::process::id()));
    std::fs::create_dir_all(&staging).expect("Icon staging directory failed to create");
    let staged_icon = staging.join("app.ico");
    let resource = staging.join("app.rc");
    let object = staging.join("app_icon.o");
    std::fs::copy(icon_path, &staged_icon).expect("Application icon failed to stage");
    std::fs::write(
        &resource,
        format!(
            "1 ICON \"{}\"\n",
            staged_icon.to_string_lossy().replace('\\', "\\\\")
        ),
    )
    .expect("Application icon resource failed to write");

    let target = std::env::var("CARGO_CFG_TARGET_ARCH").expect("Target architecture is missing");
    let mut compiler = std::process::Command::new("windres");
    if target == "x86_64" {
        compiler.args(["--target", "pe-x86-64"]);
    } else if target == "x86" {
        compiler.args(["--target", "pe-i386"]);
    }
    let status = compiler
        .arg(&resource)
        .args(["-O", "coff"])
        .arg("-o")
        .arg(&object)
        .status()
        .expect("windres failed to start");
    assert!(
        status.success(),
        "Application icon resource failed to compile"
    );
    println!("cargo:rustc-link-arg={}", object.display());
}
