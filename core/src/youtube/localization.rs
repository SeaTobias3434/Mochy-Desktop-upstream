use super::{
    json::Json,
    models::{FeedSection, YTItem},
    renderers,
};

pub(super) fn section(renderer: &Json, language: &str) -> Option<FeedSection> {
    let mut section = renderers::section(renderer)?;
    section.items = section
        .items
        .into_iter()
        .map(|entry| item(entry, language))
        .collect();
    Some(section)
}

pub(super) fn item(mut item: YTItem, language: &str) -> YTItem {
    if let YTItem::Playlist(playlist) = &mut item {
        if let Some(title) = playlist_translation(&playlist.id, &playlist.title, language) {
            playlist.title = title;
        }
    }
    item
}

pub(super) fn playlist_title(id: &str, title: String, language: &str) -> String {
    playlist_translation(id, &title, language).unwrap_or(title)
}

fn playlist_translation(id: &str, title: &str, language: &str) -> Option<String> {
    let id = id.strip_prefix("VL").unwrap_or(id);
    if !id.starts_with("RD") {
        return None;
    }

    // Keep YouTube's title when it already supplied a localized version.
    let title = title.trim();
    let translated = match (language, title) {
        ("es", "Uncut Bollywood") => "Bollywood sin cortes",
        ("es", "Mood: Playita") => "Ambiente de playita",
        ("es", "Indo Indie On Repeat") => "Indie indonesio en bucle",
        ("es", "deep chill") => "Relajación profunda",
        ("es", "Chill R&B") => "R&B relajante",
        ("es", "Midnight Romance: Hindi") => "Romance de medianoche en hindi",
        ("es", "Pump-Up Pop") => "Pop para activarte",
        ("es", "Cardio Pop") => "Pop para hacer cardio",
        ("es", "Dance Pop Bangers") => "Temazos de dance pop",
        ("es", "Beast Mode Phonk") => "Phonk en modo bestia",
        ("es", "House of HIIT") => "House para entrenar HIIT",
        ("es", "Punjabi Workout") => "Música panyabí para entrenar",
        ("es", "Bollywood Workout") => "Música de Bollywood para entrenar",
        ("es", "Get Pumped: Himnos rock") => "Actívate con himnos del rock",
        ("es", "J-Pop Stress Busters") => "Pop japonés para combatir el estrés",
        ("es", "Bollywood Recharger") => "Bollywood para recargar energías",
        ("es", "Powerful Women of Pop") => "Mujeres poderosas del pop",
        ("es", "Chicago House Foundation") => "Los orígenes del house de Chicago",
        ("es", "Gaming Hits") => "Éxitos para jugar",
        ("es", "Pop Gaming Hits") => "Éxitos de pop para jugar",
        ("es", "Hip-Hop Gaming Hits") => "Éxitos de hip-hop para jugar",
        ("es", "Alternative Gaming Hits") => "Éxitos de música alternativa para jugar",
        ("es", "Rock Gaming Hits") => "Éxitos de rock para jugar",
        ("es", "Latin Gaming Hits") => "Éxitos latinos para jugar",
        ("es", "EDM Gaming Hits") => "Éxitos de EDM para jugar",
        ("es", "Classic Rock Game Night") => "Rock clásico para una noche de videojuegos",
        ("es", "Desi Gaming Flow") => "Música desi para jugar",
        ("es", "Afro Gaming") => "Música afro para jugar",
        ("es", "Adrenaline Gaming") => "Videojuegos con adrenalina",
        ("es", "Cozy Gaming") => "Música para jugar sin prisas",
        ("es", "Sports Gaming") => "Juegos deportivos",
        ("es", "Strategy Gaming") => "Juegos de estrategia",
        ("es", "Horror Gaming") => "Juegos de terror",
        ("es", "Video Game Soundtracks") => "Bandas sonoras de videojuegos",
        ("es", "FINAL FANTASY Series") => "Serie FINAL FANTASY",
        ("es", "NieR Series") => "Serie NieR",
        ("es", "Mana Series") => "Serie Mana",
        ("es", "SaGa Series") => "Serie SaGa",
        ("es", "Chrono Series") => "Serie Chrono",
        ("es", "Halo Series") => "Serie Halo",
        ("es", "Christmas Coffeehouse") => "Navidad en el café",
        ("es", "Sunshine reggae") => "Reggae soleado",
        ("es", "Feel-Good Hip Hop and R&B") => "Hip-hop y R&B para levantar el ánimo",
        ("es", "Good Vibes Only") => "Solo buenas vibras",
        ("fr", "Argentina Cumbia Classics") => "Classiques de la cumbia argentine",
        ("fr", "Mood: Beach") => "Ambiance plage",
        ("fr", "Today's Happy Pop") => "Pop enjouée d’aujourd’hui",
        ("fr", "Happy Alternative") => "Musique alternative enjouée",
        ("fr", "Feel-Good Hip Hop and R&B") => "Hip-hop et R&B de bonne humeur",
        ("fr", "Feel-Good Classic Rock") => "Classiques rock de bonne humeur",
        ("fr", "Hairbrush Karaoke") => "Karaoké devant le miroir",
        ("fr", "Oldies Out Loud") => "Vieux tubes à chanter à tue-tête",
        ("ko", "Easy-Going Pop & Rock") => "편안한 팝과 록",
        ("ko", "Classic Easy Rock") => "편안한 클래식 록",
        ("ko", "Relaxing 80s Rock") => "편안한 80년대 록",
        ("ko", "Argentina Cumbia Classics") => "아르헨티나 쿰비아 클래식",
        ("ko", "Mood: Beach") => "해변 분위기",
        ("ko", "Gaming") => "게임",
        ("ko", "Gaming Hits") => "게임할 때 듣는 인기곡",
        ("ko", "Pop Gaming Hits") => "게임할 때 듣는 팝 인기곡",
        ("ko", "Alternative Gaming Hits") => "게임할 때 듣는 얼터너티브 인기곡",
        ("ko", "Rock Gaming Hits") => "게임할 때 듣는 록 인기곡",
        ("ko", "Latin Gaming Hits") => "게임할 때 듣는 라틴 인기곡",
        ("ko", "EDM Gaming Hits") => "게임할 때 듣는 EDM 인기곡",
        ("ko", "Classic Rock Game Night") => "게임하는 밤의 클래식 록",
        ("ko", "Gaming Phonk") => "게임할 때 듣는 퐁크",
        ("ko", "Desi Gaming Flow") => "게임할 때 듣는 데시 음악",
        ("ko", "Afro Gaming") => "게임할 때 듣는 아프로 음악",
        ("pt-BR", "It's a Beautiful Day") => "Que dia lindo",
        ("pt-BR", "Argentina Cumbia Classics") => "Clássicos da cumbia argentina",
        ("pt-BR", "Today's Happy Pop") => "Pop alegre de hoje",
        ("pt-BR", "This Christmas") => "Neste Natal",
        ("pt-BR", "Tropical Christmas") => "Natal tropical",
        ("pt-BR", "Mexican Christmas") => "Natal mexicano",
        ("pt-BR", "Classic Christmas") => "Clássicos de Natal",
        _ => return mix_title(title, language),
    };
    Some(translated.to_owned())
}

