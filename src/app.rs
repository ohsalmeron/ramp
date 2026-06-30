use crate::api::{self, Station};
use crate::theme;
use eframe::egui::{
    self, Align2, Color32, CornerRadius, RichText, Stroke, StrokeKind, Vec2,
};
use std::collections::HashMap;
use std::io::Read;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

// ── StreamReader: wraps reqwest blocking response for rodio ──────────────
struct StreamReader {
    response: reqwest::blocking::Response,
}

impl StreamReader {
    fn new(url: &str) -> Option<Self> {
        let client = reqwest::blocking::Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .ok()?;
        client.get(url).send().ok().map(|r| StreamReader { response: r })
    }
}

impl Read for StreamReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.response.read(buf)
    }
}

impl std::io::Seek for StreamReader {
    fn seek(&mut self, _pos: std::io::SeekFrom) -> std::io::Result<u64> {
        Ok(0)
    }
}

// ── StationItem: runtime station data for UI ─────────────────────────────
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StationItem {
    pub uuid: String,
    pub name: String,
    pub stream_url: String,
    pub tags: String,
    pub country: String,
    pub codec: String,
    pub bitrate: i32,
    pub votes: i32,
}

impl From<Station> for StationItem {
    fn from(s: Station) -> Self {
        StationItem {
            stream_url: s.stream_url().to_string(),
            uuid: s.stationuuid,
            name: s.name,
            tags: s.tags,
            country: s.country,
            codec: s.codec,
            bitrate: s.bitrate,
            votes: s.votes,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct ListeningEntry {
    name: String,
    minutes: u32,
}

// ── Actions ──────────────────────────────────────────────────────────────
enum AppAction {
    Play(StationItem),
    Stop,
    Pill(String),
    LoadMore,
}

// ── Saved state ──────────────────────────────────────────────────────────
#[derive(serde::Serialize, serde::Deserialize)]
struct SavedState {
    last_station: Option<StationItem>,
    search_query: String,
}

// ── RadioApp ─────────────────────────────────────────────────────────────
pub struct RadioApp {
    // UI state
    search_query: String,
    stations: Vec<StationItem>,
    is_searching: bool,
    current_station: Option<StationItem>,
    is_playing: bool,
    current_theme: theme::Theme,

    // Audio
    volume: u8,
    _stream: Option<rodio::OutputStream>,
    stream_handle: Option<rodio::OutputStreamHandle>,
    current_sink: Option<Arc<rodio::Sink>>,

    // Metadata
    metadata_running: Arc<AtomicBool>,
    metadata_gen: Arc<AtomicU64>,
    current_metadata: Arc<Mutex<Option<String>>>,

    // Filters
    active_pill: String,
    _selected_genre: Option<String>,

    // Action channels
    action_tx: mpsc::Sender<AppAction>,
    action_rx: mpsc::Receiver<AppAction>,
    search_tx: mpsc::Sender<Vec<StationItem>>,
    search_rx: mpsc::Receiver<Vec<StationItem>>,
    verify_tx: mpsc::Sender<Vec<String>>,
    verify_rx: mpsc::Receiver<Vec<String>>,

    // API
    api: api::Client,

    // Listening tracker
    listening_timer: Instant,
    listening_log: HashMap<String, ListeningEntry>,
    last_flush: Instant,

    // Favorites
    starred: Vec<String>,

    // Themes
    themes: Vec<theme::Theme>,
    active_theme: usize,

    // Per-station volumes
    station_volumes: HashMap<String, u8>,

    // 3-strikes blacklist
    blacklist: Vec<String>,             // UUIDs with >=3 strikes
    strikes: HashMap<String, u8>,       // uuid → count
    playback_failed: Arc<AtomicBool>,   // set by audio thread

    // Debounced search
    last_search_input: Instant,
    pending_search: Option<String>,

    // Load More
    loading_more: bool,

    // Persistence
    startup_done: bool,
}

impl RadioApp {
    pub fn new(themes: Vec<theme::Theme>, default_idx: usize) -> Self {
        let (action_tx, action_rx) = mpsc::channel();
        let (search_tx, search_rx) = mpsc::channel();
        let (verify_tx, verify_rx) = mpsc::channel();
        let (stream, stream_handle) = rodio::OutputStream::try_default().ok().unzip();

        Self {
            search_query: String::new(),
            stations: Vec::new(),
            is_searching: false,
            current_station: None,
            is_playing: false,
            volume: 100,
            _stream: stream,
            stream_handle,
            current_sink: None,
            metadata_running: Arc::new(AtomicBool::new(false)),
            metadata_gen: Arc::new(AtomicU64::new(0)),
            current_metadata: Arc::new(Mutex::new(None)),
            active_pill: String::from("discover"),
            _selected_genre: None,
            action_tx,
            action_rx,
            search_tx,
            search_rx,
            verify_tx,
            verify_rx,
            api: api::Client::new(),
            starred: Self::load_favorites(),
            current_theme: themes.get(default_idx).unwrap_or(&themes[0]).clone(),
            active_theme: default_idx,
            themes,
            station_volumes: Self::load_volumes(),
            blacklist: Self::load_blacklist(),
            strikes: HashMap::new(),
            playback_failed: Arc::new(AtomicBool::new(false)),
            last_search_input: Instant::now(),
            pending_search: None,
            loading_more: false,
            listening_timer: Instant::now(),
            listening_log: Self::load_listening(),
            last_flush: Instant::now(),
            startup_done: false,
        }
    }

    // ── Persistence ──────────────────────────────────────────────────────
    fn state_path() -> std::path::PathBuf {
        let mut p = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
        p.push("ramp");
        p.push("state.json");
        p
    }

    fn save_state(&self) {
        let path = Self::state_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let state = SavedState {
            last_station: self.current_station.clone(),
            search_query: self.search_query.clone(),
        };
        if let Ok(json) = serde_json::to_string_pretty(&state) {
            let _ = std::fs::write(path, json);
        }
    }

    fn load_state() -> Option<SavedState> {
        let data = std::fs::read_to_string(Self::state_path()).ok()?;
        serde_json::from_str(&data).ok()
    }

    // ── Favorites ──────────────────────────────────────────────────────
    fn favorites_path() -> std::path::PathBuf {
        let mut p = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
        p.push("ramp");
        p.push("favorites.json");
        p
    }

    fn load_favorites() -> Vec<String> {
        std::fs::read_to_string(Self::favorites_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_favorites(&self) {
        if let Some(parent) = Self::favorites_path().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&self.starred) {
            let _ = std::fs::write(Self::favorites_path(), json);
        }
    }

    // ── Per-station volume memory ──────────────────────────────────────

    fn volumes_path() -> std::path::PathBuf {
        let mut p = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
        p.push("ramp");
        p.push("volumes.json");
        p
    }

    fn load_volumes() -> HashMap<String, u8> {
        std::fs::read_to_string(Self::volumes_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn save_volumes(&self) {
        if let Some(parent) = Self::volumes_path().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string(&self.station_volumes) {
            let _ = std::fs::write(Self::volumes_path(), json);
        }
    }

    // ── 3-strikes blacklist ──────────────────────────────────────────────

    fn blacklist_path() -> std::path::PathBuf {
        let mut p = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
        p.push("ramp");
        p.push("blacklist.json");
        p
    }

    fn load_blacklist() -> Vec<String> {
        std::fs::read_to_string(Self::blacklist_path())
            .ok()
            .and_then(|s| serde_json::from_str::<HashMap<String, u8>>(&s).ok())
            .map(|map| map.into_iter().filter(|(_, c)| *c >= 3).map(|(k, _)| k).collect())
            .unwrap_or_default()
    }

    fn save_blacklist(&self) {
        if let Some(parent) = Self::blacklist_path().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut all = self.strikes.clone();
        // also persist entries with <3 strikes for continuity
        for uuid in &self.blacklist {
            all.entry(uuid.clone()).or_insert(3);
        }
        if let Ok(json) = serde_json::to_string(&all) {
            let _ = std::fs::write(Self::blacklist_path(), json);
        }
    }

    fn record_failure(&mut self, uuid: &str) {
        let count = self.strikes.entry(uuid.to_string()).or_insert(0);
        *count += 1;
        if *count >= 3 {
            self.blacklist.push(uuid.to_string());
        }
        self.save_blacklist();
    }

    #[allow(dead_code)]
    fn record_success(&mut self, uuid: &str) {
        self.strikes.remove(uuid);
        self.blacklist.retain(|u| u != uuid);
        self.save_blacklist();
    }

    #[allow(dead_code)]
    fn is_blacklisted(&self, uuid: &str) -> bool {
        self.blacklist.contains(&uuid.to_string())
    }

    // ── Listening tracker ──────────────────────────────────────────────
    fn listening_path() -> std::path::PathBuf {
        let mut p = dirs::config_dir().unwrap_or_else(|| std::path::PathBuf::from("."));
        p.push("ramp");
        p.push("listening.json");
        p
    }

    fn load_listening() -> HashMap<String, ListeningEntry> {
        std::fs::read_to_string(Self::listening_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn flush(&mut self) {
        if let Some(ref station) = self.current_station {
            let mins = self.listening_timer.elapsed().as_secs() as u32 / 60;
            if mins > 0 {
                let entry = self.listening_log
                    .entry(station.uuid.clone())
                    .or_insert(ListeningEntry { name: station.name.clone(), minutes: 0 });
                entry.minutes += mins;
            }
        }
        let tmp = Self::listening_path().with_extension("tmp");
        if let Some(p) = tmp.parent() { let _ = std::fs::create_dir_all(p); }
        if let Ok(json) = serde_json::to_string(&self.listening_log) {
            let _ = std::fs::write(&tmp, &json);
            let _ = std::fs::rename(&tmp, Self::listening_path());
        }
        self.listening_timer = Instant::now();
        self.last_flush = Instant::now();
    }

    // ── Actions ──────────────────────────────────────────────────────────
    fn process_actions(&mut self) {
        if self.is_playing && self.last_flush.elapsed().as_secs() >= 60 {
            self.flush();
        }

        // check for playback failure
        if self.playback_failed.swap(false, Ordering::Acquire) {
            let failed_uuid = self.current_station.as_ref().map(|s| s.uuid.clone());
            if let Some(uuid) = failed_uuid {
                self.record_failure(&uuid);
            }
        }

        // check for pre-verify results
        if let Ok(dead) = self.verify_rx.try_recv() {
            for uuid in &dead {
                self.record_failure(uuid);
            }
            self.stations.retain(|s| !dead.contains(&s.uuid));
            self.is_searching = false;
        }

        // fire debounced search (300ms after last keystroke)
        if let Some(ref q) = self.pending_search {
            if self.last_search_input.elapsed().as_millis() >= 300 {
                let query = q.clone();
                self.pending_search = None;
                self.search(&query);
            }
        }

        if let Ok(new_stations) = self.search_rx.try_recv() {
            if self.loading_more {
                let existing: std::collections::HashSet<String> =
                    self.stations.iter().map(|s| s.uuid.clone()).collect();
                for s in new_stations {
                    if !existing.contains(&s.uuid) {
                        self.stations.push(s);
                    }
                }
                self.loading_more = false;
            } else {
                self.stations = new_stations;
            }
            self.is_searching = false;

            // spawn verification of displayed stations
            let to_check: Vec<(String, String)> = self.stations.iter()
                .filter(|s| !self.blacklist.contains(&s.uuid))
                .map(|s| (s.uuid.clone(), s.stream_url.clone()))
                .collect();
            let vt = self.verify_tx.clone();
            std::thread::spawn(move || {
                let dead = verify_stations(&to_check);
                if !dead.is_empty() { let _ = vt.send(dead); }
            });
        }

        while let Ok(action) = self.action_rx.try_recv() {
            match action {
                AppAction::Play(s) => self.play_station(s),
                AppAction::Stop => self.stop(),
                AppAction::Pill(name) => {
                    self.active_pill = name;
                    self.load_pill();
                }
                AppAction::LoadMore => {
                    self.loading_more = true;
                    self.load_pill();
                }
            }
        }
    }

    fn load_pill(&mut self) {
        self.is_searching = true;
        let api = self.api.http.clone();
        let server = self.api.server.clone();
        let pill = self.active_pill.clone();
        let tx = self.search_tx.clone();
        let starred = self.starred.clone();
        let all_stations = self.stations.clone();
        let rng_offset = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos() % 10000;

        std::thread::spawn(move || {
            let stations: Vec<StationItem> = match pill.as_str() {
                "discover" => fetch_stations(&api, &format!("{server}/json/stations/search?order=random&limit=30&offset={rng_offset}&hidebroken=true")),
                "trending" => fetch_stations(&api, &format!("{server}/json/stations/search?order=clicktrend&reverse=true&limit=50&offset={rng_offset}&hidebroken=true")),
                "popular" => fetch_stations(&api, &format!("{server}/json/stations/search?order=votes&reverse=true&limit=50&offset={rng_offset}&hidebroken=true")),
                "favorites" => all_stations.into_iter().filter(|s| starred.contains(&s.uuid)).collect(),
                _ => Vec::new(),
            };
            let _ = tx.send(stations);
        });
    }

    // ── Search ───────────────────────────────────────────────────────────
    fn search(&mut self, query: &str) {
        if query.is_empty() { return; }
        self.is_searching = true;
        let api = self.api.http.clone();
        let server = self.api.server.clone();
        let q = query.to_string();
        let tx = self.search_tx.clone();

        std::thread::spawn(move || {
            let encoded = url_encode(&q);
            let url = format!("{server}/json/stations/search?name={encoded}&order=votes&reverse=true&limit=100&hidebroken=true");
            let stations = fetch_stations(&api, &url);
            let _ = tx.send(stations);
        });
    }

    // ── Playback ─────────────────────────────────────────────────────────
    fn play_station(&mut self, station: StationItem) {
        self.stop();

        // HEAD check before streaming
        if !check_stream_online(&station.stream_url) {
            self.record_failure(&station.uuid);
            return;
        }

        let url = station.stream_url.clone();
        self.listening_timer = Instant::now();

        // restore saved volume for this station
        if let Some(&vol) = self.station_volumes.get(&station.uuid) {
            self.volume = vol;
        }
        let api = self.api.http.clone();
        let server = self.api.server.clone();
        let uuid = station.uuid.clone();
        std::thread::spawn(move || {
            let _ = api.get(&format!("{server}/json/url/{uuid}")).send();
        });

        self.current_station = Some(station);
        self.is_playing = true;
        self.save_state();

        self.metadata_running.store(true, Ordering::SeqCst);
        self.metadata_gen.fetch_add(1, Ordering::SeqCst);

        if let Some(ref handle) = self.stream_handle {
            self.playback_failed.store(false, Ordering::SeqCst);
            let failed = Arc::clone(&self.playback_failed);

            if let Some(sink) = rodio::Sink::try_new(handle).ok() {
                let sink = Arc::new(sink);
                self.current_sink = Some(Arc::clone(&sink));
                let running = Arc::clone(&self.metadata_running);
                let audio_url = url.clone();

                std::thread::spawn(move || {
                    let stream = match StreamReader::new(&audio_url) {
                        Some(s) => s,
                        None => {
                            log::warn!("failed to connect: {audio_url}");
                            failed.store(true, Ordering::Release);
                            return;
                        }
                    };
                    let source = match rodio::Decoder::new(stream) {
                        Ok(s) => s,
                        Err(e) => {
                            log::warn!("decoder failed: {audio_url} -> {e}");
                            failed.store(true, Ordering::Release);
                            return;
                        }
                    };
                    sink.append(source);
                    sink.play();

                    // no-audio timeout: 10s to detect any samples
                    let deadline = Instant::now() + Duration::from_secs(10);
                    while sink.len() == 0 && Instant::now() < deadline {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    if sink.len() == 0 {
                        log::warn!("connected but no audio: {audio_url}");
                        failed.store(true, Ordering::Release);
                        return;
                    }

                    while !sink.empty() && running.load(Ordering::SeqCst) {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                    sink.stop();
                });

                let meta_running = Arc::clone(&self.metadata_running);
                let meta_gen = Arc::clone(&self.metadata_gen);
                let metadata = Arc::clone(&self.current_metadata);

                std::thread::spawn(move || {
                    let client = match reqwest::blocking::Client::builder()
                        .timeout(Duration::from_secs(10))
                        .build() { Ok(c) => c, Err(_) => return };

                    let response = match client.get(&url).header("Icy-MetaData", "1")
                        .header("User-Agent", "ramp/0.1.0").send()
                    { Ok(r) => r, Err(_) => return };

                    let meta_interval = match response.headers().get("icy-metaint")
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.parse::<usize>().ok())
                    { Some(v) => v, None => return };

                    let mut stream = response;
                    let mut buf = Vec::new();
                    let gen = meta_gen.load(Ordering::SeqCst);

                    while meta_running.load(Ordering::SeqCst) {
                        let mut chunk = vec![0u8; 8192];
                        match stream.read(&mut chunk) {
                            Ok(0) => break,
                            Ok(n) => {
                                buf.extend_from_slice(&chunk[..n]);
                                while buf.len() >= meta_interval + 1 {
                                    let meta_len = buf[meta_interval] as usize * 16;
                                    let frame_sz = meta_interval + 1 + meta_len;
                                    if buf.len() < frame_sz { break; }
                                    buf.drain(..meta_interval);
                                    buf.drain(..1);
                                    if meta_len > 0 {
                                        let meta_data: Vec<u8> = buf.drain(..meta_len).collect();
                                        if let Ok(text) = String::from_utf8(meta_data) {
                                            if let Some(title) = extract_stream_title(&text) {
                                                if meta_gen.load(Ordering::SeqCst) == gen {
                                                    *metadata.lock().unwrap() = Some(title);
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Err(_) => break,
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                });
            }
        }
    }

    fn stop(&mut self) {
        self.flush();
        self.metadata_running.store(false, Ordering::SeqCst);
        if let Some(sink) = self.current_sink.take() { sink.stop(); }
        self.is_playing = false;
        *self.current_metadata.lock().unwrap() = None;
    }

    fn toggle_playback(&mut self) {
        if self.is_playing {
            self.action_tx.send(AppAction::Stop).ok();
        } else if let Some(ref s) = self.current_station.clone() {
            self.action_tx.send(AppAction::Play(s.clone())).ok();
        }
    }
}

impl eframe::App for RadioApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.process_actions();

        if !self.startup_done {
            self.startup_done = true;
            theme::apply(ui.ctx(), &self.current_theme);
            if let Some(saved) = Self::load_state() { self.search_query = saved.search_query; }
            self.load_pill();
        }

        let bl = self.blacklist.clone();
        let stations: Vec<(String, String, String, i32, String)> = self
            .stations.iter()
            .filter(|s| !bl.contains(&s.uuid))
            .map(|s| {
                let tag = s.tags.split(',').next().unwrap_or("").trim().to_string();
                (s.uuid.clone(), s.name.clone(), s.country.clone(), s.bitrate, tag)
            })
            .collect();

        let current_uuid = self.current_station.as_ref().map(|s| s.uuid.clone());
        let is_playing = self.is_playing;
        let metadata = self.current_metadata.lock().unwrap().clone();
        let action_tx = self.action_tx.clone();

        // ── Top panel: now playing + volume ──────────────────────────────
        egui::Panel::top("now_playing")
            .resizable(true)
            .frame(egui::Frame { fill: self.current_theme.panel, inner_margin: egui::Margin::symmetric(12, 10), ..Default::default() })
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    let label = if is_playing { "⏹" } else { "▶" };
                    let btn = ui.add(
                        egui::Button::new(RichText::new(label).color(Color32::WHITE).size(18.0))
                            .fill(if is_playing { self.current_theme.error } else { self.current_theme.accent })
                            .corner_radius(22)
                            .min_size(Vec2::new(44.0, 44.0)),
                    );
                    if btn.clicked() { self.toggle_playback(); }

                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        if let Some(ref s) = self.current_station {
                            ui.label(RichText::new(&s.name).family(theme::bold_font()).size(18.0).color(self.current_theme.text));

                            let mut desc = Vec::new();
                            if !s.tags.is_empty() { desc.push(s.tags.split(',').next().unwrap_or("").trim().to_string()); }
                            if !s.country.is_empty() { desc.push(s.country.clone()); }
                            if !s.codec.is_empty() { desc.push(s.codec.clone()); }
                            if s.bitrate > 0 { desc.push(format!("{}k", s.bitrate)); }
                            if !desc.is_empty() {
                                ui.label(RichText::new(desc.join(" · ")).size(13.0).color(self.current_theme.muted));
                            }

                            if let Some(ref meta) = metadata {
                                if !meta.is_empty() {
                                    ui.label(RichText::new(meta).size(13.0).color(self.current_theme.accent_hover));
                                }
                            }
                        } else {
                            ui.label(RichText::new("No station playing").size(16.0).color(self.current_theme.muted));
                        }
                    });
                });

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let mut vol = self.volume;
                    ui.add(egui::Slider::new(&mut vol, 0u8..=100).suffix("%"));
                    if vol != self.volume {
                        self.volume = vol;
                        if let Some(ref sink) = self.current_sink { sink.set_volume(vol as f32 / 100.0); }
                        if let Some(ref s) = self.current_station {
                            self.station_volumes.insert(s.uuid.clone(), vol);
                            self.save_volumes();
                        }
                    }
                });
            });

        // ── Central panel: filters + station list ────────────────────────
        egui::CentralPanel::default()
            .frame(egui::Frame { fill: self.current_theme.bg, inner_margin: egui::Margin::symmetric(12, 8), ..Default::default() })
            .show_inside(ui, |ui| {
                // Quick pills
                ui.horizontal(|ui| {
                    for (id, label) in &[("discover", "🎲  Discover"), ("trending", "🔥  Trending"), ("popular", "⭐  Popular"), ("favorites", "★  Favorites")] {
                        let selected = self.active_pill == *id;
                        if ui.add(egui::Button::new(RichText::new(*label).family(theme::bold_font()).color(self.current_theme.text).size(15.0))
                            .fill(if selected { self.current_theme.accent } else { self.current_theme.card })
                            .corner_radius(6).min_size(Vec2::new(0.0, 34.0)))
                            .clicked() {
                            action_tx.send(AppAction::Pill(id.to_string())).ok();
                        }
                    }
                });

                ui.add_space(6.0);

                // Search bar (live debounced)
                ui.horizontal(|ui| {
                    let resp = ui.add(egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Search stations…")
                        .desired_width(ui.available_width()));
                    if resp.changed() {
                        self.last_search_input = Instant::now();
                        self.pending_search = Some(self.search_query.clone());
                    }
                });

                ui.horizontal(|ui| {
                    let theme_name = self.themes.get(self.active_theme)
                        .map(|t| t.name.as_str())
                        .unwrap_or("unknown");
                    egui::ComboBox::from_id_salt("theme")
                        .selected_text(theme_name)
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            for (i, t) in self.themes.iter().enumerate() {
                                if ui.selectable_label(i == self.active_theme, &t.name).clicked() {
                                    self.active_theme = i;
                                    theme::apply(ui.ctx(), &self.current_theme);
                                }
                            }
                        });
                });

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // Station list
                if self.is_searching {
                    ui.add_space(20.0);
                    ui.vertical_centered(|ui| {
                        ui.add(egui::Spinner::new().size(24.0));
                        ui.label(RichText::new("Loading…").color(self.current_theme.muted).size(14.0));
                    });
                } else if stations.is_empty() {
                    ui.add_space(40.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new("🎙").size(42.0));
                        ui.add_space(8.0);
                        ui.label(RichText::new("Browse or search to discover stations").size(15.0).color(self.current_theme.muted));
                        ui.label(RichText::new("Try Discover for a random selection").size(13.0).color(self.current_theme.muted));
                    });
                } else {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                        for (i, (uuid, name, country, bitrate, tag)) in stations.iter().enumerate() {
                            let is_current = current_uuid.as_deref() == Some(uuid);
                            let is_starred = self.starred.contains(uuid);
                            let station = self.stations[i].clone();
                            let atx = action_tx.clone();

                            ui.push_id(&uuid, |ui| {
                                let (rect, response) = ui.allocate_exact_size(
                                    Vec2::new(ui.available_width(), 54.0),
                                    egui::Sense::click(),
                                );

                                if response.clicked() {
                                    if is_current { atx.send(AppAction::Stop).ok(); }
                                    else { atx.send(AppAction::Play(station.clone())).ok(); }
                                }

                                // context menu
                                let stream_url = station.stream_url.clone();
                                let uuid_for_menu = uuid.clone();
                                response.context_menu(|ui| {
                                    if is_starred {
                                        if ui.button("☆  Remove from Favorites").clicked() {
                                            self.starred.retain(|u| u != &uuid_for_menu);
                                            self.save_favorites();
                                            ui.close();
                                        }
                                    } else {
                                        if ui.button("★  Add to Favorites").clicked() {
                                            self.starred.push(uuid_for_menu.clone());
                                            self.save_favorites();
                                            ui.close();
                                        }
                                    }
                                    ui.separator();
                                    if ui.button("□  Copy Stream URL").clicked() {
                                        ui.ctx().copy_text(stream_url.clone());
                                        ui.close();
                                    }
                                });

                                if ui.is_rect_visible(rect) {
                                    let p = ui.painter();
                                    let fill = if is_current { self.current_theme.playing } else { self.current_theme.card };
                                    let stroke = if is_current { self.current_theme.border_playing } else { self.current_theme.border };
                                    p.rect_filled(rect, CornerRadius::same(6), fill);
                                    p.rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, stroke), StrokeKind::Inside);

                                    let inner = rect.shrink2(Vec2::new(10.0, 6.0));
                                    let btn_label = if is_current { "⏹" } else { "▶" };
                                    let btn_color = if is_current { self.current_theme.success } else { self.current_theme.accent };
                                    p.text(inner.left_center(), Align2::LEFT_CENTER,
                                        btn_label, egui::FontId::proportional(24.0), btn_color);

                                    let display_name = if is_starred {
                                        format!("★  {name}")
                                    } else {
                                        name.clone()
                                    };
                                    p.text(inner.left_center() + Vec2::new(32.0, -9.0), Align2::LEFT_CENTER,
                                        &display_name, egui::FontId::new(16.0, theme::bold_font()), self.current_theme.text);
                                    

                                    let mut parts = Vec::new();
                                    if *bitrate > 0 { parts.push(format!("{}k", bitrate)); }
                                    if !tag.is_empty() { parts.push(tag.clone()); }
                                    if !country.is_empty() { parts.push(country.clone()); }
                                    let info = parts.join("  ·  ");
                                    p.text(
                                        inner.left_center() + Vec2::new(32.0, 9.0),
                                        Align2::LEFT_CENTER,
                                        &info,
                                        egui::FontId::proportional(13.0),
                                        self.current_theme.muted,
                                    );
                                }
                            });
                            ui.add_space(3.0);
                        }
                    });

                    let atx = action_tx.clone();
                    ui.add_space(6.0);
                    if ui.add(
                        egui::Button::new(RichText::new("Load More Stations…").color(self.current_theme.text).size(13.0))
                            .fill(self.current_theme.card)
                            .corner_radius(6)
                            .min_size(Vec2::new(ui.available_width(), 36.0)),
                    ).clicked() {
                        atx.send(AppAction::LoadMore).ok();
                    }
                }
            });

