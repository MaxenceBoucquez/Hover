use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::PathBuf,
    ptr::{null, null_mut},
    time::{Duration, Instant},
};
use url::Url;
#[cfg(windows)]
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const REDIRECT: &str = "http://127.0.0.1:43821/callback";
#[cfg(windows)]
pub fn open(url: &str) -> Result<()> {
    std::process::Command::new("rundll32.exe")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()?;
    Ok(())
}
#[cfg(windows)]
fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("Hover/session")
}
// Keep existing Windows sessions when upgrading from the former app name.
#[cfg(windows)]
pub fn migrate_session() {
    let dir = path().parent().unwrap().to_path_buf();
    let old = dir.with_file_name("SpotiPlayer");
    if !old.is_dir() || fs::create_dir_all(&dir).is_err() {
        return;
    }
    for file in ["session", "session.v5"] {
        let target = dir.join(file);
        if !target.exists() {
            let _ = fs::rename(old.join(file), target);
        }
    }
}
#[cfg(windows)]
fn protect(bytes: &mut [u8], encrypt: bool) -> Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len().try_into()?,
        pbData: bytes.as_mut_ptr(),
    };
    unsafe {
        let mut out = std::mem::zeroed();
        let ok = if encrypt {
            CryptProtectData(&input, null(), null(), null(), null(), 1, &mut out)
        } else {
            CryptUnprotectData(&input, null_mut(), null(), null(), null(), 1, &mut out)
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let result = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(result)
    }
}
#[cfg(windows)]
pub fn legacy_id() -> Option<String> {
    let bytes = protect(&mut fs::read(path()).ok()?, false).ok()?;
    serde_json::from_slice::<(String, String)>(&bytes)
        .ok()
        .map(|pair| pair.0)
}
#[cfg(windows)]
pub fn load() -> Result<(String, String)> {
    Ok(serde_json::from_slice(&protect(
        &mut fs::read(path().with_extension("v5"))?,
        false,
    )?)?)
}
#[cfg(windows)]
pub fn forget() {
    let _ = fs::remove_file(path());
    let _ = fs::remove_file(path().with_extension("v5"));
}
fn random() -> String {
    let mut data = [0; 32];
    getrandom::fill(&mut data).expect("Windows RNG");
    B64.encode(data)
}
fn callback(line: &str, state: &str) -> Option<String> {
    let target = line.strip_prefix("GET ")?.split_whitespace().next()?;
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    let params: HashMap<_, _> = url.query_pairs().collect();
    if url.path() != "/callback" || params.get("state")? != state {
        return None;
    }
    Some(
        params
            .get("code")
            .map(|v| v.to_string())
            .unwrap_or_default(),
    )
}
fn authorize(id: &str, verifier: &str) -> Result<String> {
    let server = TcpListener::bind("127.0.0.1:43821")?;
    server.set_nonblocking(true)?;
    let state = random();
    let mut url = Url::parse("https://accounts.spotify.com/authorize")?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", id),
        ("response_type", "code"),
        ("redirect_uri", REDIRECT),
        (
            "scope",
            "user-read-playback-state user-modify-playback-state user-library-read user-library-modify playlist-read-private playlist-read-collaborative",
        ),
        ("state", &state),
        ("code_challenge_method", "S256"),
        ("code_challenge", &B64.encode(Sha256::digest(verifier))),
    ]);
    open(url.as_str())?;
    let start = Instant::now();
    while start.elapsed().as_secs() < 180 {
        let Ok((mut stream, _)) = server.accept() else {
            std::thread::sleep(Duration::from_millis(75));
            continue;
        };
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        let mut buf = [0; 8192];
        let mut n = 0;
        while n < buf.len() && !buf[..n].contains(&10) {
            match stream.read(&mut buf[n..]) {
                Ok(0) | Err(_) => break,
                Ok(count) => n += count,
            }
        }
        let Some(code) = callback(&String::from_utf8_lossy(&buf[..n]), &state) else {
            continue;
        };
        let _=stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nConnection: close\r\n\r\nVous pouvez retourner dans Hover.");
        if code.is_empty() {
            return Err("Accès refusé".into());
        }
        return Ok(code);
    }
    Err("Délai dépassé".into())
}
pub fn token(http: &ureq::Agent, id: &str, refresh: &mut String) -> Result<String> {
    let mut form = vec![("client_id", id)];
    let (code, verifier);
    if refresh.is_empty() {
        verifier = random();
        code = authorize(id, &verifier)?;
        form.extend([
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", REDIRECT),
            ("code_verifier", &verifier),
        ]);
    } else {
        form.extend([
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh.as_str()),
        ]);
    }
    let data: Value = serde_json::from_slice(
        &http
            .post("https://accounts.spotify.com/api/token")
            .send_form(form)?
            .body_mut()
            .read_to_vec()?,
    )?;
    let access = data["access_token"].as_str().ok_or("Token absent")?;
    if let Some(new) = data["refresh_token"].as_str() {
        *refresh = new.to_owned();
        #[cfg(windows)]
        fs::create_dir_all(path().parent().unwrap())?;
        #[cfg(windows)]
        fs::write(
            path().with_extension("v5"),
            protect(&mut serde_json::to_vec(&(id, refresh))?, true)?,
        )?;
    }
    #[cfg(not(windows))]
    if data["refresh_token"].is_string() {
        let session = serde_json::to_string(&(id, refresh))?;
        // Never fall back to plaintext if no desktop vault is unlocked.
        if vault().and_then(|v| v.set_password(&session)).is_err() {
            eprintln!("No credential store available. Session is memory-only.");
        }
    }
    Ok(access.to_owned())
}
#[test]
fn validate_callback() {
    assert_eq!(
        callback("GET /callback?code=ok&state=a HTTP/1.1", "a").as_deref(),
        Some("ok")
    );
    assert!(callback("GET /callback?code=ok&state=b HTTP/1.1", "a").is_none());
    assert!(callback("GET /other?code=ok&state=a HTTP/1.1", "a").is_none());
}

#[cfg(not(windows))]
fn vault() -> keyring::Result<keyring::Entry> {
    keyring::Entry::new("com.maxenceboucquez.hover", "spotify")
}
#[cfg(not(windows))]
pub fn load() -> Result<(String, String)> {
    Ok(serde_json::from_str(&vault()?.get_password()?)?)
}
#[cfg(not(windows))]
pub fn forget() {
    if let Ok(v) = vault() {
        let _ = v.delete_credential();
    }
}
#[cfg(not(windows))]
pub fn open(url: &str) -> Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let mut child = std::process::Command::new(program).arg(url).spawn()?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}
