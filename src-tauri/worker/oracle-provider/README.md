# Oracle provider bundle

Pinned Oracle.ManagedDataAccess 23.26.400 and its .NET Framework dependencies, downloaded from the official NuGet feed on 2026-11-22. `manifest.json` records the package versions, source URLs, package SHA256 and the SHA256 of each unmodified DLL. `build-worker.ps1` verifies DLL hashes before embedding them in the isolated worker. Building the application requires no .NET SDK or network download.

The worker targets x64 .NET Framework 4.7.2 or later. Oracle Client and Oracle ODBC installation are not required. Passwords are received through stdin and are never stored in this directory or passed as command-line arguments. Connection pooling is disabled. The normal Access ODBC implementation remains separate.

Oracle's Free Distribution, Hosting, and Use Terms and the Microsoft dependency licenses/notices are shipped under `licenses/oracle/` by the installer. The unmodified provider and its dependencies are included with the product without a separate driver fee. All DLL copyright notices are preserved.

To update: resolve the desired Oracle package and its complete net472 dependency graph from the official NuGet feed, select the appropriate .NET Framework assemblies, preserve the package license files/notices, regenerate and review the pinned manifest, run the real database regression suite, and rebuild. Do not update DLL files without updating the reviewed hashes and license copies.
