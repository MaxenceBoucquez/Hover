use super::*;

pub enum Failure {
    Unauthorized,
    NoDevice,
    PrivateAccess,
    Wait(Instant),
    Message(&'static str),
}
const OFFLINE: Failure = Failure::Message("Connexion Spotify indisponible");
const NO_DEVICE: Failure = Failure::NoDevice;

pub fn handles(a: &str) -> bool {
    ["search:", "listen:", "enqueue:"]
        .iter()
        .any(|op| a.starts_with(op))
}

type Response = ureq::http::Response<ureq::Body>;
fn verify(result: Result<Response, ureq::Error>) -> Result<Response, Failure> {
    let r = result.map_err(|_| OFFLINE)?;
    match r.status().as_u16() {
        200..=299 => Ok(r),
        401 => Err(Failure::Unauthorized),
        403 => Err(Failure::Message("Action refusée par Spotify")),
        404 => Err(NO_DEVICE),
        429 => Err(Failure::Wait(retry_at(&r))),
        _ => Err(Failure::Message("Échec Spotify · réessaie")),
    }
}
fn json(mut r: Response) -> Result<Value, Failure> {
    serde_json::from_slice(&r.body_mut().read_to_vec().map_err(|_| OFFLINE)?).map_err(|_| OFFLINE)
}
fn tracks(mut body: Value) -> Option<Vec<Song>> {
    let items = body.get_mut("tracks")?.get_mut("items")?.take();
    let mut rows = queue_items(&serde_json::json!({"queue":items}))?;
    rows.retain(|row| playable(&row.uri));
    Some(rows)
}
pub fn category(i: i32) -> &'static str {
    match i {
        1 => "album",
        2 => "playlist",
        3 => "library",
        4 => "liked",
        5 => "items",
        _ => "track",
    }
}
pub fn request_key(p: &Player) -> String {
    let category_id = p.get_category();
    let value = if category_id == 5 {
        format!("{}:{}", p.get_playlist_uri(), p.get_page())
    } else if category_id >= 3 {
        p.get_page().to_string()
    } else {
        p.get_query().to_string()
    };
    format!("{}:{value}", category(category_id))
}

pub fn filter(p: &Player) {
    use slint::Model;
    let query = p.get_filter_text().trim().to_lowercase();
    if p.get_filter_text().is_empty() {
        p.set_matches(Default::default());
        return;
    }
    let indices = p
        .get_results()
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            let text = format!("{} {}", row.title, row.artist).to_lowercase();
            query
                .split_whitespace()
                .all(|word| text.contains(word))
                .then_some(i as i32)
        })
        .collect::<Vec<_>>();
    p.set_matches(slint::ModelRc::new(slint::VecModel::from(indices)));
}

fn library_rows(mut data: Value, kind: &str) -> Option<Vec<Song>> {
    if kind == "library" {
        return catalog_items(serde_json::json!({"playlists":data}), "playlist");
    }
    let album = kind.starts_with("spotify:album:");
    let items = data
        .get_mut("items")?
        .as_array_mut()?
        .iter_mut()
        .map(|row| {
            if album {
                return row.take();
            }
            let field = if row.get("item").is_some() {
                "item"
            } else {
                "track"
            };
            row.get_mut(field).map(Value::take).unwrap_or_default()
        })
        .collect::<Vec<_>>();
    // Keep Spotify's original indices, including gaps for local or unavailable entries.
    let mut rows = queue_items(&serde_json::json!({"queue":items}))?;
    for (i, row) in rows.iter_mut().enumerate() {
        row.position = i;
    }
    rows.retain(|row| playable(&row.uri));
    Some(rows)
}

