use mochy_core::{library::Library, youtube::models::SongItem};

fn song(id: &str) -> SongItem {
    SongItem {
        id: id.into(),
        title: id.into(),
        artists: vec![],
        album: None,
        duration: Some(90),
        thumbnail: String::new(),
        explicit: false,
        music_video_type: None,
        source: None,
    }
}

#[tokio::test]
async fn selected_song_can_be_liked_and_unliked_without_changing_other_favorites() {
    let dir = std::env::temp_dir().join(format!("mochy-likes-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir(&dir).unwrap();
    let path = dir.join("Library.json");
    let library = Library::open(path.clone());
    assert!(library.toggle_like(song("current")).await.unwrap());
    assert!(library.toggle_like(song("selected")).await.unwrap());
    let reopened = Library::open(path.clone());
    assert!(reopened.is_liked("selected").await);
    assert!(!reopened.toggle_like(song("selected")).await.unwrap());
    let saved = Library::open(path.clone());
    assert!(!saved.is_liked("selected").await);
    assert!(saved.is_liked("current").await);
    std::fs::remove_file(path).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
