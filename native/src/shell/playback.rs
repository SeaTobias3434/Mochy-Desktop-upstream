// what's playing and what's next, picking a song, youtube's radio behind it, endless autoplay, the next song fetched early for gapless and crossfade, and what to do when a song won't play

use super::alert::{Alert, AlertAction};
use super::settings_prefs::{animated_covers_enabled, autoplay_enabled, canvas_high_quality, crossfade_secs, crossmix_enabled, high_quality_stream, pref_bool, pref_f32, yt_video_enabled};
use super::{LyricsState, Shell};
use crate::backend::Playable;
use mochy_core::library::PlayerSession;
use mochy_core::link::RemoteView;
use mochy_core::lyrics::models::{Lyrics, LyricsSync};
use mochy_core::youtube::models::{NextResult, SongItem, YTItem};
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, TryRecvError};

// pressing previous this far into a song starts it over instead of going back a song
const RESTART_AFTER: f64 = 3.0;

// repeat state: 0=off, 1=repeat one, 2=repeat all
pub(super) const REPEAT_OFF: u8 = 0;
pub(super) const REPEAT_ONE: u8 = 1;
pub(super) const REPEAT_ALL: u8 = 2;

fn next_repeat(mode: u8) -> u8 {
    match mode {
        REPEAT_OFF => REPEAT_ALL,
        REPEAT_ALL => REPEAT_ONE,
        _ => REPEAT_OFF,
    }
}

fn repeat_queue_index(index: usize, count: usize) -> Option<usize> {
    (index < count).then(|| if index + 1 < count { index + 1 } else { 0 })
}

fn remaining_index(index: usize, len: usize, wrap: bool, failed: impl Fn(usize) -> bool) -> Option<usize> {
    (index.saturating_add(1)..len).chain(0..if wrap { index.min(len) } else { 0 }).find(|&i| !failed(i))
}

fn tracks_share_album(current: &SongItem, next: &SongItem) -> bool {
    let (Some(a), Some(b)) = (&current.album, &next.album) else { return false };
    let (a_id, b_id) = (a.id.trim(), b.id.trim());
    if !a_id.is_empty() || !b_id.is_empty() {
        return a_id == b_id;
    }
    // Local tags often have no album ID. Requiring the artist avoids blending unrelated releases
    // into one group just because they have a title like "Greatest Hits".
    let (Some(left), Some(right)) = (current.artists.first(), next.artists.first()) else { return false };
    let (album, artist) = (a.name.trim(), left.name.trim());
    !album.is_empty() && album.eq_ignore_ascii_case(b.name.trim())
        && !artist.is_empty() && artist.eq_ignore_ascii_case(right.name.trim())
}

#[cfg(test)]
mod cutover_test;

#[cfg(test)]
mod repeat_tests {
    use super::*;

    #[test]
    fn cycles_in_android_order_and_wraps_only_at_the_end() {
        assert_eq!(next_repeat(REPEAT_OFF), REPEAT_ALL);
        assert_eq!(next_repeat(REPEAT_ALL), REPEAT_ONE);
        assert_eq!(next_repeat(REPEAT_ONE), REPEAT_OFF);
        assert_eq!(repeat_queue_index(0, 3), Some(1));
        assert_eq!(repeat_queue_index(1, 3), Some(2));
        assert_eq!(repeat_queue_index(2, 3), Some(0));
        assert_eq!(repeat_queue_index(0, 1), Some(0));
        assert_eq!(repeat_queue_index(0, 0), None);
    }

    #[test]
    fn recovery_visits_each_remaining_recording_once_in_queue_order() {
        let order = ["c", "a", "c", "b"];
        let mut failed = HashSet::from(["c"]);
        assert_eq!(remaining_index(2, 4, true, |i| failed.contains(order[i])), Some(3));
        failed.insert("b");
        assert_eq!(remaining_index(3, 4, false, |i| failed.contains(order[i])), None);
        assert_eq!(remaining_index(3, 4, true, |i| failed.contains(order[i])), Some(1));
        failed.insert("a");
        assert_eq!(remaining_index(1, 4, true, |i| failed.contains(order[i])), None);
    }

    #[test]
    fn recovery_routes_advance_and_stop_at_local_copy() {
        let routes = ["monochrome", "navidrome", "navidrome-secondary", "applemusic", "YouTube Music"];
        for (index, provider) in routes.iter().enumerate() {
            assert_eq!(crate::backend::following_route(provider), Some(index + 1));
        }
        assert_eq!(crate::backend::following_route("Downloads"), None);
        assert_eq!(crate::backend::following_route("unknown"), None);
    }

    #[tokio::test]
    async fn exhausted_session_keeps_shuffle_order_and_subsecond_position() {
        let song = |id: &str| serde_json::from_value::<SongItem>(serde_json::json!({
            "id": id, "title": "Fixture", "artists": [], "thumbnail": ""
        })).unwrap();
        let session = PlayerSession {
            queue: vec![song("b"), song("a")], index: 1, position: 0.75,
            title: None, exhausted: true, shuffle: true, unshuffled: Some(vec![song("a"), song("b")]),
        };
        let path = std::env::temp_dir().join(format!("mochy-recovery-session-{}.json", std::process::id()));
        let library = mochy_core::library::Library::open(path.clone());
        library.save_session(session.clone()).await.unwrap();
        drop(library);
        let restored = mochy_core::library::Library::open(path.clone()).get_session().await.unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(restored.queue, session.queue);
        assert_eq!(restored.unshuffled, session.unshuffled);
        assert!(restored.shuffle && restored.exhausted);
        assert_eq!((restored.index, restored.position), (1, 0.75));
        let old: PlayerSession = serde_json::from_value(serde_json::json!({"queue": [], "index": 0, "position": 0})).unwrap();
        assert!(!old.shuffle && old.unshuffled.is_none());
    }

    #[test]
    fn album_matching_uses_release_identity_and_supports_local_tags() {
        let song = |album: &str, id: &str, artist: &str| {
            serde_json::from_value::<SongItem>(serde_json::json!({
                "id": "track", "title": "Track", "thumbnail": "",
                "album": {"id": id, "name": album}, "artists": [{"name": artist}]
            })).unwrap()
        };
        let first = song("Live", "release-a", "Artist");
        assert!(tracks_share_album(&first, &song("Live", "release-a", "Guest")));
        assert!(!tracks_share_album(&first, &song("Live", "release-b", "Artist")));
        assert!(!tracks_share_album(&first, &song("Live", "", "Artist")));
        let local = song("Live", "", "Artist");
        assert!(tracks_share_album(&local, &song("live ", "", "artist")));
        assert!(!tracks_share_album(&local, &song("Live", "", "Someone else")));
        assert!(!tracks_share_album(&local, &song("", "", "Artist")));
        let mut missing = first.clone();
        missing.album = None;
        assert!(!tracks_share_album(&first, &missing));
    }
}

// the next song's stream is asked for this long before the current one ends (plus the crossfade)
const PREFETCH_LEAD: f64 = 30.0;

// autoplay keeps at least this many songs waiting after the one playing
const AUTOPLAY_AHEAD: usize = 3;