fn library_page(
    http: &ureq::Agent,
    bearer: &str,
    kind: &str,
    page: usize,
) -> Result<(Vec<Song>, i32, bool), Failure> {
    let endpoint = match kind {
        "library" => "me/playlists".to_owned(),
        "liked" => "me/tracks".to_owned(),
        uri if uri.starts_with("spotify:album:") => {
            let id = uri
                .strip_prefix("spotify:album:")
                .filter(|id| valid_id(id))
                .ok_or(OFFLINE)?;
            format!("albums/{id}/tracks")
        }
        uri => {
            let id = uri
                .strip_prefix("spotify:playlist:")
                .filter(|id| valid_id(id))
                .ok_or(Failure::Message("Playlist invalide"))?;
            format!("playlists/{id}/items")
        }
    };
    let limit = if kind == "library" { 20 } else { 50 };
    let response = http
        .get(format!("https://api.spotify.com/v1/{endpoint}"))
        .query("limit", limit.to_string())
        .query("offset", (page * limit).to_string())
        .header("Authorization", bearer)
        .call();
    if response.as_ref().is_ok_and(|r| r.status().as_u16() == 403) {
        return Err(Failure::PrivateAccess);
    }
    if response.as_ref().is_ok_and(|r| r.status().as_u16() == 404) {
        return Err(Failure::Message(
            "Spotify ne donne pas accès à cette liste.",
        ));
    }
    let data = json(verify(response)?)?;
    let total = data["total"].as_i64().unwrap_or_default() as i32;
    let more = data["next"].is_string();
    let mut rows = library_rows(data, kind).ok_or(OFFLINE)?;
    for row in &mut rows {
        row.position += page * limit;
    }
    Ok((rows, total, more))
}

