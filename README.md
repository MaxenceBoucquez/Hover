<div align="center">
  <img src="docs/logo.png" width="82" alt="Hover">
  <h1>Hover</h1>
  <p><strong>Your music, one hover away.</strong></p>
  <p>Windows · macOS · Linux · Rust + Slint · French interface</p>
  <p><a href="#install">Install</a> · <a href="#connect-spotify">Connect Spotify</a> · <a href="#controls">Controls</a> · <a href="#how-the-queue-works">Queue</a></p>
  <a href="docs/hover-demo.mp4"><img src="docs/hover-demo.gif" width="800" alt="Hover expands to show playback controls, volume, the next tracks and album search"></a>
  <p><a href="docs/hover-demo.mp4"><strong>Watch the 16-second demo</strong></a> · MP4 · Silent</p>
  <p><sub>Preview of the development build with Spotify catalog results and simulated playback.</sub></p>
</div>

Hover is an independent, always-on-top remote for Spotify Connect. Control the music on your PC, phone or speaker without switching windows. The player picks up colors from the album cover. On Windows it stays out of Alt+Tab. Search for tracks, albums and playlists, then browse a collection from the compact player.

## Install

<p align="center">
  <a href="https://github.com/MaxenceBoucquez/Hover/releases/download/v0.1.0/Hover-Windows-x64-Setup.exe"><img src="docs/download-Windows-x64-Setup.svg" alt="Download Hover for Windows x64"></a>
  <a href="https://github.com/MaxenceBoucquez/Hover/releases/download/v0.1.0/Hover-macOS-arm64.pkg"><img src="docs/download-macOS-arm64.svg" alt="Download Hover for macOS Apple silicon"></a>
  <a href="https://github.com/MaxenceBoucquez/Hover/releases/download/v0.1.0/Hover-macOS-x86_64.pkg"><img src="docs/download-macOS-x86_64.svg" alt="Download Hover for macOS Intel"></a>
  <a href="https://github.com/MaxenceBoucquez/Hover/releases/download/v0.1.0/Hover-Linux-amd64.deb"><img src="docs/download-Linux-amd64.svg" alt="Download Hover for Linux amd64"></a>
</p>