        if is_playing || self.is_searching { ui.ctx().request_repaint_after(Duration::from_millis(33)); }
        else { ui.ctx().request_repaint_after(Duration::from_millis(250)); }
    }
}

// ── Helpers ──────────────────────────────────────────────────────────────

fn fetch_stations(client: &reqwest::blocking::Client, url: &str) -> Vec<StationItem> {
    match client.get(url).send() {
        Ok(resp) => match resp.json::<Vec<Station>>() {
            Ok(stations) => stations.into_iter()
                .filter(|s| s.lastcheckok != 0)
                .map(StationItem::from)
                .collect(),
            Err(_) => Vec::new(),
        },
        Err(_) => Vec::new(),
    }
}

fn url_encode(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            'A'..='Z' | 'a'..='z' | '0'..='9' | '-' | '_' | '.' | '~' => c.to_string(),
            ' ' => "%20".into(),
            _ => format!("%{:02X}", c as u8),
        })
        .collect()
}

fn extract_stream_title(data: &str) -> Option<String> {
    let marker = "StreamTitle='";
    let start = data.find(marker)?;
    let rest = &data[start + marker.len()..];
    let end = rest.find('\'')?;
    Some(rest[..end].to_string())
}

fn check_stream_online(url: &str) -> bool {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
    {
        Ok(c) => c,
        Err(_) => return true,
    };
    match client.head(url).send() {
        Ok(resp) => {
            let ok = resp.status().is_success();
            if !ok {
                log::warn!("HEAD check failed: {url} => {}", resp.status());
            }
            ok
        }
        Err(e) => {
            log::warn!("HEAD check error: {url} => {e}");
            true
        }
    }
}

fn verify_stations(stations: &[(String, String)]) -> Vec<String> {
    let client = match reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(4))
        .build()
    {
        Ok(c) => c,
        Err(_) => return Vec::new(),
    };

    let (tx, rx) = std::sync::mpsc::channel::<String>();

    std::thread::scope(|s| {
        for (uuid, url) in stations {
            let uuid = uuid.clone();
            let url = url.clone();
            let tx = tx.clone();
            let c = client.clone();
            s.spawn(move || {
                if let Ok(resp) = c.head(&url).send() {
                    if !resp.status().is_success() {
                        log::warn!("pre-verify dead: {url} => {}", resp.status());
                        tx.send(uuid).ok();
                    }
                }
            });
        }
        drop(tx);
    });

    rx.iter().collect()
}