fn mix_title(title: &str, language: &str) -> Option<String> {
    let mix = match language {
        "es" => "Mi mezcla",
        "fr" => "Mon mix",
        "ko" => "내 믹스",
        "pt-BR" => "Meu mix",
        _ => return None,
    };
    if title == "My Mix" {
        return Some(mix.to_owned());
    }
    if let Some(number) = title
        .strip_prefix("My Mix ")
        .filter(|n| n.parse::<u32>().is_ok())
    {
        return Some(format!("{mix} {number}"));
    }
    let translation = match (language, title) {
        ("es", "My Supermix") => "Mi supermezcla",
        ("es", "Discover Mix") => "Mezcla de descubrimientos",
        ("es", "Replay Mix") => "Mezcla de canciones más escuchadas",
        ("es", "New Release Mix") => "Mezcla de novedades",
        ("fr", "My Supermix") => "Mon super mix",
        ("fr", "Discover Mix") => "Mix découvertes",
        ("fr", "Replay Mix") => "Mix des titres les plus écoutés",
        ("fr", "New Release Mix") => "Mix nouveautés",
        ("ko", "My Supermix") => "내 슈퍼믹스",
        ("ko", "Discover Mix") => "새로운 음악 믹스",
        ("ko", "Replay Mix") => "자주 들은 음악 믹스",
        ("ko", "New Release Mix") => "신곡 믹스",
        ("pt-BR", "My Supermix") => "Meu supermix",
        ("pt-BR", "Discover Mix") => "Mix de descobertas",
        ("pt-BR", "Replay Mix") => "Mix das mais ouvidas",
        ("pt-BR", "New Release Mix") => "Mix de lançamentos",
        _ => return None,
    };
    Some(translation.to_owned())
}