fn collection(uri: &str) -> bool {
    ["spotify:album:", "spotify:playlist:"]
        .iter()
        .any(|prefix| uri.strip_prefix(prefix).is_some_and(valid_id))
}
fn catalog_items(body: Value, kind: &str) -> Option<Vec<Song>> {
    if kind == "track" {
        return tracks(body);
    }
    let items = body[format!("{kind}s")]["items"].as_array()?;
    Some(
        items
            .iter()
            .filter_map(|item| {
                let uri = item["uri"].as_str()?;
                if !collection(uri) || !uri.starts_with(&format!("spotify:{kind}:")) {
                    return None;
                }
                let artist = if kind == "album" {
                    item["artists"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|a| a["name"].as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                } else {
                    item["owner"]["display_name"]
                        .as_str()
                        .unwrap_or("Playlist")
                        .to_owned()
                };
                let key = item["images"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|img| img["url"].as_str())
                    .find(|s| {
                        [
                            "https://i.scdn.co/",
                            "https://mosaic.scdn.co/",
                            "https://image-cdn-ak.spotifycdn.com/",
                            "https://image-cdn-fa.spotifycdn.com/",
                            "https://image-cdn.spotifycdn.com/",
                        ]
                        .iter()
                        .any(|host| s.starts_with(host))
                    })
                    .unwrap_or_default();
                Some(Song {
                    position: 0,
                    title: item["name"].as_str()?.into(),
                    artist,
                    uri: uri.into(),
                    key: key.into(),
                })
            })
            .collect(),
    )
}
fn selection_context(value: &str) -> Option<(&str, usize, &str)> {
    let mut parts = value.split('|');
    let context = parts.next()?;
    let position = parts.next()?.parse::<usize>().ok()?;
    let uri = parts.next()?;
    (parts.next().is_none() && (context == "liked" || collection(context)) && playable(uri))
        .then_some((context, position, uri))
}
// A context can be accepted by Connect without populating /queue.
// Only supply a fallback after the selected track has actually started.
#[derive(Clone, Debug)]
pub struct FollowUp {
    pub context: String,
    pub position: usize,
    pub track: String,
    pub deadline: Instant,
}
impl FollowUp {
    pub fn from_command(command: &str) -> Option<Self> {
        let (context, position, track) = selection_context(command.strip_prefix("listen:")?)?;
        Some(Self {
            context: context.into(),
            position,
            track: track.into(),
            deadline: Instant::now() + Duration::from_secs(15),
        })
    }
    pub fn matches(&self, id: &str) -> bool {
        self.track.strip_prefix("spotify:track:") == Some(id)
    }
    pub fn remaining(
        &self,
        http: &ureq::Agent,
        bearer: &str,
        queue: &Value,
    ) -> Result<Vec<Song>, Failure> {
        if !queue["queue"].as_array().is_some_and(Vec::is_empty)
            || queue["currently_playing"]["uri"]
                .as_str()
                .is_some_and(|uri| uri != self.track)
        {
            return Ok(vec![]);
        }
        let page = self.position / 50;
        let (mut rows, _, more) = library_page(http, bearer, &self.context, page)?;
        if !rows
            .iter()
            .any(|r| r.position == self.position && r.uri == self.track)
        {
            return Ok(vec![]);
        }
        rows.retain(|r| r.position > self.position);
        if more && rows.len() < 10 {
            rows.extend(library_page(http, bearer, &self.context, page + 1)?.0);
        }
        Ok(rows)
    }
    pub fn check(&self, http: &ureq::Agent, bearer: &str) -> Result<Vec<Song>, Failure> {
        let queue = json(verify(
            http.get(format!("{API}/queue"))
                .header("Authorization", bearer)
                .call(),
        )?)?;
        self.remaining(http, bearer, &queue)
    }
}

fn playback_body(uri: &str, user: Option<&str>) -> Option<Value> {
    if let Some((context, position, track)) = selection_context(uri) {
        // Connect may count unavailable playlist entries differently from the Web API.
        if context.starts_with("spotify:playlist:") {
            return Some(
                serde_json::json!({"context_uri":context,"offset":{"uri":track},"position_ms":0}),
            );
        }
        let context = if context == "liked" {
            let id = user.filter(|s| !s.is_empty() && !s.contains(':'))?;
            format!("spotify:user:{id}:collection")
        } else {
            context.to_owned()
        };
        return Some(
            serde_json::json!({"context_uri":context,"offset":{"position":position},"position_ms":0}),
        );
    }
    if playable(uri) {
        Some(serde_json::json!({"uris":[uri],"position_ms":0}))
    } else if collection(uri) {
        Some(serde_json::json!({"context_uri":uri,"position_ms":0}))
    } else {
        None
    }
}

fn prepend(
    queue: Value,
    track: &str,
    first: Song,
    virtuals: &mut VirtualQueue,
) -> Result<Vec<Song>, Failure> {
    if !valid_id(track)
        || queue["currently_playing"]["id"]
            .as_str()
            .is_some_and(|id| id != track)
    {
        return Err(Failure::Message("Vérifie le titre en cours"));
    }
    let mut rows = queue_items(&queue).ok_or(OFFLINE)?;
    if rows.iter().any(|row| !playable(&row.uri)) {
        return Err(Failure::Message("File avec titres non pris en charge"));
    }
    rows.insert(0, first);
    virtuals.replace(
        track,
        rows.iter()
            .enumerate()
            .map(|(i, r)| (i as i32, r.uri.clone()))
            .collect(),
    );
    Ok(rows)
}

fn local_device(body: &Value) -> Option<&str> {
    let mut ids = body["devices"]
        .as_array()?
        .iter()
        .filter(|d| d["name"] == "Hover" && d["is_restricted"] == false)
        .filter_map(|d| d["id"].as_str())
        .filter(|id| !id.is_empty());
    let first = ids.next()?;
    ids.next().is_none().then_some(first)
}
pub fn execute(
    http: &ureq::Agent,
    bearer: &str,
    action: &str,
    ui: &slint::Weak<Player>,
    virtuals: &mut VirtualQueue,
    current: &str,
) -> Result<(), Failure> {
    let (op, value) = action.split_once(':').ok_or(OFFLINE)?;
    if op == "search" {
        let (kind, term) = value.split_once(':').ok_or(OFFLINE)?;
        if matches!(kind, "library" | "liked" | "items") {
            let (source, offset) = if kind == "items" {
                term.rsplit_once(':').ok_or(OFFLINE)?
            } else {
                (kind, term)
            };
            let page = offset.parse::<usize>().map_err(|_| OFFLINE)?;
            let (rows, total, more) = library_page(http, bearer, source, page)?;
            let key = value.to_owned();
            update(ui, move |p| {
                if request_key(&p) == key {
                    p.set_library_total(total);
                    p.set_has_next(more);
                }
            });
            show_rows(ui, rows, "", Some(value.into()));
            return Ok(());
        }
        let r = verify(
            http.get("https://api.spotify.com/v1/search")
                .query("type", kind)
                .query("limit", "10")
                .query("q", term.trim())
                .header("Authorization", bearer)
                .call(),
        )?;
        let rows = catalog_items(json(r)?, kind).ok_or(OFFLINE)?;
        show_rows(ui, rows, "", Some(value.into()));
        return Ok(());
    }
    if op == "enqueue" {
        if current.is_empty() {
            return Err(Failure::Message("Lance un titre avant l’ajout"));
        }
        let (uri, title, artist, key): (String, String, String, String) =
            serde_json::from_str(value).map_err(|_| OFFLINE)?;
        if !playable(&uri) || virtuals.active {
            return Err(Failure::Message("Vérifie la file et réessaie"));
        }
        let queue = json(verify(
            http.get(format!("{API}/queue"))
                .header("Authorization", bearer)
                .call(),
        )?)?;
        let rows = prepend(
            queue,
            current,
            Song {
                position: 0,
                uri,
                title,
                artist,
                key,
            },
            virtuals,
        )?;
        update(ui, |p| p.set_edited(true));
        show_queue(ui, rows, "");
    } else {
        // Resolve the current account only for Liked Songs. Never reuse another session's collection.
        let profile = if value.starts_with("liked|") {
            json(verify(
                http.get("https://api.spotify.com/v1/me")
                    .header("Authorization", bearer)
                    .call(),
            )?)?
        } else {
            Value::Null
        };
        let body = playback_body(value, profile["id"].as_str())
            .ok_or(Failure::Message("Résultat indisponible"))?
            .to_string();
        let play = |device: Option<&str>| {
            let mut request = http
                .put(format!("{API}/play"))
                .header("Authorization", bearer)
                .header("Content-Type", "application/json");
            if let Some(id) = device {
                request = request.query("device_id", id);
            }
            request.send(body.as_str())
        };
        let r = play(None);
        if r.as_ref().is_ok_and(|r| r.status().as_u16() == 404) {
            // A dormant local Connect device may still accept an explicit play.
            let devices = json(verify(
                http.get(format!("{API}/devices"))
                    .header("Authorization", bearer)
                    .call(),
            )?)?;
            let id = local_device(&devices).ok_or(NO_DEVICE)?;
            verify(play(Some(id)))?;
        } else {
            verify(r)?;
        }
    }
    Ok(())
}
pub fn finish(ui: &slint::Weak<Player>, listen: bool, message: &'static str) {
    update(ui, move |p| {
        p.set_submitting(false);
        if !message.is_empty() {
            p.set_feedback(message.into());
        } else if listen {
            p.set_feedback("".into());
            if p.get_searching() {
                p.set_queue_open(false);
            }
        } else {
            p.set_feedback("En lecture juste après".into());
        }
    })
}

#[test]
fn filters_unplayable() {
    let uri = "spotify:track:0123456789abcdefghijAB";
    let rows=tracks(serde_json::json!({"tracks":{"items":[null,{"uri":uri,"is_playable":false},{"uri":uri,"name":"A","artists":[{"name":"B"}]}]}})).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].artist, "B");
}
#[test]
fn no_arbitrary_device() {
    let mut v = serde_json::json!({"devices":[{"name":"Salon","id":"a","is_restricted":false},{"name":"Hover","id":"b","is_restricted":true}]});
    assert_eq!(local_device(&v), None);
    v["devices"][1]["is_restricted"] = false.into();
    assert_eq!(local_device(&v), Some("b"));
    v["devices"][0]["name"] = "Hover".into();
    assert_eq!(local_device(&v), None);
}

