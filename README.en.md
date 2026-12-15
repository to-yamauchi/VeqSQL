# VeqSQL

[日本語](README.md) | English

VeqSQL is a desktop application for connecting to multiple databases, running SQL, and reviewing changes before execution.

## Screenshots

The screenshots below use demonstration data and show an earlier interface; the current layout and branding may differ.

### Run SQL

Connect to a test SQLite database, run a query, and inspect the results.

![SQL editor and query results using a test SQLite database](docs/images/main-en.png)

### Review an update

Review the affected row count, current values, and expected values before applying an update.

![Review screen showing current and expected values before an update](docs/images/update-preview-en.png)

## License

VeqSQL source code is provided under the [MIT License](LICENSE). Third-party software, including components in `vendor/`, is subject to its own licenses and notices. Oracle connectivity uses drivers provided by Oracle, which are subject to separate Oracle license terms. Other external database drivers and runtime components may also have their own license terms.

## Build

Rust, Node.js, and a Windows or macOS build environment are required. See `scripts/build-windows.ps1` for Windows and `scripts/build-macos.sh` for macOS. External database libraries are downloaded during the build when needed.