pub(super) fn category_title(title: String, language: &str) -> String {
    let translated = match (language, title.trim()) {
        ("es", "Gaming") => "Videojuegos",
        ("fr", "Christmas") => "Noël",
        ("fr", "Gaming") => "Jeux vidéo",
        ("fr", "Party") => "Fête",
        ("fr", "Argentinian rock") => "Rock argentin",
        ("fr", "Brazilian funk") => "Funk brésilien",
        ("fr", "Decades") => "Décennies",
        ("ko", "Christmas") => "크리스마스",
        ("ko", "Party") => "파티",
        ("ko", "Romance") => "로맨스",
        ("ko", "Argentinian rock") => "아르헨티나 록",
        ("ko", "Bachata") => "바차타",
        ("ko", "Cumbia") => "쿰비아",
        ("ko", "Decades") => "시대별 음악",
        ("ko", "Hip-hop") => "힙합",
        ("ko", "Música mexicana") => "멕시코 음악",
        ("ko", "Pop") => "팝",
        ("ko", "Pop Latino") => "라틴 팝",
        ("ko", "Reggae & caribbean") => "레게 및 카리브 음악",
        ("ko", "Rock") => "록",
        ("ko", "Tropical") => "트로피컬",
        ("ko", "Urbano") => "라틴 어바노",
        ("ko", "Vallenato") => "바예나토",
        ("pt-BR", "Christmas") => "Natal",
        ("pt-BR", "Party") => "Festa",
        ("pt-BR", "Argentinian rock") => "Rock argentino",
        ("pt-BR", "Decades") => "Décadas",
        ("pt-BR", "Hip-hop en español") => "Hip-hop em espanhol",
        _ => return title,
    };
    translated.to_owned()
}

#[cfg(test)]
mod tests {
    use super::{category_title, playlist_title};

    #[test]
    fn playlist_fallback_applies_only_to_youtube_mixes() {
        for (id, title, language, expected) in [
            ("VLRDAMVM123", "My Mix 3", "es", "Mi mezcla 3"),
            (
                "RDCLAK5uy_test",
                "Happy Alternative",
                "fr",
                "Musique alternative enjouée",
            ),
            (
                "RDCLAK5uy_test",
                "Alternativa alegre",
                "es",
                "Alternativa alegre",
            ),
            ("VLPL123", "My Mix 3", "es", "My Mix 3"),
            ("RDCLAK5uy_test", "My Mix 3", "en", "My Mix 3"),
        ] {
            assert_eq!(playlist_title(id, title.to_owned(), language), expected);
        }
    }

    #[test]
    fn category_fallback_covers_remaining_english_labels() {
        assert_eq!(category_title("Christmas".into(), "ko"), "크리스마스");
        assert_eq!(
            category_title("Argentinian rock".into(), "pt-BR"),
            "Rock argentino"
        );
        assert_eq!(
            category_title("Rock argentino".into(), "es"),
            "Rock argentino"
        );
    }
}
