#![cfg_attr(windows, windows_subsystem = "windows")]
mod auth;
mod glass;
mod search;
mod soloist;
#[cfg(windows)]
mod tray;
mod virtual_queue;
use serde_json::Value;
use slint::{Color, ComponentHandle, Image, PhysicalPosition, Rgb8Pixel, SharedPixelBuffer};
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::{Duration, Instant},
};
use virtual_queue::VirtualQueue;
#[cfg(windows)]
use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::*};
slint::slint! { export { Player } from "src/player.slint"; }

#[cfg(windows)]
fn destination(ui: &Player, top: bool) -> PhysicalPosition {
    let mut r = RECT::default();
    if unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0) } == 0 {
        return ui.window().position();
    }
    let s = ui.window().scale_factor();
    PhysicalPosition::new(
        r.right - (578. * s) as i32,
        if top {
            r.top + (18. * s) as i32
        } else {
            r.bottom - (396. * s) as i32
        },
    )
}
#[cfg(windows)]
fn dock(ui: &Player, top: bool) {
    ui.window().set_position(destination(ui, top));
}

fn album_link(item: &Value) -> String {
    let id = item["album"]["id"].as_str().unwrap_or_default();
    if id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        format!("https://open.spotify.com/album/{id}")
    } else {
        item["external_urls"]["spotify"]
            .as_str()
            .unwrap_or_default()
            .into()
    }
}
fn open_album(link: &str) {
    #[cfg(windows)]
    if let Some(target) = match link {
        "https://open.spotify.com/" => Some("spotify:".to_string()),
        _ => link
            .strip_prefix("https://open.spotify.com/album/")
            .filter(|id| valid_id(id))
            .map(|id| format!("spotify:album:{id}")),
    } {
        use windows_sys::Win32::UI::Shell::ShellExecuteW;
        let uri: Vec<u16> = target.encode_utf16().chain([0]).collect();
        let null = std::ptr::null();
        if unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                null,
                uri.as_ptr(),
                null,
                null,
                SW_SHOWNORMAL,
            )
        } as isize
            > 32
        {
            return;
        }
    }
    if link.starts_with("https://open.spotify.com/") {
        let _ = auth::open(link);
    }
}
fn update(ui: &slint::Weak<Player>, f: impl FnOnce(Player) + Send + 'static) {
    let _ = ui.upgrade_in_event_loop(f);
}
fn status(ui: &slint::Weak<Player>, msg: &'static str) {
    update(ui, move |p| p.set_status(msg.into()))
}
fn paint_checked(ui: &slint::Weak<Player>, pic: image::RgbImage, addr: String) {
    let haze = glass::haze(&pic);
    let volume_glass = glass::lens(&pic, 178, 40, 20.);
    let lens = glass::lens(&pic, 232, 56, 28.);
    let sheet = glass::lens(&pic, 152, 189, 10.);
    let pill = glass::lens(&pic, 248, 68, 21.);
    let avg = image::imageops::resize(&pic, 1, 1, image::imageops::FilterType::Triangle);
    let [r, g, b] = avg.get_pixel(0, 0).0.map(|x| x / 3 + 13);
    update(ui, move |p| {
        if !addr.is_empty() && p.get_art_url().as_str() != addr {
            return;
        }
        p.set_haze(Image::from_rgba8(
            SharedPixelBuffer::<slint::Rgba8Pixel>::clone_from_slice(haze.as_raw(), 124, 106),
        ));
        p.set_lens(glass::image(&lens));
        p.set_volume_glass(glass::image(&volume_glass));
        p.set_sheet(glass::image(&sheet));
        p.set_pill(glass::image(&pill));
        p.set_tone(Color::from_rgb_u8(r, g, b));
        p.set_cover(Image::from_rgb8(
            SharedPixelBuffer::<Rgb8Pixel>::clone_from_slice(
                pic.as_raw(),
                pic.width(),
                pic.height(),
            ),
        ));
    });
}
fn demo(index: usize) -> image::RgbImage {
    image::RgbImage::from_fn(496, 496, |i, j| {
        let (x, y) = (i as f32 / 496., j as f32 / 496.);
        let wave = y + 0.07 * (x * 6. + y * 4.).sin() + 0.03 * (x * 12. - y * 8.).cos();
        let grain = ((i * 71 + j * 53 + i * j * 17) % 19) as f32;
        let glow = ((x - 0.64).hypot(y - 0.32) * 2.).min(1.);
        let c = if glow < 0.205 {
            [255., 239., 193.]
        } else if wave < 0.48 {
            [243. - 160. * glow, 146. - 90. * glow, 86. + 46. * glow]
        } else {
            let t = (1. - wave).max(0.) * ((wave * 36.).sin() * 0.32 + 0.68);
            [25. + 210. * t, 15. + 113. * t, 47. + 135. * t]
        };
        let mut rgb = c.map(|v| (v + grain - 9.) as u8);
        rgb.rotate_left(index);
        image::Rgb(rgb)
    })
}
fn preview(ui: slint::Weak<Player>, rx: Receiver<String>) {
    let mut i = 0;
    let mut on = true;
    let mut virtuals = VirtualQueue::default();
    let mut extras = Vec::new();
    let mut likes = [false, true, false];
    let mut seconds = 62;
    let mut shuffled = false;
    let mut mode = String::from("off");
    let next = |i: usize, shuffle: bool| {
        if shuffle {
            (i + 1 + (getrandom::u32().unwrap_or(0) % 2) as usize) % 3
        } else {
            (i + 1) % 3
        }
    };
    update(&ui, |p| {
        p.set_volume(50);
        p.set_duration(220000.);
    });
    loop {
        paint_checked(&ui, demo(i), String::new());
        update(&ui, move |p| {
            p.set_setup(false);
            p.set_status("".into());
            p.set_track(i.to_string().into());
            p.set_favorite(likes[i] as i32);
            p.set_song(demo_name(i).into());
            p.set_artist("Hover · Démo".into());
            p.set_playing(on);
            p.set_progress(seconds as f32 / 220.);
        });
        loop {
            match rx.recv_timeout(Duration::from_secs(1)) {
                Ok(a) if a.starts_with("search:") => {
                    let (kind, q) = a[7..].split_once(':').unwrap();
                    if kind == "items" {
                        let more = q.ends_with(":0");
                        let rows = (0..12)
                            .map(|k| Song {
                                position: k,
                                title: demo_name(k % 3).into(),
                                artist: "Hover · Démo".into(),
                                uri: (k % 3).to_string(),
                                key: format!("demo:{}", k % 3),
                            })
                            .collect();
                        update(&ui, move |p| {
                            p.set_has_next(more);
                            p.set_library_total(24);
                        });
                        show_rows(&ui, rows, "", Some(a[7..].into()));
                        continue;
                    }
                    let rows = (0..3)
                        .filter(|n| {
                            matches!(kind, "library" | "album" | "playlist")
                                || (kind == "liked" && likes[*n])
                                || demo_name(*n)
                                    .to_lowercase()
                                    .contains(&q.trim().to_lowercase())
                                || "hover".contains(&q.to_lowercase())
                        })
                        .map(|n| Song {
                            position: n,
                            title: demo_name(n).into(),
                            artist: "Hover · Démo".into(),
                            uri: n.to_string(),
                            key: format!("demo:{n}"),
                        })
                        .collect();
                    show_rows(&ui, rows, "", Some(a[7..].into()));
                    continue;
                }
                Ok(a) if a.starts_with("listen:") => {
                    i = a[7..]
                        .rsplit('|')
                        .next()
                        .unwrap_or_default()
                        .parse()
                        .unwrap_or(0);
                    seconds = 0;
                    on = true;
                    virtuals.reset();
                    virtuals.publish(&ui);
                    search::finish(&ui, true, "");
                }
                Ok(a) if a.starts_with("enqueue:") => {
                    extras.insert(0, a[8..].parse::<usize>().unwrap_or(0));
                    search::finish(&ui, false, "");
                    continue;
                }
                Ok(a) if a.starts_with("edit:") => {
                    virtuals.edit(&a[5..], &i.to_string());
                    continue;
                }
                Ok(a) if virtuals.active && (a == "next" || a.starts_with("pick:")) => {
                    let index = virtuals.index(&a).unwrap_or_default();
                    if let Some((_, uri)) = virtuals.rows.get(index) {
                        i = uri.parse().unwrap();
                        on = true;
                        seconds = 0;
                    } else {
                        on = false;
                    }
                    virtuals.consume(index);
                    virtuals.publish(&ui);
                }
                Ok(a) if a.starts_with("pick:") => {
                    if let Some((index, _)) = selection(&a) {
                        i = (i + index + 1) % 3;
                        on = true;
                        seconds = 0;
                    }
                }
                Ok(a) if a == "queue" => {
                    let rows = extras
                        .iter()
                        .copied()
                        .chain((1..=12).map(|k| (i + k) % 3))
                        .map(|n| Song {
                            position: n,
                            title: demo_name(n).into(),
                            artist: "Hover · Démo".into(),
                            uri: n.to_string(),
                            key: format!("demo:{n}"),
                        })
                        .collect();
                    show_queue(&ui, rows, "");
                    continue;
                }
                Ok(a) if a.starts_with("like:") || a.starts_with("unlike:") => {
                    likes[i] = a.starts_with("like:");
                    update(&ui, move |p| p.set_favorite(likes[i] as i32));
                    continue;
                }
                Ok(a) if a.starts_with("seek?position_ms=") => {
                    seconds = a
                        .trim_start_matches("seek?position_ms=")
                        .parse::<i32>()
                        .unwrap_or(0)
                        / 1000;
                    continue;
                }
                Ok(a) if a.starts_with("shuffle?state=") => {
                    shuffled = a.ends_with("true");
                    continue;
                }
                Ok(a) if a.starts_with("repeat?state=") => {
                    mode = a.trim_start_matches("repeat?state=").into();
                    continue;
                }
                Ok(a) => match a.as_str() {
                    "previous" => {
                        if virtuals.active {
                            virtuals.reset();
                            virtuals.publish(&ui);
                        }
                        i = (i + 2) % 3;
                        seconds = 0
                    }
                    "next" => {
                        i = if extras.is_empty() {
                            next(i, shuffled)
                        } else {
                            extras.remove(0)
                        };
                        seconds = 0
                    }
                    "play" => on = true,
                    "pause" => on = false,
                    _ => continue,
                },
                Err(RecvTimeoutError::Disconnected) => return,
                Err(_) => {
                    if on {
                        seconds += 1;
                        if seconds >= 220 {
                            if mode != "track" {
                                if virtuals.active {
                                    if let Some((_, uri)) = virtuals.rows.first() {
                                        i = uri.parse().unwrap()
                                    } else {
                                        on = false;
                                    }
                                    virtuals.consume(0);
                                    virtuals.publish(&ui);
                                } else if !extras.is_empty() {
                                    i = extras.remove(0);
                                } else if i == 2 && !shuffled && mode == "off" {
                                    on = false;
                                } else {
                                    i = next(i, shuffled);
                                }
                            }
                            seconds = 0;
                            break;
                        }
                        update(&ui, move |p| p.set_progress(seconds as f32 / 220.));
                    }
                    continue;
                }
            }
            break;
        }
    }
}
const API: &str = "https://api.spotify.com/v1/me/player";
fn worker(ui: slint::Weak<Player>, rx: Receiver<String>) {
    let http: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .http_status_as_error(false)
        .build()
        .into();
    let mut saved = auth::load().ok();
    'login: loop {
        let (id, mut refresh) = match saved.take() {
            Some(pair) => pair,
            None => loop {
                let Ok(a) = rx.recv() else { return };
                if let Some(id) = a.strip_prefix("login:") {
                    break (id.to_string(), String::new());
                }
            },
        };
        let mut access = String::new();
        let mut action = String::new();
        let mut last = String::new();
        let mut link = String::new();
        let mut current = String::new();
        let mut snapshot = Vec::new();
        let mut follow: Option<search::FollowUp> = None;
        let mut virtuals = VirtualQueue::default();
        let mut check = Instant::now();
        let mut next_allowed = Instant::now();
        let mut retried = false;
        loop {
            if access.is_empty() {
                match auth::token(&http, &id, &mut refresh) {
                    Ok(t) => {
                        access = t;
                        update(&ui, |p| {
                            p.set_setup(false);
                            p.set_busy(false);
                            p.set_status("Synchronisation…".into());
                        });
                    }
                    Err(_) => {
                        update(&ui, |p| {
                            p.set_setup(true);
                            p.set_busy(false);
                            p.set_song("".into());
                            p.set_status(
                                "Connexion impossible. Vérifie le Client ID et la redirection."
                                    .into(),
                            );
                        });
                        continue 'login;
                    }
                }
            }
            if action == "reload-access" {
                if let Ok((saved_id, new_refresh)) = auth::load()
                    && saved_id == id
                {
                    refresh = new_refresh;
                    access.clear();
                }
                action.clear();
                continue;
            }
            let bearer = format!("Bearer {access}");
            if search::handles(&action) {
                let result = if Instant::now() < next_allowed {
                    Err(search::Failure::Message("Patiente avant de réessayer"))
                } else {
                    search::execute(&http, &bearer, &action, &ui, &mut virtuals, &current)
                };
                let message = match result {
                    Err(search::Failure::NoDevice) => "Active Hover dans Spotify Connect",
                    Err(search::Failure::PrivateAccess) => {
                        update(&ui, |p| p.set_private_access_needed(true));
                        "Autorise l’accès aux playlists privées Spotify"
                    }
                    Err(search::Failure::Unauthorized) if !retried => {
                        retried = true;
                        access.clear();
                        continue;
                    }
                    Err(search::Failure::Unauthorized) => "Reconnecte ton compte",
                    Err(search::Failure::Wait(until)) => {
                        next_allowed = until;
                        "Patiente avant de réessayer"
                    }
                    Err(search::Failure::Message(m)) => m,
                    Ok(()) => {
                        if action.starts_with("search:library")
                            || action.starts_with("search:items:")
                        {
                            update(&ui, |p| p.set_private_access_needed(false));
                        }
                        if action.starts_with("listen:") {
                            follow = search::FollowUp::from_command(&action);
                        }
                        if action.starts_with("listen:") && virtuals.active {
                            virtuals.reset();
                            virtuals.publish(&ui);
                        }
                        ""
                    }
                };
                if let Some(q) = action.strip_prefix("search:") {
                    if !message.is_empty() {
                        show_rows(&ui, vec![], message, Some(q.into()));
                    }
                } else {
                    search::finish(&ui, action.starts_with("listen:"), message);
                }
                retried = false;
                action.clear();
                continue;
            }
            if let Some(edit) = action.strip_prefix("edit:") {
                if !virtuals.edit(edit, &current) {
                    virtuals.reset();
                    virtuals.publish(&ui);
                }
                action.clear();
            } else if virtuals.active && (action == "next" || action.starts_with("pick:")) {
                virtuals.request = virtuals.index(&action);
                action.clear();
            }
            let advance_queue = action == "queue:advance";
            if (action == "queue" || advance_queue) && virtuals.active {
                action.clear();
                update(&ui, |p| p.set_queue_message("".into()));
                continue;
            }
            if action == "queue" || advance_queue {
                if Instant::now() < next_allowed {
                    show_queue(&ui, vec![], "Patiente avant de réessayer");
                } else {
                    match http
                        .get(format!("{API}/queue"))
                        .header("Authorization", &bearer)
                        .call()
                    {
                        Ok(r) if r.status().as_u16() == 401 && !retried => {
                            retried = true;
                            access.clear();
                            continue;
                        }
                        Ok(mut r) if r.status().as_u16() == 200 => {
                            let body = r
                                .body_mut()
                                .read_to_vec()
                                .ok()
                                .and_then(|b| serde_json::from_slice::<Value>(&b).ok());
                            match body.as_ref().and_then(queue_items) {
                                Some(rows) => {
                                    snapshot = queue_order(body.as_ref().unwrap());
                                    if advance_queue {
                                        show_queue_advance(&ui, rows, "");
                                    } else {
                                        show_queue(&ui, rows, "");
                                    }
                                }
                                None => show_queue(&ui, vec![], "File indisponible"),
                            }
                        }
                        Ok(r) if r.status().as_u16() == 429 => {
                            next_allowed = retry_at(&r);
                            show_queue(&ui, vec![], "Patiente avant de réessayer");
                        }
                        Ok(r) if matches!(r.status().as_u16(), 204 | 404) => {
                            show_queue(&ui, vec![], "Aucune lecture active")
                        }
                        _ => show_queue(
                            &ui,
                            vec![],
                            "File indisponible. Rouvre le menu pour réessayer.",
                        ),
                    }
                }
                action.clear();
                continue;
            }
            let url = format!("{API}/{action}");
            let change = action
                .split_once(':')
                .filter(|(op, track)| matches!(*op, "like" | "unlike") && valid_id(track));
            let library_url = library_endpoint(&current, false);
            if let Some((op, track)) = change {
                if track != current || Instant::now() < next_allowed {
                    action.clear();
                    continue;
                }
                let result = if op == "like" {
                    http.put(&library_url)
                        .header("Authorization", &bearer)
                        .send_empty()
                } else {
                    http.delete(&library_url)
                        .header("Authorization", &bearer)
                        .call()
                };
                if result.as_ref().is_ok_and(|r| r.status().as_u16() == 401) && !retried {
                    retried = true;
                    access.clear();
                    continue;
                }
                let success = result.as_ref().is_ok_and(|r| r.status().is_success());
                let liked = op == "like";
                let target = current.clone();
                update(&ui, move |p| {
                    if p.get_track().as_str() == target {
                        if success {
                            p.set_favorite(liked as i32);
                        } else {
                            p.set_favorite((!liked) as i32);
                            p.set_status("Modification refusée".into());
                        }
                    }
                });
                check = Instant::now() + Duration::from_secs(if success { 10 } else { 0 });
                if let Ok(r) = result
                    && r.status().as_u16() == 429
                {
                    next_allowed = retry_at(&r);
                }
                action.clear();
                if !success {
                    thread::sleep(Duration::from_millis(900));
                }
                continue;
            }
            if action.starts_with("pick:") {
                let result = advance(&http, &bearer, &snapshot, &action, &ui);
                action.clear();
                match result {
                    Ok(()) => {}
                    Err((message, wait)) => {
                        status(&ui, message);
                        thread::sleep(wait);
                    }
                }
                continue;
            }
            let result = match action.as_str() {
                a if a.starts_with("seek?position_ms=")
                    || a.starts_with("volume?volume_percent=") =>
                {
                    http.put(&url).header("Authorization", &bearer).send_empty()
                }
                "repeat?state=off"
                | "repeat?state=context"
                | "repeat?state=track"
                | "shuffle?state=true"
                | "shuffle?state=false"
                | "play"
                | "pause" => http.put(&url).header("Authorization", &bearer).send_empty(),
                "next" | "previous" => http
                    .post(&url)
                    .header("Authorization", &bearer)
                    .send_empty(),
                _ => http.get(API).header("Authorization", &bearer).call(),
            };
            let mut delay = 5_000;
            match result {
                Ok(mut response) => match response.status().as_u16() {
                    401 if !retried => {
                        retried = true;
                        access.clear();
                        continue;
                    }
                    401 => {
                        auth::forget();
                        update(&ui, |p| {
                            p.set_setup(true);
                            p.set_song("".into());
                            p.set_status("Reconnecte ton compte".into());
                        });
                        continue 'login;
                    }
                    429 => {
                        delay = response
                            .headers()
                            .get("retry-after")
                            .and_then(|v| v.to_str().ok()?.parse::<u64>().ok())
                            .unwrap_or(30)
                            .clamp(1, 3600)
                            * 1000;
                        status(&ui, "Limite Spotify · en attente");
                        thread::sleep(Duration::from_millis(delay));
                        while rx.try_recv().is_ok() {}
                        action.clear();
                        continue;
                    }

                    403 => {
                        let body: Value = response
                            .body_mut()
                            .read_to_vec()
                            .ok()
                            .and_then(|b| serde_json::from_slice(&b).ok())
                            .unwrap_or_default();
                        if body["error"]["reason"] == "PREMIUM_REQUIRED" {
                            status(&ui, "Spotify Premium requis");
                        } else if action.is_empty() {
                            status(&ui, "Lecture inaccessible · nouvel essai");
                        } else {
                            // A command can race a change of state. Read back without replaying it.
                            delay = 400;
                        }
                    }
                    404 => status(&ui, "Lance un titre dans Spotify"),
                    200..=299 if !action.is_empty() => {
                        delay = 350;
                    }
                    204 => {
                        if virtuals.active {
                            virtuals.reset();
                            virtuals.publish(&ui);
                        }
                        last.clear();
                        current.clear();
                        link.clear();
                        update(&ui, |p| p.set_track("".into()));
                        update(&ui, |p| {
                            p.set_song("".into());

                            p.set_playing(false);
                            p.set_shuffled(false);
                            p.set_looping("off".into());
                            p.set_progress(0.);
                            p.set_duration(0.);
                            p.set_volume(-1);
                            p.set_status("Lance un titre dans Spotify".into());
                        });
                    }
                    200 => {
                        retried = false;
                        let data: Value = response
                            .body_mut()
                            .read_to_vec()
                            .ok()
                            .and_then(|b| serde_json::from_slice(&b).ok())
                            .unwrap_or_default();
                        let item = &data["item"];
                        let title = item["name"]
                            .as_str()
                            .unwrap_or("Titre indisponible")
                            .to_owned();
                        let artist = item["artists"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|a| a["name"].as_str())
                            .collect::<Vec<_>>()
                            .join(", ");
                        link = album_link(item);
                        let shuffle = data["shuffle_state"].as_bool().unwrap_or(false);
                        let mode = match data["repeat_state"].as_str() {
                            Some("track") => "track",
                            Some("context") => "context",
                            _ => "off",
                        };
                        let on = data["is_playing"].as_bool().unwrap_or(false);
                        let duration = item["duration_ms"].as_f64().unwrap_or(1.).max(1.);
                        let pos = data["progress_ms"].as_f64().unwrap_or_default();
                        delay = if on {
                            ((duration - pos) as u64 + 250).clamp(800, 3000)
                        } else {
                            6000
                        };
                        let art = item["album"]["images"][0]["url"]
                            .as_str()
                            .unwrap_or_default();
                        let item_missing = data["actions"]["disallows"]["seeking"] == true
                            || item["duration_ms"].as_u64().is_none();
                        let volume = if data["device"]["supports_volume"] == false
                            || data["device"]["is_restricted"] == true
                        {
                            -1
                        } else {
                            data["device"]["volume_percent"]
                                .as_i64()
                                .unwrap_or(-1)
                                .clamp(-1, 100) as i32
                        };
                        let track = item["id"]
                            .as_str()
                            .filter(|v| {
                                valid_id(v) && item["type"] == "track" && item["is_local"] != true
                            })
                            .unwrap_or_default()
                            .to_owned();
                        if let Some(plan) = follow.take() {
                            if plan.deadline > Instant::now() && !virtuals.active {
                                if !plan.matches(&track) || !on {
                                    follow = Some(plan);
                                    delay = 550;
                                } else {
                                    match plan.check(&http, &bearer) {
                                        Ok(rows) if !rows.is_empty() => {
                                            virtuals.install_fallback(plan.context, &track, &rows);
                                            update(&ui, |p| p.set_edited(true));
                                            show_queue(&ui, rows, "");
                                        }
                                        Err(search::Failure::Wait(until)) => next_allowed = until,
                                        Err(_) => {
                                            follow = Some(plan);
                                            delay = 1500;
                                        }
                                        _ => {}
                                    }
                                }
                            }
                        }
                        if virtuals.observe(&data, &track) {
                            virtuals.publish(&ui);
                        }
                        if virtuals.active {
                            delay = if on { 1800 } else { 3000 };
                            let due = virtuals.due(&data);
                            if let Some(ms) = due {
                                delay = delay.min(ms.max(80));
                            }
                            if let Some(index) = virtuals
                                .request
                                .take()
                                .or_else(|| (due == Some(0)).then_some(0))
                            {
                                let next_plan = virtuals.follow_up(index);
                                match virtuals.send(&http, &bearer, index) {
                                    Ok(()) => {
                                        if next_plan.is_some() {
                                            follow = next_plan;
                                            virtuals.reset();
                                        }
                                        virtuals.publish(&ui);
                                        thread::sleep(Duration::from_millis(330));
                                    }
                                    Err((_, wait)) => {
                                        virtuals.reset();
                                        virtuals.publish(&ui);
                                        status(&ui, "File virtuelle interrompue");
                                        thread::sleep(wait);
                                    }
                                }
                                action.clear();
                                continue;
                            }
                        }
                        if track != current {
                            current = track.clone();
                            check = Instant::now();
                        }
                        let changed = art != last;
                        update(&ui, move |p| {
                            if changed {
                                p.set_cover(Image::default())
                            }
                            if p.get_track().as_str() != track {
                                p.set_track(track.into());
                                p.set_favorite(-1);
                            }
                            p.set_song(title.into());
                            p.set_artist(artist.into());
                            p.set_status("".into());
                            p.set_playing(on);
                            p.set_shuffled(shuffle);
                            p.set_looping(mode.into());
                            p.set_progress((pos / duration).clamp(0., 1.) as f32);
                            if !p.get_meter() {
                                p.set_volume(volume);
                            }
                            p.set_duration(if item_missing { 0. } else { duration as f32 });
                        });
                        if !current.is_empty() && Instant::now() >= check.max(next_allowed) {
                            let result = http
                                .get(library_endpoint(&current, true))
                                .header("Authorization", &bearer)
                                .call();
                            let mut value = None;
                            if let Ok(mut r) = result {
                                if r.status().as_u16() == 429 {
                                    next_allowed = retry_at(&r);
                                }
                                if r.status().is_success() {
                                    value = r
                                        .body_mut()
                                        .read_to_vec()
                                        .ok()
                                        .and_then(|b| serde_json::from_slice::<[bool; 1]>(&b).ok())
                                        .map(|v| v[0]);
                                }
                            }
                            check = Instant::now()
                                + Duration::from_secs(if value.is_some() { 30 } else { 10 });
                            let target = current.clone();
                            update(&ui, move |p| {
                                if p.get_track().as_str() == target {
                                    if let Some(liked) = value {
                                        p.set_favorite(liked as i32);
                                    } else {
                                        p.set_status("Favoris indisponibles".into());
                                    }
                                }
                            });
                        }
                        if changed {
                            last.clear();
                            if art.starts_with("https://i.scdn.co/") {
                                let addr = art.to_owned();
                                last = addr.clone();
                                let weak = ui.clone();
                                let agent = http.clone();
                                update(&ui, move |p| p.set_art_url(addr.into()));
                                let addr = art.to_owned();
                                thread::spawn(move || {
                                    if let Ok(mut r) = agent.get(&addr).call()
                                        && let Ok(bytes) = r.body_mut().read_to_vec()
                                        && let Ok(pic) = image::load_from_memory(&bytes)
                                    {
                                        paint_checked(&weak, pic.to_rgb8(), addr);
                                    }
                                });
                            }
                        }
                    }
                    _ => status(&ui, "Erreur Spotify · nouvel essai"),
                },
                Err(_) => status(&ui, "Hors ligne · nouvel essai"),
            }
            action.clear();
            let start = Instant::now();
            while let Some(left) = Duration::from_millis(delay).checked_sub(start.elapsed()) {
                match rx.recv_timeout(left) {
                    Ok(a) if a == "open" => {
                        let target = link.clone();
                        thread::spawn(move || open_album(&target));
                    }
                    Ok(a) => {
                        action = a;
                        break;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(_) => break,
                }
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let demo = std::env::args().any(|a| a == "--demo");
    #[cfg(windows)]
    if !demo {
        auth::migrate_session();
    }
    if std::env::args().any(|a| a == "--logout") {
        auth::forget();
        return Ok(());
    }
    #[cfg(windows)]
    if !demo && !tray::claim_instance()? {
        return Ok(());
    }
    let ui = Player::new()?;
    ui.set_status("Colle le Client ID de ton application Spotify".into());
    if !demo && let Ok((id, _)) = auth::load() {
        ui.set_client(id.into());
        ui.set_busy(true);
        ui.set_status("Reconnexion…".into());
    }
    #[cfg(windows)]
    if !demo
        && !ui.get_busy()
        && let Some(id) = auth::legacy_id()
    {
        ui.set_client(id.into());
        ui.set_status("Reconnecte Spotify pour activer les titres likés.".into());
    }
    let (tx, rx) = channel::<String>();
    let weak = ui.as_weak();
    thread::spawn(move || {
        if demo {
            preview(weak, rx)
        } else {
            worker(weak, rx)
        }
    });
    let weak = ui.as_weak();
    let login = tx.clone();
    ui.on_login(move |s| {
        let p = weak.unwrap();
        let id = s.trim();
        if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            p.set_status("Client ID attendu · 32 caractères".into());
            return;
        }
        if p.get_busy() {
            return;
        }
        p.set_busy(true);
        p.set_status("Valide dans ton navigateur".into());
        let _ = login.send(format!("login:{id}"));
    });
    let weak = ui.as_weak();

    let seek_tx = tx.clone();
    let player = ui.as_weak();
    ui.on_seek(move |fraction| {
        let p = player.unwrap();
        let duration = p.get_duration() as u64;
        if duration == 0 {
            return;
        }
        let ms = ((fraction.clamp(0., 1.) * duration as f32).round() as u64).min(duration - 1);
        p.set_progress(ms as f32 / duration as f32);
        let _ = seek_tx.send(format!("seek?position_ms={ms}"));
    });
    let player = ui.as_weak();
    let volume_tx = tx.clone();
    let send = slint::Timer::default();
    let last_volume = std::rc::Rc::new(std::cell::Cell::new(None::<Instant>));
    let hide = slint::Timer::default();
    ui.on_wheel(move |delta| {
        let p = player.unwrap();
        let weak = p.as_weak();
        p.set_meter(true);
        hide.start(
            slint::TimerMode::SingleShot,
            Duration::from_millis(1050),
            move || weak.unwrap().set_meter(false),
        );
        let current = p.get_volume();
        if current < 0 || delta == 0. {
            return;
        }
        let target = (current + if delta > 0. { 4 } else { -4 }).clamp(0, 100);
        if current == target {
            return;
        }
        p.set_volume(target);
        if !demo {
            // Send the first tick immediately. Keep one fixed deadline for the
            // newest value so continuous scrolling never postpones playback updates.
            let interval = Duration::from_millis(150);
            let wait = last_volume
                .get()
                .map_or(Duration::ZERO, |t| interval.saturating_sub(t.elapsed()));
            if wait.is_zero() {
                send.stop();
                last_volume.set(Some(Instant::now()));
                let _ = volume_tx.send(format!("volume?volume_percent={target}"));
            } else if !send.running() {
                let tx = volume_tx.clone();
                let last = last_volume.clone();
                let track = p.get_track();
                let weak = p.as_weak();
                send.start(slint::TimerMode::SingleShot, wait, move || {
                    if let Some(p) = weak.upgrade()
                        && p.get_track() == track
                        && p.get_volume() >= 0
                    {
                        last.set(Some(Instant::now()));
                        let _ = tx.send(format!("volume?volume_percent={}", p.get_volume()));
                    }
                });
            }
        }
    });
    let list = ui.as_weak();
    let edit_tx = tx.clone();
    ui.on_rearrange(move |from, to| {
        use slint::Model;
        let p = list.unwrap();
        let mut rows: Vec<_> = p.get_entries().iter().collect();
        if from == to {
            return;
        }
        if p.get_track().is_empty() || rows.iter().any(|r| r.uri.is_empty()) {
            p.set_status("Titres Spotify uniquement".into());
            return;
        }
        if from < 0 || from as usize >= rows.len() || to >= rows.len() as i32 {
            return;
        }
        let row = rows.remove(from as usize);
        if to >= 0 {
            rows.insert(to as usize, row);
        }
        let _ = edit_tx.send(virtual_queue::edit_command(&p, &rows));
        p.set_edited(true);
        p.set_entries(slint::ModelRc::new(slint::VecModel::from(rows)));
    });
    let debounce = slint::Timer::default();
    let queue_refresh = slint::Timer::default();
    ui.on_action(move |a| {
        let p = weak.unwrap();
        match a.as_str() {
            "quit" => {
                let _ = slint::quit_event_loop();
            }
            "queue" => {
                p.set_queue_message("Chargement…".into());
                let _ = tx.send("queue".into());
            }
            "dock" => {
                p.set_queue_open(false);
                p.set_moving(true);
            }
            "permissions" if !demo && !p.get_authorizing() => {
                p.set_authorizing(true);
                let weak = p.as_weak();
                let sender = tx.clone();
                thread::spawn(move || {
                    let ok = auth::load().ok().is_some_and(|(id, _)| {
                        let http: ureq::Agent = ureq::Agent::config_builder()
                            .timeout_global(Some(Duration::from_secs(12)))
                            .build()
                            .into();
                        auth::token(&http, &id, &mut String::new()).is_ok()
                    });
                    if ok {
                        let _ = sender.send("reload-access".into());
                    }
                    update(&weak, move |p| {
                        p.set_authorizing(false);
                        if p.get_category() == 3 {
                            if ok {
                                p.set_private_access_needed(false);
                                p.invoke_action("library".into());
                            } else {
                                p.set_feedback("Autorisation non obtenue".into());
                            }
                        }
                    });
                });
            }
            "filter" => {
                search::filter(&p);
            }
            a if a.starts_with("shuffle?state=") => {
                let _ = tx.send(a.to_string());
                if p.get_queue_open() && !p.get_searching() && !p.get_edited() {
                    let sender = tx.clone();
                    queue_refresh.start(
                        slint::TimerMode::SingleShot,
                        Duration::from_millis(500),
                        move || {
                            let _ = sender.send("queue".into());
                        },
                    );
                }
            }
            "more" => {
                let _ = tx.send(format!("search:{}", search::request_key(&p)));
            }
            "library" => {
                debounce.stop();
                p.set_matches(Default::default());
                p.set_page(0);
                p.set_fetching(true);
                p.set_retry_more(false);
                p.set_has_next(false);
                p.set_results(Default::default());
                p.set_selected(0);
                p.set_result_scroll(0.);
                p.set_feedback("".into());
                p.set_result_message("Chargement…".into());
                let _ = tx.send(format!("search:{}", search::request_key(&p)));
            }
            a if a.starts_with("search:") => {
                debounce.stop();
                p.set_results(Default::default());
                p.set_selected(0);
                p.set_result_scroll(0.);
                p.set_feedback("".into());
                p.set_result_message("Recherche…".into());
                if !a[7..].trim().is_empty() {
                    let send = tx.clone();
                    let command =
                        format!("search:{}:{}", search::category(p.get_category()), &a[7..]);
                    debounce.start(
                        slint::TimerMode::SingleShot,
                        Duration::from_millis(300),
                        move || {
                            let _ = send.send(command.clone());
                        },
                    );
                } else {
                    p.set_result_message("Saisis une recherche".into());
                }
            }
            a if a.starts_with("enqueue:") && p.get_edited() => {
                use slint::Model;
                let mut rows: Vec<_> = p.get_entries().iter().collect();
                if let Some(mut item) = p.get_results().iter().find(|r| r.uri.as_str() == &a[8..]) {
                    item.original = rows.iter().map(|r| r.original).max().unwrap_or(-1) + 1;
                    rows.insert(0, item);
                    let _ = tx.send(virtual_queue::edit_command(&p, &rows));
                    p.set_entries(slint::ModelRc::new(slint::VecModel::from(rows)));
                    p.set_scroll_y(0.);
                    p.set_queue_message("".into());
                    p.set_feedback("En lecture juste après".into());
                }
                p.set_submitting(false);
            }
            a if a.starts_with("enqueue:") && !demo => {
                use slint::Model;
                if let Some(item) = p.get_results().iter().find(|r| r.uri.as_str() == &a[8..]) {
                    let data = serde_json::json!([
                        item.uri.as_str(),
                        item.title.as_str(),
                        item.artist.as_str(),
                        item.key.as_str()
                    ]);
                    let _ = tx.send(format!("enqueue:{data}"));
                } else {
                    p.set_submitting(false);
                }
            }
            "dashboard" => {
                let _ = auth::open("https://developer.spotify.com/dashboard");
            }
            _ => {
                let _ = tx.send(a.to_string());
            }
        }
    });
    let weak = ui.as_weak();
    ui.on_move_by(move |x, y| {
        let p = weak.unwrap();
        let w = p.window();
        let pos = w.position();
        let s = w.scale_factor();
        w.set_position(PhysicalPosition::new(
            pos.x + (x * s).round() as i32,
            pos.y + (y * s).round() as i32,
        ));
    });
    let timer = slint::Timer::default();
    let weak = ui.as_weak();
    if !demo {
        timer.start(
            slint::TimerMode::Repeated,
            Duration::from_millis(250),
            move || {
                let p = weak.unwrap();
                if p.get_playing() && p.get_duration() > 0. {
                    p.set_progress((p.get_progress() + 250. / p.get_duration()).min(1.));
                }
            },
        );
    }
    let smoke = std::env::args().any(|a| a == "--smoke-test") && demo;
    if smoke {
        let weak = ui.as_weak();
        for ms in [4100, 4900, 5000, 5170, 5270, 5450, 5550, 5720, 6840] {
            // Let the queue finish its 260 ms entrance before drag testing.
            let delay = if ms >= 5000 { ms + 350 } else { ms };
            let test = weak.clone();
            slint::Timer::single_shot(Duration::from_millis(delay), move || {
                use slint::Model;
                use slint::platform::{PointerEventButton, WindowEvent};
                let p = test.unwrap();
                if (5000..=5720).contains(&ms) {
                    if ms == 5270 || ms == 5550 {
                        assert!(p.get_settling());
                        return;
                    }
                    if ms != 5720 {
                        assert_eq!(p.get_entries().row_count(), 12);
                        let button = PointerEventButton::Left;
                        let position = slint::LogicalPosition::new(95., 72.);
                        let end = slint::LogicalPosition::new(148., 190.);
                        let cross = slint::LogicalPosition::new(271., 88.);
                        if ms == 5000 {
                            for event in [
                                WindowEvent::PointerMoved { position },
                                WindowEvent::PointerPressed { position, button },
                                WindowEvent::PointerMoved { position: end },
                            ] {
                                p.window().dispatch_event(event);
                            }
                            assert_eq!(p.get_origin(), 0);
                            return;
                        }
                        if ms == 5170 {
                            assert_eq!(p.get_origin(), 0);
                            p.window().dispatch_event(WindowEvent::PointerReleased {
                                position: end,
                                button,
                            });
                            return;
                        }
                        assert!(!p.get_settling());
                        assert_eq!(p.get_entries().row_data(2).unwrap().original, 0);
                        for event in [
                            WindowEvent::PointerMoved { position: cross },
                            WindowEvent::PointerPressed {
                                position: cross,
                                button,
                            },
                            WindowEvent::PointerReleased {
                                position: cross,
                                button,
                            },
                        ] {
                            p.window().dispatch_event(event);
                        }
                        return;
                    }
                    assert!(!p.get_settling());
                    assert_eq!(p.get_entries().row_count(), 11);
                    assert!(p.get_edited());
                    let position = slint::LogicalPosition::new(120., 140.);
                    p.window()
                        .dispatch_event(WindowEvent::PointerMoved { position });
                    p.window().dispatch_event(WindowEvent::PointerScrolled {
                        position,
                        delta_x: 0.,
                        delta_y: -95.,
                    });
                    assert_eq!(p.get_volume(), 54);
                    return;
                }
                let position = slint::LogicalPosition::new(491., 270.);
                let button = PointerEventButton::Left;
                for e in [
                    WindowEvent::PointerMoved { position },
                    WindowEvent::PointerPressed { position, button },
                    WindowEvent::PointerReleased { position, button },
                ] {
                    p.window().dispatch_event(e);
                }
                assert_eq!(p.get_queue_open(), ms != 6840);
            });
        }
        let animation = weak.clone();
        slint::Timer::single_shot(Duration::from_millis(4230), move || {
            let slide = animation.unwrap().get_slide();
            assert!(slide > 0. && slide < 1.);
        });
        let controls = weak.clone();
        slint::Timer::single_shot(Duration::from_millis(3100), move || {
            use slint::platform::{PointerEventButton, WindowEvent};
            let p = controls.unwrap();
            let button = PointerEventButton::Left;
            let position = slint::LogicalPosition::new(382., 309.);
            let end = slint::LogicalPosition::new(490., 309.);
            for e in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerReleased { position, button },
            ] {
                p.window().dispatch_event(e);
            }
            assert!((p.get_progress() - 0.25).abs() < 0.01);
            for event in [
                WindowEvent::PointerMoved { position },
                WindowEvent::PointerPressed { position, button },
                WindowEvent::PointerMoved { position: end },
                WindowEvent::PointerReleased {
                    position: end,
                    button,
                },
                WindowEvent::PointerScrolled {
                    position: end,
                    delta_x: 0.,
                    delta_y: 60.,
                },
            ] {
                p.window().dispatch_event(event);
            }
            assert_eq!(p.get_volume(), 54);
            assert!((p.get_progress() - 0.75).abs() < 0.01);
        });
        for (ms, expected) in [(2680, 0), (3690, 1)] {
            let test = weak.clone();
            slint::Timer::single_shot(Duration::from_millis(ms), move || {
                use slint::platform::{PointerEventButton, WindowEvent};
                let p = test.unwrap();
                assert_eq!(p.get_favorite(), expected);
                let position = slint::LogicalPosition::new(529., 270.);
                let button = PointerEventButton::Left;
                for e in [
                    WindowEvent::PointerMoved { position },
                    WindowEvent::PointerPressed { position, button },
                    WindowEvent::PointerReleased { position, button },
                ] {
                    p.window().dispatch_event(e);
                }
            });
        }
        for (ms, x, shuffle, mode) in [
            (2580, 37., true, "off"),
            (2700, 211., true, "context"),
            (2850, 211., true, "track"),
            (3550, 211., true, "off"),
            (3650, 37., false, "off"),
        ] {
            let test = weak.clone();
            slint::Timer::single_shot(Duration::from_millis(ms), move || {
                use slint::platform::{PointerEventButton, WindowEvent};
                let p = test.unwrap();
                let position = slint::LogicalPosition::new(x + 312., 344.);
                let button = PointerEventButton::Left;
                for e in [
                    WindowEvent::PointerMoved { position },
                    WindowEvent::PointerPressed { position, button },
                    WindowEvent::PointerReleased { position, button },
                ] {
                    p.window().dispatch_event(e);
                }
                assert_eq!(p.get_shuffled(), shuffle);
                assert_eq!(p.get_looping().as_str(), mode);
            });
        }
        let compact = weak.clone();
        slint::Timer::single_shot(Duration::from_millis(1300), move || {
            assert_eq!(compact.unwrap().get_reveal(), 0.)
        });
        for (i, x) in [124., 169., 79., 124., 0.].into_iter().enumerate() {
            let weak = weak.clone();
            slint::Timer::single_shot(
                Duration::from_millis(4000 + i as u64 * 600 + if i >= 2 { 1100 } else { 0 }),
                move || {
                    use slint::platform::{PointerEventButton, WindowEvent};
                    let p = weak.unwrap();
                    assert_eq!(
                        p.get_song().as_str(),
                        [
                            "Afterglow",
                            "Afterglow",
                            "Low Tide",
                            "Afterglow",
                            "Afterglow"
                        ][i]
                    );
                    assert_eq!(p.get_favorite(), (i == 2) as i32);
                    assert_eq!(p.get_playing(), i == 0 || i == 2 || i == 3);
                    assert_eq!(p.get_reveal(), 1.);
                    if i == 4 {
                        p.set_moving(true);
                        let middle = p.as_weak();
                        slint::Timer::single_shot(Duration::from_millis(145), move || {
                            let p = middle.unwrap();
                            assert!(p.get_ribbon() > 0.85);
                            if p.get_extension() > 30. {
                                assert!(
                                    p.window().size().height as f32
                                        > 395. * p.window().scale_factor()
                                );
                            }
                        });
                        let weak = p.as_weak();
                        slint::Timer::single_shot(Duration::from_millis(1700), move || {
                            assert!(weak.unwrap().get_top());
                            assert_eq!(weak.unwrap().get_extension(), 0.);
                            assert_eq!(weak.unwrap().get_reveal(), 0.);
                            slint::quit_event_loop().unwrap();
                        });
                        return;
                    }
                    let position = if i == 1 {
                        use slint::Model;
                        assert!(p.get_queue_open());
                        assert!(p.get_entries().row_data(0).unwrap().art.size().width > 0);
                        slint::LogicalPosition::new(110., 88.)
                    } else {
                        slint::LogicalPosition::new(x + 312., 342.)
                    };
                    let button = PointerEventButton::Left;
                    for e in [
                        WindowEvent::PointerMoved { position },
                        WindowEvent::PointerPressed { position, button },
                        WindowEvent::PointerReleased { position, button },
                    ] {
                        p.window().dispatch_event(e);
                    }
                },
            );
        }
    }
    if demo && std::env::args().any(|a| a == "--launch-test") {
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_secs(4), move || {
            assert!(!weak.unwrap().get_song().is_empty());
            slint::quit_event_loop().unwrap();
        });
    }
    ui.set_portable(!cfg!(windows));
    let _local_device = if demo { None } else { soloist::watch(&ui) };
    ui.show()?;
    #[cfg(windows)]
    dock(&ui, false);
    let test_search = demo && std::env::args().any(|a| a == "--search-test");
    let _hover = glass::install(&ui, smoke || test_search);
    if test_search {
        search::smoke(&ui);
    }
    slint::run_event_loop()?;
    Ok(())
}

