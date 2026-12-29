<div align="center">
  <img src="docs/logo.png" width="82" alt="SpotiPlayer">
  <h1>SpotiPlayer</h1>
  <p><strong>Keep your music in reach, even when Spotify is on another device.</strong></p>
  <p>Windows 10 &amp; 11 · x64 · Rust + Slint · French interface</p>
  <p><a href="#install">Install</a> · <a href="#connect-spotify">Connect Spotify</a> · <a href="#controls">Controls</a> · <a href="#how-the-queue-works">Queue</a></p>
  <img src="docs/compact.png" width="248" alt="Compact player showing the cover, track and artist">
  <p>Hover to expand. Move away to tuck it back into the corner.</p>
  <img src="docs/queue.png" width="560" alt="SpotiPlayer with the queue open beside the playback controls">
  <p><sub>Offline demo with generated artwork and fictional tracks</sub></p>
</div>

SpotiPlayer is an independent, always-on-top remote for Spotify Connect. Control the music on your PC, phone or speaker without switching windows. The player picks up colors from the album cover and stays out of Alt+Tab.

## Install

**Build from source.** This project has no signed installer or Microsoft Store release yet. The steps below build the app locally. You can try the interface without a Spotify account.

### 1. Install the build tools

- Install [Visual Studio Build Tools](https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio-2022). Select **Desktop development with C++**, the x64 MSVC tools and a Windows SDK.
- Install [Rust stable](https://rustup.rs/) with the default Windows MSVC toolchain and [Git for Windows](https://git-scm.com/download/win).
- Open a new PowerShell window.

### 2. Build and launch

~~~powershell
git clone https://github.com/MaxenceBoucquez/SpotiPlayer.git
Set-Location SpotiPlayer
cargo build --release --locked
.\target\release\spotiplayer.exe
~~~

The first build downloads dependencies and may take several minutes. For a silent preview, run the following command instead of the last line.

~~~powershell
.\target\release\spotiplayer.exe --demo
~~~

For a permanent shortcut, copy the built file to a stable location before enabling launch at sign-in. To update, quit the player, run `git pull --ff-only` and rebuild. Replace the copy if you moved it.

## Connect Spotify

You need Spotify Premium for playback controls and an active Spotify Connect device. The public source contains no shared Spotify credentials. For personal development, register your own app under [Spotify’s access rules](https://developer.spotify.com/personal/blog/2026-12-08-updates-to-spotify-for-developers).

1. Open the [Spotify Developer Dashboard](https://developer.spotify.com/dashboard) and create an app using the **Web API**.
2. Add this exact redirect URI and save it.

   ~~~text
   http://127.0.0.1:43821/callback
   ~~~

3. Copy the **Client ID** into SpotiPlayer. Never paste a client secret. Click **Connexion à Spotify** and approve the request in your browser within three minutes.
4. Start a track in Spotify on any device using the same account. SpotiPlayer controls that device. Audio stays on the device you selected.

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
| Left-click the green tray icon | Hide or show the player |
| Right-click the tray icon | Toggle **Lancer au démarrage** or quit |

If the icon is missing, check the hidden icons near the Windows clock. The window’s close button also quits the app.

## How the queue works

Spotify controls the queue by default. Clicking a song advances through the preceding tracks using Next. This can take a moment. If the order changes during the operation, SpotiPlayer stops advancing.

Dragging a song or removing one with **×** activates an in-memory queue for supported tracks. The current song keeps playing. At the next handoff, SpotiPlayer sends the edited sequence to the active device. **This can replace the original Spotify playback context.** Only tracks returned by Spotify are available. Removing every entry pauses playback at the end of the current song.

Switching devices on the same song keeps the selection. Choosing another song in the list advances to its first occurrence. Choosing a song outside it returns control to Spotify. Polling, crossfade and network delays can affect transitions.

## Privacy and troubleshooting

SpotiPlayer uses OAuth with PKCE and a temporary loopback listener. It requests `user-read-playback-state`, `user-modify-playback-state`, `user-library-read` and `user-library-modify`. Windows DPAPI protects the refresh token under `%LOCALAPPDATA%\SpotiPlayer` for the current Windows user.

- **Sign-in fails** — Check the redirect URI character for character, including the port. Confirm that your account has access to the developer app.
- **No playback** — Start a song in Spotify and select an available device.
- **Sign out** — Quit the player and run `.\target\release\spotiplayer.exe --logout`. You can also [revoke access in Spotify](https://www.spotify.com/account/apps/).
- **Remove the app** — Disable launch at sign-in, sign out, then delete your local build and shortcuts.

## Development

~~~powershell
cargo test --locked
cargo run --locked -- --demo --smoke-test
~~~

The graphical smoke test needs an interactive Windows desktop. It runs on simulated tracks without changing your Spotify library. See [Windows packaging](DISTRIBUTION.md) for MSIX instructions.

SpotiPlayer is an independent project. It is not affiliated with or endorsed by Spotify.