#[test]
fn play_next_keeps_remaining_order() {
    let id = "0123456789abcdefghijAB";
    let uri = format!("spotify:track:{id}");
    let head = "spotify:track:0123456789abcdefghijAC";
    let next = Song {
        position: 0,
        title: "Next".into(),
        artist: String::new(),
        key: String::new(),
        uri: head.into(),
    };
    let mut v = VirtualQueue::default();
    let queue =
        serde_json::json!({"currently_playing":{"id":id},"queue":[{"uri":uri},{"uri":uri}]});
    assert!(
        prepend(
            queue.clone(),
            "0123456789abcdefghijAD",
            next.clone(),
            &mut v
        )
        .is_err()
    );
    assert!(prepend(queue, id, next, &mut v).is_ok());
    assert_eq!(v.rows, vec![(0, head.into()), (1, uri.clone()), (2, uri)]);
    assert!(v.pending && v.active);
}
#[test]
fn collection_results() {
    for kind in ["album", "playlist"] {
        let uri = format!("spotify:{kind}:0123456789abcdefghijAB");
        let body = serde_json::json!({format!("{kind}s"):{"items":[null,{"name":"Test","uri":uri,"images":[{"url":"https://mosaic.scdn.co/640/a"}]}]}});
        let rows = catalog_items(body, kind).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].key.starts_with("https://mosaic.scdn.co/"));
        assert_eq!(
            playback_body(&rows[0].uri, None).unwrap()["context_uri"],
            uri
        );
    }
    assert!(playback_body("spotify:playlist:invalid", None).is_none());
}
#[test]
fn liked_selection_uses_account_and_original_offset() {
    let value = "liked|52|spotify:track:0123456789abcdefghijAB";
    let body = playback_body(value, Some("demo")).unwrap();
    assert_eq!(body["context_uri"], "spotify:user:demo:collection");
    assert_eq!(body["offset"]["position"], 52);
    assert!(body.get("uris").is_none());
    assert!(playback_body(value, None).is_none());
    let plan = FollowUp::from_command(&format!("listen:{value}")).unwrap();
    assert_eq!(plan.context, "liked");
    assert_eq!(plan.position, 52);
}
#[test]
fn library_shapes() {
    let uri = "spotify:track:0123456789abcdefghijAB";
    let saved = serde_json::json!({"items":[{"track":null},{"track":{"name":"Sample","uri":uri,"album":{"images":[{"url":"https://i.scdn.co/image/demo"}]}}}]});
    let songs = library_rows(saved, "liked").unwrap();
    assert_eq!(songs.len(), 1);
    assert_eq!(songs[0].uri, uri);
    assert!(!songs[0].key.is_empty());
    let lists = serde_json::json!({"items":[null,{"uri":"spotify:playlist:0123456789abcdefghijAB","name":"Mix","owner":{"display_name":"Demo"}}]});
    let rows = library_rows(lists, "library").unwrap();
    assert_eq!(rows[0].artist, "Demo");
    assert!(playback_body(&rows[0].uri, None).unwrap()["context_uri"].is_string());
}
#[test]
fn album_rows_and_playback() {
    let context = "spotify:album:0123456789abcdefghijAB";
    let uri = "spotify:track:0123456789abcdefghijCD";
    let rows = library_rows(
        serde_json::json!({"items":[{"uri":uri,"name":"Intro"}]}),
        context,
    )
    .unwrap();
    assert_eq!(rows[0].title, "Intro");
    let payload = playback_body(&format!("{context}|{}|{uri}", rows[0].position), None).unwrap();
    assert_eq!(payload["offset"]["position"], 0);
    assert_eq!(payload["context_uri"], context);
}
#[test]
fn playlist_rows_and_playback() {
    let context = "spotify:playlist:0123456789abcdefghijAB";
    let uri = "spotify:track:0123456789abcdefghijCD";
    let body = serde_json::json!({"items":[{"item":null},{"item":{"uri":uri,"name":"First"}},{"track":{"uri":uri,"name":"Second"}}]});
    let rows = library_rows(body, context).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].title, "Second");
    let payload = playback_body(&format!("{context}|{}|{uri}", rows[1].position), None).unwrap();
    assert_eq!(rows[1].position, 2);
    assert_eq!(payload["offset"]["uri"], uri);
    assert_eq!(payload["context_uri"], context);
    assert!(playback_body("invalid|invalid", None).is_none());
}
pub fn smoke(ui: &Player) {
    use slint::Model;
    use slint::platform::{Key, PointerEventButton, WindowEvent};
    for ms in [
        3200, 3750, 4550, 4870, 5180, 5350, 5750, 6050, 6450, 6950, 7350, 7650, 8050, 8470, 8900,
        9250, 9660, 10100, 10450, 10800, 11200, 11600, 12400, 13000, 13500,
    ] {
        let weak = ui.as_weak();
        slint::Timer::single_shot(Duration::from_millis(ms), move || {
            let p = weak.unwrap();
            let click = |x, y| {
                let position = slint::LogicalPosition::new(x, y);
                let button = PointerEventButton::Left;
                for e in [
                    WindowEvent::PointerMoved { position },
                    WindowEvent::PointerPressed { position, button },
                    WindowEvent::PointerReleased { position, button },
                ] {
                    p.window().dispatch_event(e);
                }
            };
            let key = |text: slint::SharedString| {
                p.window()
                    .dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
                p.window().dispatch_event(WindowEvent::KeyReleased { text });
            };
            match ms {
                3200 => {
                    p.set_song("".into());
                    click(430., 330.);
                }
                3750 => {
                    assert!(p.get_searching() && p.get_queue_open());
                    key("h".into());
                }
                4550 => {
                    assert_eq!(p.get_results().row_count(), 3);
                    p.window().dispatch_event(WindowEvent::KeyPressed {
                        text: Key::DownArrow.into(),
                    });
                }
                4870 => assert_eq!(p.get_selected(), 1),
                5180 => {
                    assert_eq!(p.get_selected(), 2);
                    p.window().dispatch_event(WindowEvent::KeyReleased {
                        text: Key::DownArrow.into(),
                    });
                    key(Key::UpArrow.into());
                    assert_eq!(p.get_selected(), 1);
                    click(270., 227.);
                }
                5350 => {
                    assert_eq!(p.get_feedback(), "En lecture juste après");
                    click(69., 25.);
                }
                5750 => {
                    assert_eq!(p.get_entries().row_count(), 13);
                    assert_eq!(p.get_entries().row_data(0).unwrap().uri, "1");
                    click(119., 25.);
                }
                6050 => key(Key::UpArrow.into()),
                6450 => {
                    assert_eq!(p.get_selected(), 0);
                    key(Key::Return.into());
                }
                6950 => {
                    assert!(!p.get_queue_open());
                    assert_eq!(p.get_song(), demo_name(0));
                    p.set_queue_open(true);
                }
                7350 => {
                    click(85., 238.);
                }
                7650 => {
                    assert!(!p.get_queue_open());
                    assert_eq!(p.get_song(), demo_name(1));
                    p.set_queue_open(true);
                }
                8050 => click(200., 25.),
                8470 => {
                    assert_eq!(p.get_category(), 3);
                    assert_eq!(p.get_results().row_count(), 3);
                    click(90., 78.);
                }
                8900 => {
                    assert_eq!(p.get_category(), 4);
                    assert_eq!(p.get_results().row_count(), 1);
                    key(Key::Escape.into());
                }
                9250 => {
                    assert_eq!(p.get_category(), 3);
                    click(95., 175.);
                }
                9660 => {
                    assert_eq!(p.get_category(), 5);
                    assert_eq!(p.get_results().row_count(), 12);
                    p.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: slint::LogicalPosition::new(95., 175.),
                        delta_x: 0.,
                        delta_y: -350.,
                    });
                }
                10100 => {
                    assert_eq!(p.get_results().row_count(), 24);
                    assert!(p.get_result_scroll() > 0.);
                    assert!(!p.get_has_next());
                }
                10450 => {
                    click(80., 115.);
                    key("tide".into());
                }
                10800 => {
                    assert_eq!(p.get_matches().row_count(), 8);
                    assert_eq!(p.get_matches().row_data(0), Some(1));
                    key(Key::Escape.into());
                }
                11200 => {
                    assert_eq!(p.get_category(), 5);
                    key(Key::Escape.into());
                }
                11600 => {
                    assert_eq!(p.get_category(), 3);
                    click(119., 25.);
                    click(146., 111.);
                }
                12400 => {
                    assert_eq!(p.get_category(), 1);
                    click(95., 175.);
                }
                13000 => {
                    assert_eq!(p.get_category(), 5);
                    assert_eq!(p.get_results().row_count(), 12);
                    key(Key::Escape.into());
                }
                _ => {
                    assert_eq!(p.get_category(), 1);
                    slint::quit_event_loop().unwrap();
                }
            }
        });
    }
}
