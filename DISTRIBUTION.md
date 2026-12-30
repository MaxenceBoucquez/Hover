# Packaging Hover

The [test workflow](.github/workflows/installers.yml) builds on native runners. No signing keys are checked in. Artifacts are temporary, with no automatic release or publication.

Start with `cargo build --release --locked` on each target machine. Run the matching packaging script from the project root.

| Target | Tool | Command |
| --- | --- | --- |
| Windows x64 | Inno Setup 6 | `./packaging/windows.ps1` |
| macOS, native CPU | Xcode command line tools | `bash packaging/macos.sh` |
| Ubuntu amd64 | dpkg-deb | `bash packaging/linux.sh` |

For a local download chooser, place the four extracted files together, copy `docs/downloads.html` to `index.html`, add `docs/logo.png` as `logo.png` and generate `SHA256SUMS.txt` over the installers. Open the HTML page locally. Do not publish these test packages as signed releases.

For public distribution, test on clean machines, sign the Windows installer and app, sign and notarize the Mac app and package, and regenerate checksums after signing. The Windows Store path below is separate.

## Optional Windows MSIX

The repository ships source code. The MSIX manifest uses a provisional identity and the package is unsigned. Do not distribute a test package as a trusted installer.

## Build a package

Use the [build prerequisites](README.md#install) with a Windows SDK containing MakeAppx. From PowerShell in the project root, run the following.

~~~powershell
cargo test --locked
./packaging/build.ps1
~~~

The script builds the release profile and prints the SHA-256 digest of the unsigned MSIX in `dist`. Use `-DebugBuild` for local packaging checks.

## Before distribution

1. Review dependency licenses, including Slint, and choose a license for the project. Verify branding, permissions and the applicable [Spotify access tier](https://developer.spotify.com/personal/blog/2026-12-08-updates-to-spotify-for-developers). Do not publish session files, private certificates or developer secrets.
2. Reserve the app name in Partner Center. Replace Name, Publisher and PublisherDisplayName in `packaging/AppxManifest.xml` with the assigned values. Increment the version for each submission.
3. Document privacy practices and the reason for the desktop app’s runFullTrust capability. Test sign-in, installation, updates and launch at sign-in on a clean Windows machine.
4. Rebuild, run Windows certification tests and submit the package. Microsoft signs accepted Store packages. For independent MSIX distribution, use a trusted certificate matching the manifest publisher. See [Microsoft signing options](https://learn.microsoft.com/en-us/windows/apps/package-and-deploy/code-signing-options).