// autoplay gives up after this many answers in a row brought nothing new
const AUTOPLAY_MISSES: u8 = 3;

// a song still waiting on its link gets at least this long, since the backend gives up by itself a little sooner and says why
const LINK_WAIT_SECS: f32 = 40.0;

// a song that played this far proves the speaker and the connection work again
const PLAYING_AGAIN_SECS: f64 = 2.0;

// how often the queue and the playhead are written down while a song plays, for "Save last state"
const SESSION_SAVE_SECS: f32 = 10.0;

// youtube's radio for a song, and where its next page starts
#[derive(Clone, Default)]
pub(crate) struct Radio {
    pub seed: String,
    pub continuation: Option<String>,
}

#[derive(Default)]
enum Standby {
    #[default]
    Idle,
    Pending(u64),
    Ready(u64, Playable),
    Unavailable,
}

// what autoplay and the stream requests are waiting on
#[derive(Default)]
pub(crate) struct PlayQueue {
    #[cfg(windows)]
    pub(super) youtube: Option<crate::youtube_panel::Panel>,
    // song ids whose stream was asked for, the one to play now and the one fetched early to follow it
    now_request: u64,
    standby: Standby,
    #[cfg(test)]
    recovery_position: Option<f64>,
    next_request: u64,
    pub want_now: Option<String>,
    pub want_next: Option<String>,
    // the song the player has been handed to follow on by itself
    pub queued_id: Option<String>,
    crossmix_lyrics: HashMap<String, crate::audio::VocalLines>,
    pub radio: Option<Radio>,
    pub more_pending: bool,
    // the queue ran out while more were on their way, so the first new one plays as soon as it lands
    pub resume_on_more: bool,
    pub misses: u8,
    // where the playhead last moved and when, to notice a song that silently stopped
    pub stall: Option<(f64, f32)>,
    // songs that failed one after another, back to zero once one really plays
    failed_tracks: HashSet<(Option<String>, String)>,
    recovery_origin: Option<(usize, String, f64)>,
    exhausted: bool,
    // the song restored from last time and the second to start it from once its stream lands
    pub seek_on_load: Option<(String, f64)>,
    pub(super) seek_result: Option<Receiver<bool>>,
    pub handoff: Option<String>,
    pub handoff_staged: bool,
    pub handoff_error: Option<String>,
    pub handoff_finished: bool,
    pub handoff_seek: Option<(Receiver<bool>, bool)>,
    // what was last written down for "Save last state": song, index, queue length and paused, and when
    pub saved: Option<(String, usize, usize, bool)>,
    pub saved_at: f32,
}

impl Shell {
    // plays a song on its own (or sends it to the remote device when steering one), and youtube's radio fills the queue behind it once it arrives
    pub fn pick(&mut self, song: SongItem) {
        if let Some(name) = self.steering_remote_name() {
            self.backend.link_remote_play(vec![song], 0, 0.0, "replace", None);
            self.toast(format!("Playing on {name}."));
            return;
        }
        self.backend.next(&song.id);
        self.play.radio = Some(Radio { seed: song.id.clone(), continuation: None });
        self.play.more_pending = true;
        self.play.misses = 0;
        self.unshuffled = None;
        self.queue_source = None;
        self.queue = vec![song];
        self.play_index(0);
    }

    // the first song on the home page for snapshots and checks that want something playing, false when the feed has none
    pub fn pick_first(&mut self) -> bool {
        let crate::pages::home::Feed::Ready(page) = &self.home.feed else { return false };
        let first = page.sections.iter().flat_map(|s| s.items.iter()).find_map(|i| match i {
            YTItem::Song(s) => Some(s.clone()),
            _ => None,
        });
        match first {
            Some(song) => {
                self.pick(song);
                true
            }
            None => false,
        }
    }

    pub(super) fn play_collection(&mut self, songs: Vec<SongItem>, index: usize, source: Option<super::CollectionId>) {
        if songs.is_empty() {
            return;
        }
        self.play_list(songs, index);
        if self.steer.is_none() {
            self.queue_source = source;
        }
    }

    // plays a whole list from one of its songs (or hands it to the remote device when steering one)
    pub(crate) fn play_list(&mut self, songs: Vec<SongItem>, index: usize) {
        if songs.is_empty() {
            return;
        }
        if let Some(name) = self.steering_remote_name() {
            let idx = index.min(songs.len() - 1);
            self.backend.link_remote_play(songs, idx, 0.0, "replace", None);
            self.toast(format!("Playing on {name}."));
            return;
        }
        self.play_list_local(songs, index);
    }

    // plays a list directly on this computer (used locally and when a paired phone steers this computer)
    pub(crate) fn play_list_local(&mut self, songs: Vec<SongItem>, index: usize) {
        self.play_list_here(songs, index, None);
    }

    pub(crate) fn play_list_here(&mut self, songs: Vec<SongItem>, index: usize, transfer: Option<(String, bool)>) {
        if songs.is_empty() {
            return;
        }
        let keep_shuffle = pref_bool(&self.settings, &["playback", "persistentShuffle"], false);
        self.unshuffled = None;
        if !keep_shuffle {
            self.shuffle = false;
        }
        // a list carries its own order, and autoplay seeds a radio from its last song once it runs low
        self.play.radio = None;
        self.play.more_pending = false;
        self.play.misses = 0;
        self.queue_source = None;
        self.queue = songs;
        let transferring = transfer.is_some();
        self.start_index_with_handoff(index.min(self.queue.len() - 1), false, transfer);
        if !transferring && keep_shuffle && self.shuffle {
            self.unshuffled = Some(self.queue.clone());
            self.shuffle_rest();
        }
    }

    // the song menu's play next puts the song right after the one playing, in the shuffled order and the original one alike
    pub(crate) fn play_next(&mut self, song: SongItem) {
        // the steered phone's queue is the one on screen, so the song goes there
        if self.steer.is_some() {
            return self.backend.link_remote_play(vec![song], 0, 0.0, "next", None);
        }
        let at = (self.index + 1).min(self.queue.len());
        self.queue.insert(at, song.clone());
        if let Some(original) = self.unshuffled.as_mut() {
            original.push(song);
        }
    }

    pub(crate) fn add_to_queue(&mut self, song: SongItem) {
        if self.steer.is_some() {
            return self.backend.link_remote_play(vec![song], 0, 0.0, "queue", None);
        }
        self.queue.push(song.clone());
        if let Some(original) = self.unshuffled.as_mut() {
            original.push(song);
        }
    }

    // moves a song that's still to come to another spot after the playing one, and turning shuffle off still brings back the order it had
    pub(crate) fn move_in_queue(&mut self, from: usize, to: usize) {
        // the phone has no way to be told a new order, so its queue stays as it is
        if self.steer.is_some() {
            return;
        }
        let after = self.index + 1;
        if from == to || from < after || to < after || from >= self.queue.len() || to >= self.queue.len() {
            return;
        }
        let song = self.queue.remove(from);
        self.queue.insert(to, song);
    }

