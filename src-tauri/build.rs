fn main() {
    println!("cargo:rerun-if-env-changed=VEQSQL_EDITION");
    println!("cargo:rerun-if-env-changed=SAFESQL_EXPERIMENTAL_ODBC_WORKER_BUILD");
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=windows-app.manifest");
    let windows = tauri_build::WindowsAttributes::new()
        .app_manifest(include_str!("windows-app.manifest"));
    tauri_build::try_build(tauri_build::Attributes::new().windows_attributes(windows))
        .expect("failed to build Tauri application");
}