[Release notes](https://github.com/MaxenceBoucquez/Hover/releases/tag/v0.1.0) · [SHA-256 checksums](https://github.com/MaxenceBoucquez/Hover/releases/download/v0.1.0/SHA256SUMS.txt)

Choose your platform above. Windows requires Windows 10 or 11. The Linux package was tested on Ubuntu 22.04. Live playback requires Spotify Premium and [your own Spotify Client ID](#connect-spotify).

Windows and macOS builds lack trusted publisher signatures. The Mac app is signed ad hoc and has not been notarized. If the OS blocks installation, keep its protections enabled and build locally instead.

- **Windows** — Run the setup wizard and open Hover from Start.
- **macOS** — Check Apple menu → About This Mac to choose your package. The package targets Applications.
- **Linux** — From the folder containing the package, run `sudo apt install ./Hover-Linux-amd64.deb` and open Hover from the desktop launcher. Other Debian-based distributions may need different dependencies.

Windows has the tray menu and launch-at-sign-in integration. On Mac and Linux, use the close button to quit. Window placement and always-on-top behavior depend on the desktop environment, especially under Wayland.

### Build from source

Install [Rust stable](https://rustup.rs/) and Git. On Windows use the MSVC toolchain and Visual Studio Build Tools with Desktop development with C++ and a Windows SDK. On macOS install Xcode Command Line Tools. On Ubuntu install `build-essential pkg-config libdbus-1-dev libxkbcommon-x11-0 libgl1 libegl1 xdg-utils`.

~~~sh
git clone https://github.com/MaxenceBoucquez/Hover.git
cd Hover
cargo run --release --locked -- --demo
~~~

The first build downloads dependencies. The silent demo needs no Spotify account. Run `cargo run --release --locked` for live playback.

## Connect Spotify

You need Spotify Premium for playback controls and an active Spotify Connect device. The public source contains no shared Spotify credentials. For personal use, register your own app under [Spotify’s current access rules](https://developer.spotify.com/personal/blog/2026-12-08-updates-to-spotify-for-developers). Check Spotify’s current tier limits before sharing an app with other users.

1. Open the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard) and create an app using the **Web API**.
2. Add this exact redirect URI and save it.

   ~~~text
   http://127.0.0.1:43821/callback
   ~~~

3. Copy the **Client ID** into Hover. Never paste a client secret. Click **Connexion à Spotify** and approve the request in your browser within three minutes.
4. Start a track in Spotify on any device using the same account. Hover controls that device. Audio stays on the device you selected.

Hover asks for `user-read-playback-state`, `user-modify-playback-state`, `user-library-read`, `user-library-modify`, `playlist-read-private` and `playlist-read-collaborative`. These permissions let it show and control playback, search your library, and display your playlists.

## Controls

| Gesture | Result |
| --- | --- |
| Hover over the compact player | Reveal artwork, progress and playback controls |
| Drag the cover or right-click it | Move freely or switch between the two right corners |
| Double-click the cover | Open the album in Spotify, with a web fallback |
| Click or drag the progress bar | Preview a timestamp and seek on release |
| Scroll over the player | Change device volume in four-point steps where supported |
| Click the heart | Save or remove the current track from Liked Songs |
| Click the list beside the heart | Open **À suivre** and scroll through upcoming tracks |
| Click the outer playback buttons | Toggle shuffle or cycle repeat through off, context and track |
| Left-click the green and black tray icon | Hide or show the player |
| Right-click the tray icon | Toggle **Lancer au démarrage** or quit |

### Search and browse

Search the Spotify catalog for tracks, albums and playlists. Click an album or playlist result to open its track list. From **Mes playlists** or **Titres likés**, open a collection and use its search box to find tracks by title or artist. More tracks load as you scroll.

Click a track in an album, playlist or **Titres likés** to start it in that collection. Hover keeps the collection context so Spotify can continue with its following tracks, and shows the tracks Spotify reports in the queue.

The tray controls are Windows-only. If the icon is missing, check the hidden icons near the Windows clock. The window’s close button also quits the app.

## How the queue works

Spotify controls the queue by default. Clicking a song in the current queue advances through the preceding tracks using Next. This can take a moment. If the order changes during the operation, Hover stops advancing. Selecting a track from an album, playlist or **Titres likés** starts playback at its position in that collection so the following tracks stay available.

Dragging a song or removing one with **×** activates an in-memory queue for supported tracks. The current song keeps playing. At the next handoff, Hover sends the edited sequence to the active device. **This can replace the original Spotify playback context.** Only tracks returned by Spotify are available. Removing every entry pauses playback at the end of the current song.

Switching devices on the same song keeps the selection. Choosing another song in the list advances to its first occurrence. Choosing a song outside it returns control to Spotify. Polling, crossfade and network delays can affect transitions.

## Privacy and troubleshooting

Hover uses OAuth with PKCE and a temporary loopback listener. It requests `user-read-playback-state`, `user-modify-playback-state`, `user-library-read`, `user-library-modify`, `playlist-read-private` and `playlist-read-collaborative`. Windows DPAPI protects the refresh token under `%LOCALAPPDATA%\Hover` for the current Windows user. macOS uses Keychain and Linux uses Secret Service. If the vault is unavailable, the session stays in memory.

- **Sign-in fails** — Check the redirect URI character for character, including the port. Confirm that your account has access to the developer app.
- **No playback** — Start a song in Spotify and select an available device.
- **Sign out** — Quit the player and run `.\target\release\hover.exe --logout`. On Linux or macOS run the built binary with `--logout`. You can also [revoke access in Spotify](https://www.spotify.com/account/apps/).
- **Remove the app** — Sign out and uninstall Hover from Windows Settings, remove Hover.app from Applications, or run `sudo apt remove hover-spotify-remote` on Ubuntu.

## Development

~~~powershell
cargo test --locked
cargo run --locked -- --demo --launch-test
~~~

The graphical smoke test needs an interactive Windows desktop. It runs on simulated tracks without changing your Spotify library. For the Windows interaction test use `cargo run --locked -- --demo --smoke-test`. See [packaging instructions](DISTRIBUTION.md).

Hover is an independent project. It is not affiliated with or endorsed by Spotify.