    // forgets what already played, so the playing song sits at the top
    pub(crate) fn clear_history(&mut self) {
        if self.index == 0 || self.steer.is_some() {
            return;
        }
        let played: Vec<SongItem> = self.queue.drain(..self.index).collect();
        self.index = 0;
        if let Some(original) = self.unshuffled.as_mut() {
            for song in &played {
                if let Some(spot) = original.iter().position(|s| s.id == song.id) {
                    original.remove(spot);
                }
            }
        }
    }

    // takes a song out of what plays, the playing one stays put, and a song already fetched to fade in is dropped by prefetch_next on its own
    pub(crate) fn remove_from_queue(&mut self, at: usize) {
        if let Some(steer) = self.steer.as_ref() {
            if let Some(spot) = steer.spot(at) {
                self.backend.link_remote_queue("remove", spot);
            }
            return;
        }
        if at >= self.queue.len() || at == self.index {
            return;
        }
        let gone = self.queue.remove(at);
        if at < self.index {
            self.index -= 1;
        }
        if let Some(original) = self.unshuffled.as_mut() {
            if let Some(spot) = original.iter().position(|s| s.id == gone.id) {
                original.remove(spot);
            }
        }
    }

    // youtube's radio for the playing song takes over everything after it, and the song itself plays on undisturbed
    pub(crate) fn start_radio(&mut self) {
        let Some(song) = self.current.clone() else { return };
        if self.steer.is_some() {
            return self.pick(song);
        }
        self.backend.next(&song.id);
        self.play.radio = Some(Radio { seed: song.id.clone(), continuation: None });
        self.play.more_pending = true;
        self.play.misses = 0;
        self.unshuffled = None;
        self.queue_source = None;
        self.queue = vec![song];
        self.index = 0;
    }

    // shuffles what's after the current song so it keeps playing, and turning it off puts the queue back in order
    pub(crate) fn set_shuffle(&mut self, on: bool) {
        if on == self.shuffle {
            return;
        }
        // the steered phone shuffles its own queue, and the button shows its answer
        if self.steer.is_some() {
            self.shuffle = on;
            return self.backend.link_remote_set("shuffle", serde_json::json!(on));
        }
        self.shuffle = on;
        self.play.saved = None;
        if on {
            self.unshuffled = Some(self.queue.clone());
            self.shuffle_rest();
        } else if let Some(original) = self.unshuffled.take() {
            let playing = self.current.as_ref().map(|s| s.id.clone());
            self.index = original.iter().position(|s| Some(&s.id) == playing.as_ref()).unwrap_or(0);
            self.queue = original;
        }
        self.push_player_mirror(true);
    }

    // the one song over and over or not, here or on the steered phone
    pub(crate) fn toggle_repeat(&mut self) {
        self.set_repeat(next_repeat(self.repeat));
    }

    pub(super) fn set_repeat(&mut self, repeat: u8) {
        self.repeat = repeat;
        if self.steer.is_some() {
            return self.backend.link_remote_set("repeat", serde_json::json!(self.repeat));
        }
        super::settings_prefs::set_pref(&mut self.settings, &["playback", "repeat"], serde_json::json!(repeat));
        self.backend.update_settings(self.settings.clone());
        self.push_player_mirror(true);
    }