#[test]
fn prefer_album_over_track() {
    let mut item = serde_json::json!({"album":{"id":"0123456789abcdefghijAB"},"external_urls":{"spotify":"https://open.spotify.com/track/test"}});
    assert_eq!(
        album_link(&item),
        "https://open.spotify.com/album/0123456789abcdefghijAB"
    );
    item["album"]["id"] = Value::Null;
    assert_eq!(album_link(&item), "https://open.spotify.com/track/test");
}

fn valid_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn library_endpoint(id: &str, read: bool) -> String {
    let suffix = if read { "/contains" } else { "" };
    format!("https://api.spotify.com/v1/me/library{suffix}?uris=spotify%3Atrack%3A{id}")
}
fn retry_at(r: &ureq::http::Response<ureq::Body>) -> Instant {
    Instant::now()
        + Duration::from_secs(
            r.headers()
                .get("retry-after")
                .and_then(|h| h.to_str().ok()?.parse().ok())
                .unwrap_or(30)
                .clamp(1, 3600),
        )
}

#[test]
fn library_urls() {
    let id = "0123456789abcdefghijAB";
    assert!(valid_id(id));
    assert!(!valid_id("local:song"));
    assert_eq!(
        library_endpoint(id, true),
        "https://api.spotify.com/v1/me/library/contains?uris=spotify%3Atrack%3A0123456789abcdefghijAB"
    );
    assert_eq!(
        library_endpoint(id, false),
        "https://api.spotify.com/v1/me/library?uris=spotify%3Atrack%3A0123456789abcdefghijAB"
    );
}

