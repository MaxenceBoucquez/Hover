# Local playback with Spotify Soloist

This optional integration is available in the source build on feature/soloist. The v0.1.0 installers only control an existing Spotify Connect device.

1. Set up [Hover authentication](README.md#connect-spotify). Generate your private key following [Spotify’s guide](https://developer.spotify.com/personal/documentation/soloist/tutorials/getting-started). This key is separate from the Client ID.
2. Get the [official Soloist binary](https://developer.spotify.com/personal/documentation/soloist/reference/downloads-and-updates) and extract it. Spotify supports Windows x64, Apple silicon and selected Linux architectures. Intel Macs can still use remote control.
3. Quit Hover. On Windows run the following from the project directory, specifying the extracted file. The script checks the publisher, copies the client into your local app data and saves only the executable path in your user environment. Enter the key directly at the Soloist prompt.

    ~~~powershell
    .\Enable-Soloist.ps1 -SoloistPath C:\path\to\soloist.exe
    cargo run --release --locked
    ~~~

    On Linux or Apple silicon, in the same shell:

    ~~~sh
    export HOVER_SOLOIST="/absolute/path/to/soloist"
    "$HOVER_SOLOIST" setup-api-key
    cargo run --release --locked
    ~~~

4. Start playback in Spotify on the same network and choose **Hover** in the device picker. Wait until you hear audio from Hover before closing Spotify and the web player. Switching to another device intentionally moves playback there. Hover never forces a transfer.

Keep Hover running. Hiding it in the Windows tray keeps playback active. Quitting stops the Soloist process it launched. If Soloist is unavailable, remote control still works. Check for an expired build or missing key by running the same binary with --device-name Hover after quitting Hover. Update the binary from Spotify when it expires.

To disable, quit Hover and remove HOVER_SOLOIST from the launch environment. On Windows run [Environment]::SetEnvironmentVariable('HOVER_SOLOIST', $null, 'User') in PowerShell and open a fresh session. Soloist manages its own saved key and Connect session independently of Hover sign-out.