    pub(super) fn shuffle_rest(&mut self) {
        if self.queue.len() <= self.index + 2 {
            return;
        }
        // a small xorshift seeded from the clock, nothing here needs better randomness than a shuffle button
        let mut seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0x9e37_79b9, |d| d.as_nanos() as u64) | 1;
        let rest = &mut self.queue[self.index + 1..];
        for i in (1..rest.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            rest.swap(i, (seed % (i as u64 + 1)) as usize);
        }
    }

    pub(crate) fn play_index(&mut self, index: usize) {
        self.start_index(index, false);
    }

    // fresh asks youtube for a new link instead of the one it gave last time, for a retry
    fn start_index(&mut self, index: usize, fresh: bool) {
        self.start_index_with_handoff(index, fresh, None);
    }

    fn start_index_with_handoff(&mut self, index: usize, fresh: bool, transfer: Option<(String, bool)>) {
        let Some(song) = self.queue.get(index).cloned() else { return };
        #[cfg(windows)]
        { self.play.youtube = None; }
        let tag = transfer.as_ref().map(|(token, _)| token.clone());
        self.play.handoff_staged = transfer.is_some_and(|(_, staged)| staged);
        self.play.handoff_error = None;
        self.play.handoff_finished = false;
        self.play.handoff_seek = None;
        self.player.mute_transfer(self.play.handoff_staged);
        if self.play.seek_on_load.as_ref().is_some_and(|(id, _)| *id != song.id) {
            self.play.seek_on_load = None;
        }
        if self.alert_song.take().is_some() {
            self.alert = None;
        }
        self.play.failed_tracks.clear();
        self.play.exhausted = false;
        self.play.recovery_origin = None;
        self.stream_meta = None;
        self.index = index;
        self.reported = None;
        self.play.stall = None;
        // a song already handed to the player for the crossfade starts straight from what it has
        let promoted = tag.is_none() && !fresh && self.play.queued_id.as_deref() == Some(song.id.as_str()) && self.player.play_queued();
        if promoted {
            self.stream_meta = self.queued_stream_meta.take();
        } else {
            self.player.stop();
            if tag.is_none() && !fresh && self.play.want_next.as_deref() == Some(song.id.as_str()) {
                self.play.now_request = self.play.next_request;
                // its stream is already on the way, so it plays as soon as it lands
                self.play.want_next = None;
            } else {
                self.play.now_request = self.backend.stream_for_handoff(&song, high_quality_stream(&self.settings), fresh, tag.clone());
            }
            self.play.want_now = Some(song.id.clone());
        }
        self.play.queued_id = None;
        self.begin_song(song);
        self.play.handoff = tag;
    }

    // everything that follows a new song, whether it was picked or the speaker moved on to it by itself
    fn begin_song(&mut self, song: SongItem) {
        self.play.standby = Standby::Idle;
        self.play.seek_result = None;
        self.play.handoff = None;
        self.translated_lyrics = None;
        // stop the old song's video decoders right away so background track skips never leave worker threads running
        if let Some(mut old) = self.canvas.take() {
            self.retired_images.extend(old.stop_and_take_textures());
        }
        if let Some(mut old) = self.yt_video.take() {
            self.retired_images.extend(old.stop_and_take_textures());
        }
        self.canvas_image = None;
        self.canvas_bg = None;
        self.yt_video_image = None;
        self.yt_ambient.reset();
        if self.hidden || self.restricted {
            // defer lyrics and video fetches until the window comes back so background playback stays tiny
            self.lyrics = LyricsState::Nothing;
            self.bg_media_pending = true;
        } else {
            self.bg_media_pending = false;
            self.backend.lyrics(song.clone(), crate::backend::LyricsPick::Usual);
            let hq = canvas_high_quality(&self.settings);
            if animated_covers_enabled(&self.settings) {
                self.backend.canvas(song.clone(), hq);
            }
            if yt_video_enabled(&self.settings) {
                self.backend.video_stream(song.clone(), hq);
            }
            self.lyrics = LyricsState::Finding;
        }
        self.lyrics_source = None;
        if let Some((done, started, heard)) = self.integrations.take_listen() {
            self.backend.record_listen(done, started, heard);
        }
        self.integrations.song_started(&song, self.clock_at);
        self.backend.record_play(song.clone(), self.integrations.started_ms());
        self.current = Some(song);
        self.push_player_mirror(true);
    }

    pub fn toggle_play(&mut self) {
        if self.steered().is_some() {
            return self.backend.link_remote_command("toggle", None);
        }
        if self.playing() {
            self.pause_playback();
        } else {
            self.resume_or_retry();
        }
    }

    // starts playback without ever pausing it, for media keys and mpris, here or on the steered phone
    pub fn resume_or_retry(&mut self) {
        if let Some(playing) = self.steered().map(|r| r.playing) {
            if !playing {
                self.backend.link_remote_command("toggle", None);
            }
            return;
        }
        if self.current.is_none() {
            return;
        }
        // after a song failed or stopped nothing is loaded, so play tries it again
        #[cfg(windows)]
        if let Some(panel) = &mut self.play.youtube {
            panel.pause(false);
            return;
        }
        if !self.player.has_song() && self.play.want_now.is_none() {
            self.start_index(self.index, true);
            return;
        }
        if self.player.paused() {
            self.player.set_paused(false);
            self.push_player_mirror(true);
        }
    }

    // pauses without ever starting playback, for media keys and mpris, here or on the steered phone
    pub fn pause_playback(&mut self) {
        if let Some(playing) = self.steered().map(|r| r.playing) {
            if playing {
                self.backend.link_remote_command("toggle", None);
            }
            return;
        }
        #[cfg(windows)]
        if let Some(panel) = &mut self.play.youtube {
            panel.pause(true);
            return;
        }
        if self.current.is_none() || self.player.paused() {
            return;
        }
        self.player.set_paused(true);
        self.push_player_mirror(true);
    }

    // unloads the song but keeps the queue, so play starts it again from the top, and a steered phone only pauses
    pub fn stop_playback(&mut self) {
        if self.steered().is_some() {
            return self.pause_playback();
        }
        if self.current.is_none() && !self.player.has_song() && self.play.want_now.is_none() {
            return;
        }
        #[cfg(windows)]
        if self.play.youtube.take().is_some() { self.stream_meta = None; }
        self.player.stop();
        self.play.standby = Standby::Idle;
        self.play.want_now = None;
        self.play.want_next = None;
        self.play.queued_id = None;
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.clear_mpris_seek_hold();
        self.push_player_mirror(true);
    }

    // whether next has somewhere to go, a later song in the queue or radio filling in after the last one
    #[cfg(any(target_os = "linux", target_os = "macos", windows))]
    pub fn can_go_next(&self) -> bool {
        self.index + 1 < self.queue.len() || self.repeat == REPEAT_ALL || self.autoplay_here()
    }

    fn autoplay_here(&self) -> bool {
        self.repeat != REPEAT_ALL
            && autoplay_enabled(&self.settings)
            && self.current.as_ref().is_some_and(|song| song.source.as_deref() != Some(crate::downloads::SOURCE))
    }

    pub fn next(&mut self) {
        if self.steered().is_some() {
            return self.backend.link_remote_command("next", None);
        }
        if self.index + 1 < self.queue.len() {
            self.play_index(self.index + 1);
        } else if self.repeat == REPEAT_ALL {
            // Wrap to first song in queue
            self.play_index(0);
        } else if self.autoplay_here() {
            self.play.resume_on_more = true;
            self.ask_more();
        }
    }

    pub fn previous(&mut self) {
        if self.steered().is_some() {
            return self.backend.link_remote_command("previous", None);
        }
        if self.position() > RESTART_AFTER || self.index == 0 {
            self.seek_here(0.0);
        } else {
            self.play_index(self.index - 1);
        }
    }

    pub fn playing(&self) -> bool {
        if let Some(remote) = self.steered() {
            return remote.playing;
        }
        #[cfg(windows)]
        if let Some(panel) = &self.play.youtube { return panel.playing; }
        self.current.is_some() && !self.player.paused() && (self.player.has_song() || self.play.want_now.is_some())
    }

    // a song picked here is still on its way, and never after a stop or while a phone is steered, or the pill would redraw every frame forever
    pub(crate) fn buffering(&self) -> bool {
        #[cfg(windows)]
        if let Some(panel) = &self.play.youtube { return panel.buffering; }
        if self.current.is_none() || self.steered().is_some() || self.player.error().is_some() {
            return false;
        }
        self.player.buffering() || (!self.player.has_song() && self.play.want_now.is_some())
    }

    // the phone this computer steers, while the player shows it
    pub(crate) fn steered(&self) -> Option<&RemoteView> {
        self.steer.as_ref()?;
        self.link_state.as_ref()?.remote.as_ref()
    }

    // where the song the player shows has got to, this computer's or the steered phone's
    pub(crate) fn position(&self) -> f64 {
        #[cfg(windows)]
        if let Some(panel) = &self.play.youtube { return panel.position; }
        if let Some(at) = self.restored_at() {
            return at;
        }
        self.steered().map_or_else(|| self.player.position(), super::steer::position)
    }

    pub(crate) fn duration(&self) -> f64 {
        #[cfg(windows)]
        if let Some(panel) = &self.play.youtube { return panel.duration; }
        if self.restored_at().is_some() {
            return self.current.as_ref().and_then(|s| s.duration).map_or(0.0, |d| d as f64);
        }
        self.steered().map_or_else(|| self.player.duration(), |r| r.duration)
    }

    pub(crate) fn seek(&mut self, to: f64) {
        if self.steered().is_some() {
            return self.backend.link_remote_command("seek", Some(to));
        }
        self.seek_here(to);
    }

    // moves this computer's own player, kept inside the song, and tells mpris so its clock jumps too
    pub(crate) fn seek_here(&mut self, to: f64) {
        #[cfg(windows)]
        if let Some(panel) = &mut self.play.youtube {
            panel.seek(if panel.duration > 0.0 { to.min(panel.duration) } else { to });
            return;
        }
        let dur = self.player.duration();
        let target = if dur > 0.0 { to.clamp(0.0, dur) } else { to.max(0.0) };
        self.play.seek_result = Some(self.player.seek_confirmed(target));
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        self.note_mpris_seek(target);
    }

    // a click on a queue row plays that song, here or on the steered phone
    pub(crate) fn play_queued(&mut self, row: usize) {
        match self.steer.as_ref() {
            Some(steer) => {
                if let Some(spot) = steer.spot(row) {
                    self.backend.link_remote_queue("jump", spot);
                }
            }
            None => self.play_index(row),
        }
    }

    pub(crate) fn accept_stream(&mut self, request_id: u64, song_id: String, handoff: Option<String>, result: Result<Playable, String>) {
        if matches!(self.play.standby, Standby::Pending(id) if id == request_id) {
            self.play.standby = Standby::Unavailable;
            if let (Ok(backup), Some(primary)) = (result, self.player.incomplete_stream()) {
                primary.set_standby(&backup.buffer);
                self.play.standby = Standby::Ready(request_id, backup);
            }
            return;
        }
        let expected = self.play.handoff.as_ref().filter(|_| !self.play.handoff_finished);
        if handoff.as_ref() != expected && (handoff.is_some() || self.play.want_now.as_deref() == Some(song_id.as_str())) {
            return;
        }
        let listed = |shell: &Shell| shell.queue.iter().find(|s| s.id == song_id).and_then(|s| s.duration).map(|d| d as f64);
        if request_id == self.play.now_request && self.play.want_now.as_deref() == Some(song_id.as_str()) {
            self.play.want_now = None;
            match result {
                Ok(song) => {
                    let loudness = self.settings.normalize_volume.then_some(song.loudness_db).flatten();
                    let duration = song.duration.or(listed(self)).unwrap_or(0.0);
                    self.play.standby = Standby::Idle;
                    self.stream_meta = Some(song.meta);
                    let at = self.play.seek_on_load.take_if(|(id, _)| *id == song_id).map_or(0.0, |(_, at)| at);
                    self.player.load_at(song.buffer, duration, loudness, at);
                    self.apply_crossmix_lyrics(&song_id, false);
                    // the stall clock starts over now the song is here, so the wait for its link isn't counted twice
                    self.play.stall = None;
                }
                Err(message) if handoff.is_some() => {
                    self.play.handoff_error = Some(message);
                    self.push_player_mirror(true);
                }
                Err(message) => self.playback_failed(message),
            }
            return;
        }
        if request_id == self.play.next_request && self.play.want_next.as_deref() == Some(song_id.as_str()) {
            self.play.want_next = None;
            let next = self.queue.get(self.index + 1).filter(|s| s.id == song_id);
            if let (Ok(song), Some(next), true) = (result, next, self.repeat == REPEAT_OFF && !self.sleep_timer.is_end_of_song()) {
                let loudness = if self.settings.normalize_volume { song.loudness_db } else { None };
                let duration = song.duration.or(listed(self)).unwrap_or(0.0);
                self.queued_stream_meta = Some(song.meta);
                let same_album = self.current.as_ref().is_some_and(|current| tracks_share_album(current, next));
                self.player.queue_next(song.buffer, duration, loudness, same_album);
                self.apply_crossmix_lyrics(&song_id, true);
                self.play.queued_id = Some(song_id);
            }
        }
    }

    pub(super) fn cache_crossmix_lyrics(&mut self, song_id: &str, lyrics: Option<&Lyrics>) {
        let current = self.current.as_ref().is_some_and(|song| song.id == song_id);
        let next = self.queue.get(self.index + 1).is_some_and(|song| song.id == song_id);
        if !current && !next {
            return;
        }
        let current_id = self.current.as_ref().map(|song| song.id.as_str());
        let next_id = self.queue.get(self.index + 1).map(|song| song.id.as_str());
        self.play.crossmix_lyrics.retain(|id, _| [current_id, next_id].contains(&Some(id.as_str())));
        let mut spans = Vec::new();
        if let Some(lyrics) = lyrics.filter(|lyrics| lyrics.sync != LyricsSync::Plain) {
            for (index, line) in lyrics.lines.iter().enumerate().filter(|(_, line)| !line.text.trim().is_empty()) {
                let next = lyrics.lines.get(index + 1).map(|next| next.time);
                let end = line.end.or_else(|| line.words.last().map(|word| word.end))
                    .or(next).unwrap_or(line.time + 4.0).min(line.time + 8.0);
                if line.time.is_finite() && end.is_finite() && end > line.time {
                    spans.push((line.time, end));
                }
            }
        }
        self.play.crossmix_lyrics.insert(song_id.into(), spans.into());
        if current && self.play.want_now.is_none() {
            self.apply_crossmix_lyrics(song_id, false);
        }
        if self.play.queued_id.as_deref() == Some(song_id) {
            self.apply_crossmix_lyrics(song_id, true);
        }
    }

    fn apply_crossmix_lyrics(&mut self, song_id: &str, queued: bool) {
        if let Some(lines) = self.play.crossmix_lyrics.get(song_id) {
            let offset = self.settings.lyrics_offset_ms
                .saturating_add(self.lyrics_offsets.get(song_id).copied().unwrap_or(0)) as f64 / 1000.0;
            let shifted = lines.iter().filter_map(|&(start, end)| {
                (end > offset).then_some(((start - offset).max(0.0), end - offset))
            }).collect();
            self.player.set_vocal_lines(queued, shifted);
        }
    }

    // the radio only replaces a queue that's still just the one song it was asked for
    pub(crate) fn accept_next(&mut self, song_id: String, result: Result<NextResult, String>) {
        self.play.more_pending = false;
        let Ok(next) = result else { return };
        if self.play.exhausted || self.queue.len() != 1 || self.queue[0].id != song_id || next.items.len() < 2 {
            return;
        }
        self.play.radio = Some(Radio { seed: song_id.clone(), continuation: next.continuation.clone() });
        let playing = next.items.iter().find(|s| s.id == song_id)
            .or_else(|| next.current_index.and_then(|i| next.items.get(i)))
            .map(|s| s.id.clone());
        let mut known = HashSet::new();
        self.queue_source = None;
        self.queue = next.items.into_iter().filter(|s| known.insert(s.id.clone())).collect();
        self.index = self.queue.iter().position(|s| Some(&s.id) == playing.as_ref()).unwrap_or(0);
        if self.shuffle {
            self.unshuffled = Some(self.queue.clone());
            self.shuffle_rest();
        }
    }

    // more songs for autoplay, only ones not already in the queue go on the end
    pub(crate) fn accept_more(&mut self, seed: String, result: Result<NextResult, String>) {
        self.play.more_pending = false;
        let resume = std::mem::take(&mut self.play.resume_on_more);
        // The mode can change while the recommendations are being fetched.
        if self.play.exhausted || !self.autoplay_here() {
            return;
        }
        let next = match result {
            Ok(next) => next,
            Err(_) => {
                self.play.misses += 1;
                if resume {
                    self.player.set_paused(true);
                }
                return;
            }
        };
        let mut known: HashSet<String> = self.queue.iter().map(|s| s.id.clone()).collect();
        let fresh: Vec<SongItem> = next.items.into_iter().filter(|s| known.insert(s.id.clone())).collect();
        // a radio page that ran dry makes the next ask start a new radio from the queue's last song
        self.play.radio = next.continuation.map(|c| Radio { seed, continuation: Some(c) });
        if fresh.is_empty() {
            self.play.misses += 1;
            if resume && self.play.misses < AUTOPLAY_MISSES {
                self.play.resume_on_more = true;
                self.ask_more();
            }
            return;
        }
        self.play.misses = 0;
        if let Some(original) = self.unshuffled.as_mut() {
            original.extend(fresh.iter().cloned());
        }
        self.queue.extend(fresh);
        if resume && self.index + 1 < self.queue.len() {
            self.play_index(self.index + 1);
        }
    }

    fn ask_more(&mut self) {
        if self.play.more_pending || self.play.misses >= AUTOPLAY_MISSES {
            return;
        }
        let (seed, continuation) = match &self.play.radio {
            Some(Radio { seed, continuation: Some(c) }) => (seed.clone(), Some(c.clone())),
            // a phone's file or one on this computer has no youtube radio, so the last youtube song in the queue seeds it
            _ => match self.queue.iter().rev().find(|s| s.source.is_none()) {
                Some(last) => (last.id.clone(), None),
                None => return,
            },
        };
        self.play.more_pending = true;
        self.backend.more(&seed, continuation);
    }

    // the audio clock moves in callback sized steps, so this one runs on the frame clock and leans gently toward it and the lyrics' sweep never stutters
    pub(crate) fn tick_clock(&mut self, now: f32) {
        let heard = self.position();
        let guess = if self.playing() { self.clock + (now - self.clock_at).clamp(0.0, 0.1) as f64 } else { heard };
        self.clock = if (guess - heard).abs() > 0.15 { heard } else { guess + (heard - guess) * 0.08 };
        self.clock_at = now;
    }

    // per-song lyrics timing offset in milliseconds, saved beside the song in the library
    pub(crate) fn song_lyrics_offset_ms(&self) -> i32 {
        self.current.as_ref().and_then(|s| self.lyrics_offsets.get(&s.id).copied()).unwrap_or(0)
    }

    // combined global + per-song lyrics timing offset in milliseconds (positive advances lyrics earlier)
    pub(crate) fn lyrics_offset_ms(&self) -> i32 {
        self.settings.lyrics_offset_ms.saturating_add(self.song_lyrics_offset_ms())
    }

    // the playhead the lyrics view highlights at, shifted by the active timing offset
    pub(crate) fn lyrics_clock(&self) -> f64 {
        (self.clock + self.lyrics_offset_ms() as f64 / 1000.0).max(0.0)
    }

    // seeking by tapping a lyric line undoes the offset so the song lands right on that line
    pub(crate) fn seek_to_lyric(&mut self, lyric_time: f64) {
        self.seek((lyric_time - self.lyrics_offset_ms() as f64 / 1000.0).max(0.0));
    }

    // nudges the current song's lyrics offset by delta_ms, or resets it to 0 when none
    pub(crate) fn adjust_lyrics_offset(&mut self, delta_ms: Option<i32>) {
        let Some(song_id) = self.current.as_ref().map(|s| s.id.clone()) else { return };
        let next = match delta_ms {
            Some(delta) => self.song_lyrics_offset_ms().saturating_add(delta).clamp(-15_000, 15_000),
            None => 0,
        };
        if next == 0 {
            self.lyrics_offsets.remove(&song_id);
        } else {
            self.lyrics_offsets.insert(song_id.clone(), next);
        }
        self.backend.set_lyrics_offset(song_id, next);
    }

    // the player's news since the last frame, a song that finished, moved on by itself or couldn't play, and it runs while the window is hidden too
    pub(crate) fn tick_playback(&mut self, now: f32) {
        self.player.keep_output_alive();
        if let Some(result) = self.play.seek_result.as_ref().map(Receiver::try_recv) {
            if !matches!(result, Err(TryRecvError::Empty)) {
                self.play.seek_result = None;
                if result == Ok(true) {
                    // A paused playhead stays still after the seek, so Link needs an explicit update.
                    self.push_player_mirror(true);
                }
            }
        }
        if self.play.handoff.is_some() && !self.play.handoff_finished {
            if let Some((positioned, playing)) = &self.play.handoff_seek {
                match positioned.try_recv() {
                    Ok(true) => {
                        let playing = *playing;
                        self.play.handoff_seek = None;
                        self.play.handoff_staged = false;
                        self.play.handoff_finished = true;
                        self.player.mute_transfer(false);
                        self.player.set_paused(!playing);
                        self.push_player_mirror(true);
                    }
                    Ok(false) | Err(TryRecvError::Disconnected) => {
                        self.play.handoff_seek = None;
                        self.play.handoff_error = Some("Couldn't seek to the transferred position.".into());
                        self.push_player_mirror(true);
                    }
                    Err(TryRecvError::Empty) => {}
                }
            }
            if self.play.handoff_error.is_none() {
                if let Some(error) = self.player.error() {
                    self.play.handoff_error = Some(error);
                    self.push_player_mirror(true);
                }
            }
            return;
        }
        self.keep_session(now);
        if self.sleep_timer.tick() {
            if self.steered().is_some() {
                self.backend.link_remote_command("pause", None);
            } else {
                self.pause_playback();
            }
            self.toast("Sleep timer finished. Playback paused.".into());
        }
        // the steered phone plays and scrobbles for itself, and nothing here is playing meanwhile
        if self.steer.is_some() {
            return;
        }
        if self.play.exhausted { return; }
        #[cfg(windows)]
        if self.play.youtube.is_some() {
            self.tick_youtube(now);
            return;
        }
        self.apply_transition();
        if let Some(message) = self.player.error().filter(|_| self.play.want_now.is_none()) {
            if self.reported.as_deref() != Some(message.as_str()) {
                self.reported = Some(message.clone());
                self.playback_failed(message);
            }
            return;
        }
        // Each resolver has a bounded request timeout. Let it finish the source list.
        if self.play.want_now.is_some() { return; }
        if self.player.take_switched() {
            // the crossfade (or a gapless join) carried the sound into the queued song
            let at = self.play.queued_id.take().and_then(|q| self.queue.iter().skip(self.index + 1).position(|s| s.id == q).map(|p| self.index + 1 + p));
            if let Some(at) = at {
                self.index = at;
                self.reported = None;
                self.play.stall = None;
                if let Some(meta) = self.queued_stream_meta.take() {
                    self.stream_meta = Some(meta);
                }
                if let Some(song) = self.queue.get(at).cloned() {
                    self.begin_song(song);
                }
            }
        }
        if self.player.take_ended() {
            self.finish_track();
        }
        self.prepare_standby();
        self.prefetch_next();
        self.keep_queue_full();
        self.watch_stall(now);
        if self.player.has_song() && self.player.position() > PLAYING_AGAIN_SECS {
            self.play.failed_tracks.clear();
            self.play.recovery_origin = None;
        }
        let (position, duration, playing) = (self.player.position(), self.player.duration(), self.playing());
        self.integrations.tick(&self.backend, &self.settings, self.current.as_ref(), position, duration, playing, now);
    }

    fn finish_track(&mut self) {
        if self.sleep_timer.take_end_of_song() {
            self.player.set_paused(true);
            self.push_player_mirror(true);
            self.toast("Sleep timer paused playback.".into());
        } else if self.repeat == REPEAT_ONE {
            // Restart the current song by re-streaming it (seek doesn't work on all streams)
            if let Some(song) = self.current.clone() {
                self.play.want_now = Some(song.id.clone());
                self.play.now_request = self.backend.stream(&song, high_quality_stream(&self.settings), false);
            }
        } else if self.repeat == REPEAT_ALL {
            if let Some(index) = repeat_queue_index(self.index, self.queue.len()) {
                self.play_index(index);
            }
        } else if self.index + 1 < self.queue.len() {
            self.next();
        } else {
            // The decoder drained the last track. Radio may have no seed
            // (local-only queue) or no retries left. Never treat EOF as a
            // stalled stream. accept_more starts a fresh track if available.
            self.player.set_paused(true);
            self.play.stall = None;
            self.play.resume_on_more = false;
            if self.autoplay_here() {
                self.ask_more();
                self.play.resume_on_more = self.play.more_pending;
            }
        }
    }

    #[cfg(windows)]
    fn tick_youtube(&mut self, now: f32) {
        use crate::youtube_panel::ResultState;
        let Some(panel) = &mut self.play.youtube else { return };
        let (state, volume) = panel.poll(self.player.volume());
        if let Some(level) = volume { self.player.set_volume(level); }
        match state {
            ResultState::Active => {
                let (at, length, playing) = (panel.position, panel.duration, panel.playing);
                self.integrations.tick(&self.backend, &self.settings, self.current.as_ref(), at, length, playing, now);
                self.keep_queue_full();
            }
            ResultState::Ended => {
                self.play.youtube = None;
                self.stream_meta = None;
                self.finish_track();
            }
            ResultState::Closed | ResultState::Failed => {
                let at = panel.position;
                self.play.youtube = None;
                self.stream_meta = None;
                self.play.seek_on_load = self.current.as_ref().map(|s| (s.id.clone(), at));
                self.play.exhausted = true;
                if matches!(state, ResultState::Failed) {
                    self.alert_song = Some(self.index);
                    self.alert = Some(Alert::problem("YouTube", "No se pudo reproducir esta canción en YouTube.",
                        vec![AlertAction::Retry, AlertAction::Skip, AlertAction::Dismiss]));
                }
            }
        }
    }

    #[cfg(windows)]
    fn start_youtube(&mut self) -> bool {
        let Some(song) = self.current.as_ref() else { return false };
        let Some(panel) = crate::youtube_panel::Panel::open(&song.id, self.position(),
            song.duration.unwrap_or_default() as f64, self.player.volume(), self.wake.clone()) else { return false };
        self.stream_meta = Some(crate::backend::StreamMeta {
            provider: "YouTube".into(), media_id: song.id.clone(), ..Default::default()
        });
        self.play.seek_on_load = None;
        self.play.saved = None;
        self.play.exhausted = false;
        self.play.failed_tracks.clear();
        self.play.recovery_origin = None;
        self.play.youtube = Some(panel);
        self.push_player_mirror(true);
        true
    }

    pub(super) fn apply_transition(&self) {
        let seconds = if self.repeat == REPEAT_OFF && !self.sleep_timer.is_end_of_song() {
            crossfade_secs(&self.settings)
        } else {
            0.0
        };
        let crossmix = crossmix_enabled(&self.settings);
        let style = super::settings_prefs::pref_str(&self.settings, super::settings_prefs::CROSSMIX_STYLE, "");
        let style = crate::audio::CrossmixStyle::ALL.into_iter().find(|choice| choice.name() == style);
        self.player.set_crossmix_style(style);
        self.player.set_crossmix_options(super::settings_prefs::crossmix_options(&self.settings));
        let seconds = if seconds > 0.0 && crossmix {
            crate::audio::AUTO_ANALYSIS_LEAD_SECONDS
        } else { seconds };
        self.player.set_transition(seconds, crossmix);
    }

    // Only keep one fallback for the active module stream.
    fn prepare_standby(&mut self) {
        if self.player.incomplete_stream().is_none() {
            self.play.standby = Standby::Idle;
            return;
        }
        if !self.playing() || matches!(self.play.standby, Standby::Pending(_)) {
            return;
        }
        let Some(song) = self.current.as_ref().filter(|s| crate::backend::can_prepare_backup(s)) else { return };
        let Some(meta) = self.stream_meta.as_ref() else { return };
        if meta.media_id != song.id { return; }
        if meta.provider == "YouTube Music" || !self.player.has_played_samples() || !matches!(self.play.standby, Standby::Idle) {
            return;
        }
        let Some(route) = crate::backend::following_route(&meta.provider) else { return };
        self.play.standby = Standby::Pending(self.backend.stream_from_route(song, high_quality_stream(&self.settings), false, None, route));
    }

    fn prefetch_next(&mut self) {
        let next_song = self.queue.get(self.index + 1).cloned();
        let next = next_song.as_ref().map(|s| s.id.clone());
        if self.play.queued_id.is_some() && (self.repeat != REPEAT_OFF || self.sleep_timer.is_end_of_song() || self.play.queued_id != next) {
            self.player.unqueue();
            self.play.queued_id = None;
            self.queued_stream_meta = None;
        }
        let Some(next) = next else { return };
        if self.repeat != REPEAT_OFF || self.sleep_timer.is_end_of_song() || self.current.is_none() || self.steering_remote_name().is_some() {
            return;
        }
        if self.play.queued_id.is_some() || self.play.want_next.is_some() || self.play.want_now.is_some() || !self.player.has_song() {
            return;
        }
        let (position, duration) = (self.player.position(), self.player.duration());
        if duration <= 0.0 || duration - position > PREFETCH_LEAD + self.player.crossfade() as f64 {
            return;
        }
        self.play.want_next = Some(next.clone());
        if let Some(song) = next_song {
            if crossmix_enabled(&self.settings) {
                let current = self.current.as_ref();
                self.play.crossmix_lyrics.retain(|id, _| *id == next || current.is_some_and(|track| track.id == *id));
                if !self.play.crossmix_lyrics.contains_key(&next) {
                    self.backend.lyrics(song.clone(), crate::backend::LyricsPick::Usual);
                }
                if let Some(current) = current.filter(|_| matches!(self.lyrics, LyricsState::Nothing)) {
                    self.backend.lyrics(current.clone(), crate::backend::LyricsPick::Usual);
                    self.lyrics = LyricsState::Finding;
                }
            }
            self.play.next_request = self.backend.stream(&song, high_quality_stream(&self.settings), false);
        }
    }

    fn keep_queue_full(&mut self) {
        if !self.autoplay_here() || self.steering_remote_name().is_some() {
            return;
        }
        if self.queue.len() > self.index + AUTOPLAY_AHEAD {
            return;
        }
        self.ask_more();
    }

    // a song that's meant to be playing but hasn't moved for the skip timeout counts as failed
    fn watch_stall(&mut self, now: f32) {
        // a song waiting on the sound output after a switch has its own retries, so it isn't skipped as a stuck download
        if !self.playing() || self.player.error().is_some() || self.player.output_stalled() || self.player.speaker_idle() {
            self.play.stall = None;
            return;
        }
        let timeout = pref_f32(&self.settings, &["playback", "skipTimeoutSecs"], 12.0).clamp(5.0, 60.0);
        // without this a slow answer from youtube got the song skipped before the backend could even say why
        let timeout = if self.player.has_song() { timeout } else { timeout.max(LINK_WAIT_SECS) };
        let at = self.player.position();
        match self.play.stall {
            Some((was, since)) if (at - was).abs() < 0.01 => {
                if now - since > timeout {
                    self.play.stall = None;
                    let message = if at < 0.5 { "This song took too long to start." } else { "This song stopped loading partway through." };
                    self.playback_failed(message.into());
                }
            }
            _ => self.play.stall = Some((at, now)),
        }
    }

    // a song that couldn't play, the popup says so and the next song starts, unless people asked otherwise or the last few failed too
    pub(crate) fn playback_failed(&mut self, message: String) {
        let (title, song_id) = self.current.as_ref().map_or_else(|| (crate::i18n::tr_str("This song").to_string(), String::new()), |s| (s.title.clone(), s.id.clone()));
        crate::diag::log(&format!("couldn't play {song_id}: {message}"));
        let at = self.position();
        self.player.stop();
        self.play.want_now = None;
        self.play.want_next = None;
        self.play.queued_id = None;
        self.play.resume_on_more = false;
        self.play.stall = None;
        self.play.seek_on_load = Some((song_id.clone(), at));
        #[cfg(test)]
        {
            self.play.recovery_position = Some(at);
            self.player.clear_resumed_pcm();
        }
        let denied = message == crate::backend::YOUTUBE_DENIED;
        let scan_queue = !denied && !is_output_error(&message) && !pref_bool(&self.settings, &["playback", "disableAutoSkip"], false);
        if !is_output_error(&message) {
            let next_route = self.stream_meta.take().and_then(|meta| crate::backend::following_route(&meta.provider));
            if let (Some(route), Some(song)) = (next_route, self.current.as_ref()) {
                self.reported = None;
                self.play.want_now = Some(song.id.clone());
                match std::mem::take(&mut self.play.standby) {
                    Standby::Ready(request, backup) if !backup.buffer.failed() && backup.meta.media_id == song.id => {
                        self.play.now_request = request;
                        self.accept_stream(request, song_id, None, Ok(backup));
                    }
                    Standby::Pending(request) => self.play.now_request = request,
                    _ => {
                        self.play.now_request = self.backend.stream_from_route(song, high_quality_stream(&self.settings), true, None, route);
                    }
                }
                return;
            }
            let origin = self.play.recovery_origin.take().unwrap_or((self.index, song_id, at));
            if scan_queue {
                let mut failed = std::mem::take(&mut self.play.failed_tracks);
                if let Some(song) = self.current.as_ref() {
                    failed.insert((song.source.clone(), song.id.clone()));
                }
                let next = remaining_index(self.index, self.queue.len(), self.repeat == REPEAT_ALL, |i| {
                    let s = &self.queue[i];
                    failed.contains(&(s.source.clone(), s.id.clone()))
                });
                if let Some(index) = next {
                    self.play.seek_on_load = None;
                    self.play_index(index);
                    self.play.failed_tracks = failed;
                    self.play.recovery_origin = Some(origin);
                    return;
                }
                if self.queue.get(origin.0).is_some_and(|s| s.id == origin.1) {
                    self.index = origin.0;
                    self.current = self.queue.get(self.index).cloned();
                    self.play.seek_on_load = Some((origin.1, origin.2));
                }
            }
        }
        #[cfg(windows)]
        if denied && self.start_youtube() { return; }
        self.play.exhausted = true;
        self.play.saved = None;
        self.keep_session(self.clock_at);
        self.push_player_mirror(true);
        self.alert_song = Some(self.index);
        self.alert = Some(if denied {
            Alert::problem(title, message, vec![AlertAction::Dismiss, AlertAction::Retry, AlertAction::YouTubeMusic])
        } else if scan_queue {
            Alert::problem("No available tracks", format!("{message} Playback stopped. Press Play to try again."), vec![AlertAction::Retry, AlertAction::Dismiss])
        } else {
            Alert::problem(format!("Couldn't play “{title}”"), message, vec![AlertAction::Retry, AlertAction::Skip, AlertAction::Dismiss])
        });
    }
    // what reopening the app used to fix, a new speaker and decoder, new connections to youtube and no song fetched early over the old ones
    fn start_fresh(&mut self) {
        self.player.reset();
        self.backend.recover();
        self.play.want_next = None;
        self.play.queued_id = None;
        self.queued_stream_meta = None;
    }

    // what the popup's buttons do for a song that failed
    pub(crate) fn alert_action(&mut self, action: AlertAction) {
        let song = self.alert_song.take();
        self.alert = None;
        match action {
            AlertAction::Retry => {
                if let Some(i) = song.filter(|i| *i < self.queue.len()) {
                    // people reach for this when things feel stuck, so it starts everything fresh like reopening the app did
                    self.start_fresh();
                    self.start_index(i, true);
                }
            }
            AlertAction::YouTubeMusic => {
                #[cfg(windows)]
                if song == Some(self.index) && !self.start_youtube() {
                    self.toast("No se pudo abrir YouTube en Mochy.".into());
                }
            }
            AlertAction::Skip => self.next(),
            AlertAction::InstallUpdate => self.install_update(),
            AlertAction::Dismiss | AlertAction::UpdateLater => {}
        }
    }
}