fn demo_name(i: usize) -> &'static str {
    [
        "Afterglow",
        "Low Tide",
        "Mirage — Late Night Studio Session",
    ][i]
}

#[derive(Clone, Debug, PartialEq)]
struct Song {
    position: usize,
    title: String,
    artist: String,
    uri: String,
    key: String,
}
fn playable(uri: &str) -> bool {
    uri.strip_prefix("spotify:track:").is_some_and(valid_id)
}
fn queue_items(v: &Value) -> Option<Vec<Song>> {
    Some(
        v["queue"]
            .as_array()?
            .iter()
            .filter_map(|item| {
                let title = item["name"].as_str().unwrap_or("Indisponible").to_owned();
                let artist = match item["artists"].as_array() {
                    Some(a) => a
                        .iter()
                        .filter_map(|x| x["name"].as_str())
                        .collect::<Vec<_>>()
                        .join(", "),
                    None => item["show"]["name"].as_str().unwrap_or("Épisode").into(),
                };
                let uri = item["uri"]
                    .as_str()
                    .filter(|u| {
                        playable(u) && item["is_playable"] != false && item["is_local"] != true
                    })
                    .unwrap_or_default()
                    .into();
                let key = item["album"]["images"]
                    .as_array()
                    .or_else(|| item["images"].as_array())
                    .and_then(|images| {
                        images
                            .iter()
                            .rev()
                            .filter_map(|i| i["url"].as_str())
                            .find(|u| u.starts_with("https://i.scdn.co/"))
                    })
                    .unwrap_or_default()
                    .into();
                Some(Song {
                    position: 0,
                    title,
                    artist,
                    uri,
                    key,
                })
            })
            .collect(),
    )
}
fn thumbnail(agent: &ureq::Agent, key: &str) -> Option<image::RgbaImage> {
    let pic = if let Some(n) = key.strip_prefix("demo:") {
        demo(n.parse().ok()?)
    } else {
        let mut r = agent.get(key).call().ok()?;
        image::load_from_memory(&r.body_mut().read_to_vec().ok()?)
            .ok()?
            .to_rgb8()
    };
    Some(
        image::DynamicImage::ImageRgb8(pic)
            .thumbnail(96, 96)
            .into_rgba8(),
    )
}
fn show_queue(ui: &slint::Weak<Player>, rows: Vec<Song>, msg: &'static str) {
    show_rows(ui, rows, msg, None);
}
fn show_queue_advance(ui: &slint::Weak<Player>, rows: Vec<Song>, msg: &'static str) {
    show_rows_mode(ui, rows, msg, None, true);
}
fn show_rows(ui: &slint::Weak<Player>, rows: Vec<Song>, msg: &'static str, query: Option<String>) {
    show_rows_mode(ui, rows, msg, query, false);
}
fn show_rows_mode(
    ui: &slint::Weak<Player>,
    rows: Vec<Song>,
    msg: &'static str,
    query: Option<String>,
    animate_queue: bool,
) {
    use slint::Model;
    static SEARCH: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static GENERATION: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    use std::sync::atomic::Ordering::Relaxed;
    let counter = if query.is_some() {
        &SEARCH
    } else {
        &GENERATION
    };
    let append = query.as_deref().is_some_and(|q| {
        ["liked:", "items:", "library:"]
            .iter()
            .any(|prefix| q.starts_with(prefix))
            && !q.ends_with(":0")
    });
    let generation = if append {
        counter.load(Relaxed)
    } else {
        counter.fetch_add(1, Relaxed) + 1
    };
    let mut keys = Vec::new();
    for row in &rows {
        if !row.key.is_empty() && !keys.contains(&row.key) {
            keys.push(row.key.clone());
        }
    }
    let searching = query.is_some();
    update(ui, move |p| {
        if query
            .as_ref()
            .is_some_and(|q| search::request_key(&p) != *q)
            || (!searching && !p.get_queue_open() && !p.get_edited())
        {
            return;
        }
        if searching {
            p.set_fetching(false);
            if append && !msg.is_empty() {
                p.set_retry_more(true);
                p.set_has_next(false);
                p.set_page((p.get_page() - 1).max(0));
                p.set_feedback(msg.into());
                return;
            }
        }
        let message = if msg.is_empty() && rows.is_empty() && !(searching && p.get_has_next()) {
            if searching && p.get_category() >= 4 {
                "Aucun titre disponible ici"
            } else if searching && p.get_category() == 3 {
                "Aucune playlist accessible"
            } else if searching {
                "Aucun résultat"
            } else {
                "La file est vide"
            }
        } else {
            msg
        };
        let entries = rows
            .into_iter()
            .enumerate()
            .map(|(index, r)| Entry {
                original: if searching {
                    r.position as i32
                } else {
                    index as i32
                },
                title: r.title.into(),
                artist: r.artist.into(),
                key: r.key.into(),
                uri: r.uri.into(),
                art: Image::default(),
            })
            .collect::<Vec<_>>();
        if searching {
            if append {
                let model = p.get_results();
                if let Some(list) = model.as_any().downcast_ref::<slint::VecModel<Entry>>() {
                    list.extend(entries);
                    search::filter(&p);
                    if list.row_count() == 0 && !p.get_has_next() {
                        p.set_result_message(message.into());
                    }
                    return;
                }
            }
            p.set_results(slint::ModelRc::new(slint::VecModel::from(entries)));
            p.set_result_message(message.into());
            search::filter(&p);
            return;
        }
        if animate_queue
            && p.get_queue_open()
            && !p.get_edited()
            && !entries.is_empty()
            && p.get_entries().row_count() > 0
        {
            p.set_pending_entries(slint::ModelRc::new(slint::VecModel::from(entries)));
            p.set_queue_message(message.into());
            p.set_queue_advance_pending(true);
        } else {
            p.set_queue_advance_pending(false);
            p.set_queue_advance(0.);
            p.set_entries(slint::ModelRc::new(slint::VecModel::from(entries)));
            p.set_scroll_y(0.);
            p.set_origin(-1);
            p.set_queue_message(message.into());
        }
    });
    let weak = ui.clone();
    if keys.is_empty() {
        return;
    }
    thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(4)))
            .build()
            .into();
        for key in keys {
            if generation != counter.load(Relaxed) {
                break;
            }
            if let Some(pic) = thumbnail(&agent, &key) {
                update(&weak, move |p| {
                    if (!searching && !p.get_queue_open() && !p.get_edited())
                        || generation != counter.load(Relaxed)
                    {
                        return;
                    }
                    let entries = if searching {
                        p.get_results()
                    } else if p.get_queue_advance_pending() {
                        p.get_pending_entries()
                    } else {
                        p.get_entries()
                    };
                    let art = glass::image(&pic);
                    for i in 0..entries.row_count() {
                        if let Some(mut row) = entries.row_data(i)
                            && row.key.as_str() == key
                        {
                            row.art = art.clone();
                            entries.set_row_data(i, row);
                        }
                    }
                })
            }
        }
    });
}
#[test]
fn queued_tracks_and_episodes() {
    let track = serde_json::json!({"name":"A","uri":"spotify:track:0123456789abcdefghijAB","artists":[{"name":"B"},{"name":"C"}],"album":{"images":[{"url":"https://i.scdn.co/big"},{"url":"https://i.scdn.co/small"}]}});
    let data = serde_json::json!({"queue":[track,{"name":"Episode","show":{"name":"Show"}},track]});
    let rows = queue_items(&data).unwrap();
    assert_eq!(rows[0], rows[2]);
    assert_eq!(rows[0].artist, "B, C");
    assert_eq!(rows[0].key, "https://i.scdn.co/small");
    assert!(playable(&rows[0].uri));
    assert!(rows[1].uri.is_empty());
    assert_eq!(rows[1].artist, "Show");
    assert!(
        queue_items(&serde_json::json!({"queue":[]}))
            .unwrap()
            .is_empty()
    );
    assert!(queue_items(&Value::Null).is_none());
}

