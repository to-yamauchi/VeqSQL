fn main() {
    println!("cargo:rerun-if-env-changed=SAFESQL_EXPERIMENTAL_ODBC_WORKER_BUILD");
    tauri_build::build()
}