// the player's sound output errors, the ones that mean every song will fail until the speakers or headphones are sorted
impl Shell {
    // the queue from last time comes back paused on the same song and second, and play carries on from there
    pub(crate) fn restore_session(&mut self, session: Option<PlayerSession>) {
        let Some(session) = session else { return };
        if !pref_bool(&self.settings, &["playback", "rememberState"], true) || self.current.is_some() || !self.queue.is_empty() {
            return;
        }
        let Some(song) = session.queue.get(session.index).cloned() else { return };
        let at = session.position.max(0.0);
        self.play.saved = Some((song.id.clone(), session.index, session.queue.len(), true));
        self.play.saved_at = self.clock_at;
        self.play.seek_on_load = (at > 0.0).then(|| (song.id.clone(), at));
        self.play.exhausted = session.exhausted;
        self.shuffle = session.shuffle;
        self.unshuffled = session.unshuffled;
        self.queue_source = None;
        self.queue = session.queue;
        self.index = session.index;
        self.current = Some(song);
        self.push_player_mirror(true);
    }

    // the second a restored song will start from while nothing is loaded yet, so the player shows where it was left
    fn restored_at(&self) -> Option<f64> {
        if self.player.has_song() || self.steered().is_some() {
            return None;
        }
        let (id, at) = self.play.seek_on_load.as_ref()?;
        self.current.as_ref().is_some_and(|s| s.id == *id).then_some(*at)
    }

    // writes the queue and the playhead down when the song or the queue changes, on pause, and every few seconds while playing
    fn keep_session(&mut self, now: f32) {
        if self.steer.is_some() || !pref_bool(&self.settings, &["playback", "rememberState"], true) {
            return;
        }
        let Some(song) = self.current.as_ref() else { return };
        let key = (song.id.clone(), self.index, self.queue.len(), !self.playing());
        let changed = self.play.saved.as_ref() != Some(&key);
        if !changed && (key.3 || now - self.play.saved_at < SESSION_SAVE_SECS) {
            return;
        }
        let session = PlayerSession { exhausted: self.play.exhausted, shuffle: self.shuffle, unshuffled: self.unshuffled.clone(), queue: self.queue.clone(), index: self.index, position: self.position(), title: Some(song.title.clone()) };
        self.play.saved = Some(key);
        self.play.saved_at = now;
        self.backend.save_session(session);
    }
}

fn is_output_error(message: &str) -> bool {
    message.contains("sound output") || message.contains("Couldn't set up playback")
}