fn selection(action: &str) -> Option<(usize, &str)> {
    let (index, uri) = action.strip_prefix("pick:")?.split_once(':')?;
    Some((index.parse().ok()?, uri))
}
fn queue_order(body: &Value) -> Vec<String> {
    std::iter::once(&body["currently_playing"])
        .chain(body["queue"].as_array().into_iter().flatten())
        .map(|song| song["uri"].as_str().unwrap_or_default().to_owned())
        .collect()
}
fn plan<'a>(snapshot: &'a [String], action: &str) -> Option<&'a [String]> {
    let (index, uri) = selection(action)?;
    let target = index.checked_add(1)?;
    if !playable(uri) || snapshot.get(target)? != uri {
        return None;
    }
    snapshot.get(..=target)
}
type SkipError = (&'static str, Duration);
const CHANGED: SkipError = ("File modifiée · rouvre-la", Duration::from_secs(2));
const FAILED: SkipError = ("Passage interrompu", Duration::from_secs(2));
fn checked(
    result: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<ureq::http::Response<ureq::Body>, SkipError> {
    let response = result.map_err(|_| FAILED)?;
    match response.status().as_u16() {
        200..=299 => Ok(response),
        429 => Err((
            "Limite Spotify · en attente",
            retry_at(&response).saturating_duration_since(Instant::now()),
        )),
        _ => Err(FAILED),
    }
}
// Never retry a skip after an ambiguous response: Spotify may have applied it.
fn advance(
    http: &ureq::Agent,
    bearer: &str,
    snapshot: &[String],
    action: &str,
    ui: &slint::Weak<Player>,
) -> Result<(), SkipError> {
    let expected = plan(snapshot, action).ok_or(CHANGED)?;
    walk_queue(
        expected,
        || {
            let mut r = checked(
                http.get(format!("{API}/queue"))
                    .header("Authorization", bearer)
                    .call(),
            )?;
            let data: Value =
                serde_json::from_slice(&r.body_mut().read_to_vec().map_err(|_| FAILED)?)
                    .map_err(|_| FAILED)?;
            Ok(queue_order(&data))
        },
        |step, count| {
            if count > 1 {
                update(ui, move |p| {
                    p.set_status(format!("Suivant · {} / {count}", step + 1).into())
                });
            }
            checked(
                http.post(format!("{API}/next"))
                    .header("Authorization", bearer)
                    .send_empty(),
            )?;
            thread::sleep(Duration::from_millis(260));
            Ok(())
        },
    )
}
fn walk_queue(
    expected: &[String],
    mut read: impl FnMut() -> Result<Vec<String>, SkipError>,
    mut next: impl FnMut(usize, usize) -> Result<(), SkipError>,
) -> Result<(), SkipError> {
    let count = expected.len() - 1;
    for step in 0..count {
        let mut retries = 0;
        loop {
            let order = read()?;

            if order.starts_with(&expected[step..]) {
                break;
            }
            if step == 0 || retries >= 2 || !order.starts_with(&expected[step - 1..]) {
                return Err(CHANGED);
            }
            retries += 1;
            thread::sleep(Duration::from_millis(220));
        }
        next(step, count)?;
    }
    Ok(())
}
#[test]
fn selects_duplicate_by_position() {
    let a = "spotify:track:0123456789abcdefghijAB";
    let rows = vec![
        "current".to_string(),
        a.into(),
        "other".into(),
        a.into(),
        "later".into(),
    ];
    assert_eq!(plan(&rows, &format!("pick:2:{a}")).unwrap().len() - 1, 3);
    assert_eq!(plan(&rows, &format!("pick:0:{a}")).unwrap().len() - 1, 1);
    assert!(plan(&rows, &format!("pick:1:{a}")).is_none());
    assert!(plan(&rows, &format!("pick:8:{a}")).is_none());
}

#[test]
fn skips_only_to_selected_row() {
    let queue = ["playing", "a", "b", "a", "tail"].map(String::from);
    let cursor = std::cell::Cell::new(0);
    walk_queue(
        &queue[..4],
        || Ok(queue[cursor.get()..].to_vec()),
        |_, _| {
            cursor.set(cursor.get() + 1);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(&queue[cursor.get()..], ["a", "tail"]);
    cursor.set(0);
    let result = walk_queue(
        &queue[..4],
        || {
            if cursor.get() == 0 {
                Ok(queue.to_vec())
            } else {
                Ok(vec!["unexpected".into()])
            }
        },
        |_, _| {
            cursor.set(cursor.get() + 1);
            Ok(())
        },
    );
    assert_eq!(result, Err(CHANGED));
    assert_eq!(cursor.get(), 1);
}
