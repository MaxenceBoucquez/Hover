use super::*;
use slint::Model;

#[derive(Default)]
pub struct VirtualQueue {
    anchor: String,
    pub(super) rows: Vec<(i32, String)>,
    pub active: bool,
    pub pending: bool,
    pub device: Option<(String, String)>,
    pub request: Option<usize>,
    fallback: Option<(String, Vec<usize>)>,
    last_position: u64,
    awaiting: Option<(String, Instant)>,
}

pub fn edit_command(p: &Player, rows: &[Entry]) -> String {
    let order: Vec<_> = rows
        .iter()
        .map(|r| (r.original, r.uri.to_string()))
        .collect();
    format!(
        "edit:{}",
        serde_json::to_string(&(p.get_track().to_string(), order)).unwrap()
    )
}

impl VirtualQueue {
    pub fn edit(&mut self, encoded: &str, track: &str) -> bool {
        let Ok((id, rows)) = serde_json::from_str::<(String, Vec<(i32, String)>)>(encoded) else {
            return false;
        };
        if id != track || id.is_empty() {
            return false;
        }
        self.replace(&id, rows);
        true
    }
    pub fn replace(&mut self, track: &str, rows: Vec<(i32, String)>) {
        self.fallback = None;
        self.anchor = track.to_owned();
        self.rows = rows;
        self.active = true;
        self.pending = true;
        self.request = None;
        self.awaiting = None;
    }
    pub fn install_fallback(&mut self, context: String, track: &str, rows: &[Song]) {
        self.replace(
            track,
            rows.iter()
                .enumerate()
                .map(|(i, r)| (i as i32, r.uri.clone()))
                .collect(),
        );
        self.fallback = Some((context, rows.iter().map(|r| r.position).collect()));
    }
    pub fn follow_up(&self, index: usize) -> Option<search::FollowUp> {
        let (context, positions) = self.fallback.as_ref()?;
        let (original, uri) = self.rows.get(index)?;
        let position = positions.get(*original as usize)?;
        search::FollowUp::from_command(&format!("listen:{context}|{position}|{uri}"))
    }
    pub fn reset(&mut self) {
        self.fallback = None;
        self.active = false;
        self.pending = false;
        self.rows.clear();
        self.request = None;
        self.awaiting = None;
    }
    pub fn index(&self, action: &str) -> Option<usize> {
        if action == "next" {
            return Some(0);
        }
        let (original, uri) = selection(action)?;
        self.rows
            .iter()
            .position(|(idx, u)| *idx == original as i32 && u == uri)
    }
    pub fn consume(&mut self, index: usize) {
        let Some((_, uri)) = self.rows.get(index) else {
            self.reset();
            return;
        };
        self.anchor = uri.trim_start_matches("spotify:track:").into();
        self.rows.drain(..=index);
        self.request = None;
        self.last_position = 0;
        if self.rows.is_empty() {
            self.reset()
        }
    }
    pub fn observe(&mut self, data: &Value, track: &str) -> bool {
        let device = &data["device"];
        self.device = device["id"].as_str().map(|id| {
            (
                id.to_owned(),
                device["type"].as_str().unwrap_or_default().into(),
            )
        });
        let position = data["progress_ms"].as_u64().unwrap_or_default();
        let duration = data["item"]["duration_ms"].as_u64().unwrap_or_default();
        let wrapped = self.last_position > duration.saturating_sub(3500)
            && self.last_position > position + 3000
            && position < 1800
            && data["repeat_state"] != "track";
        self.last_position = position;
        if !self.active {
            return false;
        }
        if let Some((old, deadline)) = &self.awaiting {
            if track == old && track != self.anchor && Instant::now() < *deadline {
                return false;
            }
            self.awaiting = None;
        }
        let uri = format!("spotify:track:{track}");
        if track != self.anchor || (wrapped && self.rows.first().is_some_and(|r| r.1 == uri)) {
            if let Some(i) = self.rows.iter().position(|r| r.1 == uri) {
                self.consume(i);
                if self.active && i > 0 {
                    self.pending = true;
                }
            } else {
                self.reset()
            }
            // A remote selection always wins over a queued command.
            self.request = None;
            return true;
        }
        false
    }
    pub fn due(&self, data: &Value) -> Option<u64> {
        if !self.active
            || !self.pending
            || self.awaiting.is_some()
            || data["is_playing"] != true
            || data["repeat_state"] == "track"
            || data["device"]["is_restricted"] == true
        {
            return None;
        }
        let left = data["item"]["duration_ms"]
            .as_u64()?
            .checked_sub(data["progress_ms"].as_u64()?)?;
        Some(left.saturating_sub(240))
    }
    pub fn send(
        &mut self,
        http: &ureq::Agent,
        bearer: &str,
        index: usize,
    ) -> Result<(), SkipError> {
        let target = self
            .device
            .as_ref()
            .map(|(id, _)| id.as_str())
            .filter(|id| !id.is_empty())
            .ok_or(FAILED)?;
        let uris: Vec<_> = self.rows.iter().skip(index).map(|r| r.1.as_str()).collect();
        if uris.is_empty() {
            checked(
                http.put(format!("{API}/pause"))
                    .query("device_id", target)
                    .header("Authorization", bearer)
                    .send_empty(),
            )?;
            self.reset();
        } else {
            if !uris.iter().all(|u| playable(u)) {
                return Err(FAILED);
            }
            let body = match self.follow_up(index) {
                Some(plan) if plan.context.starts_with("spotify:playlist:") =>
                    serde_json::json!({"context_uri":plan.context,"offset":{"uri":plan.track},"position_ms":0}),
                Some(plan) if plan.context != "liked" =>
                    serde_json::json!({"context_uri":plan.context,"offset":{"position":plan.position},"position_ms":0}),
                _ => serde_json::json!({"uris":uris,"position_ms":0}),
            }.to_string();
            checked(
                http.put(format!("{API}/play"))
                    .query("device_id", target)
                    .header("Authorization", bearer)
                    .header("Content-Type", "application/json")
                    .send(body.as_str()),
            )?;
            let old = self.anchor.clone();
            self.consume(index);
            self.pending = false;
            self.awaiting = Some((old, Instant::now() + Duration::from_secs(2)));
        }
        Ok(())
    }
    pub fn publish(&self, ui: &slint::Weak<Player>) {
        let active = self.active;
        let remaining: Vec<_> = self.rows.iter().map(|r| r.0).collect();
        update(ui, move |p| {
            p.set_origin(-1);
            p.set_edited(active);
            if active {
                let entries: Vec<_> = p
                    .get_entries()
                    .iter()
                    .filter(|e| remaining.contains(&e.original))
                    .collect();
                p.set_entries(slint::ModelRc::new(slint::VecModel::from(entries)));
                p.set_scroll_y(0.);
            } else if p.get_queue_open() {
                p.invoke_action("queue".into());
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn state() -> Value {
        json!({"device":{"id":"pc","type":"Computer"},"item":{"duration_ms":180000},"progress_ms":179900,"is_playing":true,"repeat_state":"off"})
    }
    fn edited() -> VirtualQueue {
        let mut q = VirtualQueue::default();
        assert!(
            q.edit(
                &json!([
                    "a",
                    [
                        [3, "spotify:track:c"],
                        [0, "spotify:track:b"],
                        [4, "spotify:track:c"]
                    ]
                ])
                .to_string(),
                "a"
            )
        );
        q
    }
    #[test]
    fn native_until_edit() {
        let mut q = VirtualQueue::default();
        let data = state();
        q.observe(&data, "a");
        assert_eq!(q.due(&data), None);
        assert!(!q.edit(r#"["old",[]]"#, "a"));
        let mut q = edited();
        assert_eq!(q.due(&data), Some(0));
        q.reset();
        assert_eq!(q.due(&data), None);
    }
    #[test]
    fn transfer_and_remote_selection() {
        let mut q = edited();
        let mut data = state();
        q.observe(&data, "a");
        data["device"] = json!({"id":"phone","type":"Smartphone"});
        assert!(!q.observe(&data, "a"));
        assert_eq!(q.device.as_ref().unwrap().0, "phone");
        assert_eq!(q.index("pick:4:spotify:track:c"), Some(2));
        q.request = Some(0);
        data["progress_ms"] = json!(0);
        assert!(q.observe(&data, "b"));
        assert_eq!(q.request, None);
        assert_eq!(q.rows, [(4, "spotify:track:c".to_string())]);
        assert!(q.observe(&data, "elsewhere"));
        assert!(!q.active);
    }
    #[test]
    fn respects_pause_and_repeat() {
        let q = edited();
        let mut data = state();
        data["is_playing"] = json!(false);
        assert_eq!(q.due(&data), None);
        data["is_playing"] = json!(true);
        data["repeat_state"] = json!("track");
        assert_eq!(q.due(&data), None);
        data["repeat_state"] = json!("off");
        data["progress_ms"] = json!(1000);
        assert!(q.due(&data).unwrap() > 170000);
    }
    #[test]
    fn late_response_does_not_restore_old_track() {
        let mut q = edited();
        q.consume(0);
        q.pending = false;
        q.awaiting = Some(("a".into(), Instant::now() + Duration::from_secs(2)));
        assert!(!q.observe(&state(), "a"));
        assert!(q.active);
        assert!(!q.observe(&state(), "c"));
        assert_eq!(q.due(&state()), None);
    }
}
