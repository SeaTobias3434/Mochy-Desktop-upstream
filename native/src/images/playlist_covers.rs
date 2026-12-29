use crate::i18n::Language;

struct Cover {
    original: &'static str,
    variant: &'static str,
    bytes: &'static [u8],
}

// Match the artwork URL itself. A new official cover for the same playlist takes priority.
const SPANISH: &[Cover] = &[
    Cover {
        original: "https://yt3.googleusercontent.com/CDt4RjHDGr0YiX6WxARTBFkdb9k9VsAIm88sJXZ7B3O1yMoS53kLS_dy8ZIKRrFRHHCB6OJePWU1GbY",
        variant: "mochy-cover-es:cafecito",
        bytes: include_bytes!("../../assets/playlist-covers/es/cafecito.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/QrISu_Bk4sR6MN_TUD2bbWO4ZyfdSFJVE8JPpCD4P9uCRmyQtE1e3HjxtwsiomjiR0idTKD7Wl6w9A",
        variant: "mochy-cover-es:videojuegos",
        bytes: include_bytes!("../../assets/playlist-covers/es/videojuegos.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/jVDzYb_ibRFhzaLv-A_I4GLcqvGmGCOh7AYEudvXvYmbMIiA93h_YA4N7QR7z7-HLlwzbV1emhAAKBs",
        variant: "mochy-cover-es:incienso",
        bytes: include_bytes!("../../assets/playlist-covers/es/incienso.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/QVG5aqDxeeXTLuRutc3s1gUv39Otl9i1zY-qJPvgWAdu0C1rZWW5AfZsSISYbrSWTiqoe0QesV1BC2C4",
        variant: "mochy-cover-es:metal",
        bytes: include_bytes!("../../assets/playlist-covers/es/metal.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/lWO2VpJ5C3bDX243S2LH6kANqrtEe9JS5utE3-ZJh2rnz0gYjeSFIZOAM7wsRHMdfRaXQiFEyiTWW8s",
        variant: "mochy-cover-es:indiechai",
        bytes: include_bytes!("../../assets/playlist-covers/es/indiechai.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/N-wiK5w1vRVJyRZ3KczvlNrrg8xzuzqNtLg2b2k1JR97BHMsSXuQQ12pLgIPhuj2o7XIkl7bVU5qRA",
        variant: "mochy-cover-es:bollywood",
        bytes: include_bytes!("../../assets/playlist-covers/es/bollywood.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/xy7zR_wM1mTEXF9VCW6qHl6rdydw-1dF8ZuKfb67sx9Svgr4mVujzb9dRyKFRsZ5kKIwtCFz50lYXGw",
        variant: "mochy-cover-es:cafeindie",
        bytes: include_bytes!("../../assets/playlist-covers/es/cafeindie.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/DPnOx1TcJ411jYxZyyHOy7GwaHOI2oIxMzLGD3bDhLI6jgEJN_6NsxxG28e17yWrGlOBJ4Frka8kTG0g",
        variant: "mochy-cover-es:cantautores",
        bytes: include_bytes!("../../assets/playlist-covers/es/cantautores.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/MVbgN-i4UboGlHRTnIpmW4MdW2rKfx-gyNPPSP0urqEN1QNq5wsH7a9w5nf8fjzm6Pr7wwquZqoCpg",
        variant: "mochy-cover-es:pop",
        bytes: include_bytes!("../../assets/playlist-covers/es/pop.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/fhbtBeL6Pglzk0DfmwOTxX2cO7hkhFulB-uqDgKyEdoPQs6zcQFtm_eWFqltKv2W17LRNEkpZJBNpw",
        variant: "mochy-cover-es:hiphop",
        bytes: include_bytes!("../../assets/playlist-covers/es/hiphop.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/k21DUFDlZburOzI2ogFFg4ryN4zRqtvky4mtewnnvUy-3mcWbG_qMlnZoPUswM5CJM0_H3y_0_nRZAg",
        variant: "mochy-cover-es:alternativa",
        bytes: include_bytes!("../../assets/playlist-covers/es/alternativa.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/RYBHsi4BKZJfwNdoYCbheWHGl15Drdqtg63qBOHvJmmidmRSrS-PSeubRX_3dDh_8aa978DNVdcWwCZA",
        variant: "mochy-cover-es:rock",
        bytes: include_bytes!("../../assets/playlist-covers/es/rock.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/eL0TRkFHTIa6X93cX2LWhM_zhhhJpUlihDfbwNJwhIwHOOIq-8wqOrjCVOvELM8r8VOv66upoKC3YRbS",
        variant: "mochy-cover-es:latinos",
        bytes: include_bytes!("../../assets/playlist-covers/es/latinos.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/EapO3SFA2WKye1J-KGn4eTnYOjkkH7go3YXmPy4PES6vVG20gn7KQpIOr8Px2j7YjD5tC-yFjxKYnjQV",
        variant: "mochy-cover-es:edm",
        bytes: include_bytes!("../../assets/playlist-covers/es/edm.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/TJ_JMDkI7XvJS906hCCVjjdJbQYAVmONCnbVqTIe7226ykXZiu6SBUZNJaJgBa62rFww4KmZk86ZrA",
        variant: "mochy-cover-es:rock-clasico",
        bytes: include_bytes!("../../assets/playlist-covers/es/rock-clasico.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/bsrqoYaPqR02OHbF5pQIu_MIoY7YnheA6Re_2WdH9fSlCVy4hHtf0e8fTDhlFDJ9kSz8Mn0LZ_fXT4Sm",
        variant: "mochy-cover-es:phonk",
        bytes: include_bytes!("../../assets/playlist-covers/es/phonk.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/hnlh1ZPN54angj5g7GZaq2Ue5sDEHhiqc6lh4d1rnbLXKH9VOXTSenA5bjMzO_VEH43EyIZHsRBW4g",
        variant: "mochy-cover-es:desi",
        bytes: include_bytes!("../../assets/playlist-covers/es/desi.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/aHfXQtUYynju1GClazWlFuTJkPWKREfAyXC9SKu2XCFyKcbfz3g-E5UcqFVaMgz4XxJYrWaVIBbybJZb",
        variant: "mochy-cover-es:afro",
        bytes: include_bytes!("../../assets/playlist-covers/es/afro.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/AZ7rNSzb7vQWjBYFO2jbM3Bav6h8JstcW5pfHoOiAmfFjnZce2XWrNhDWHwiw8SZEdPqn1W5-jMOTGo",
        variant: "mochy-cover-es:adrenalina",
        bytes: include_bytes!("../../assets/playlist-covers/es/adrenalina.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/uWAqqviTlm0sxm4a8KOJ6UEHcY4Kqi3ZLs9sk-RRyp0Hd1pPWw1qMouz2do6EvPKqA-VTxcq6FRAjUk",
        variant: "mochy-cover-es:relajados",
        bytes: include_bytes!("../../assets/playlist-covers/es/relajados.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/wN-b4XIolPvZWE_uiNQqIy9zJYv-YxWdpzrCHTA3SqRe5IRPXnnx14uYGoxnEkktRL4JV8iaPA_NhUY",
        variant: "mochy-cover-es:deportes",
        bytes: include_bytes!("../../assets/playlist-covers/es/deportes.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/KyLm5jAj1wneo7Rh-7ZdFbAyjnowVKi2uAIYJKHEfnUyWDbecHAKNgPSs-Z9r7BO1kKN5NKgpIcK2g",
        variant: "mochy-cover-es:estrategia",
        bytes: include_bytes!("../../assets/playlist-covers/es/estrategia.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/NAaA4QdjswGKecw5e43ewO66aQo7HOEQLe33YHFcFWmD-n-_hEI_c25jGvy6hW2q_Ps2thk0aGRR2SGJ",
        variant: "mochy-cover-es:terror",
        bytes: include_bytes!("../../assets/playlist-covers/es/terror.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/Wglfz2rYVO1rECfNB3Dp4-v-tjjzjR2YrE0zkHAAi9LMewPqDMqe02Nrk1y7KlkXPvYuJQwH8QJ3sQ",
        variant: "mochy-cover-es:altas-puntuaciones",
        bytes: include_bytes!("../../assets/playlist-covers/es/altas-puntuaciones.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/FsLMevWKr0kSaPHwvMWpNPQr4hQmB6SoZC3fsWzHPMqkj7tKKNxH11HfoJhjxRkIkFB9Hjo5nBg2mA",
        variant: "mochy-cover-es:bandas-sonoras",
        bytes: include_bytes!("../../assets/playlist-covers/es/bandas-sonoras.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/falgLCbx514wdlBjaNsulnyLw0pPPP3tqoceRUKoI4RLcezgilNjc1L294fNRO0R1TvldgGWv20ggA",
        variant: "mochy-cover-es:final-fantasy",
        bytes: include_bytes!("../../assets/playlist-covers/es/final-fantasy.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/vknvpGFMYlqVzn_2h68X5UkWMQqby26niEflzWO8r2_SU7keQjrrlOJ5sFjmSI21cub42WJM-i_2Aw",
        variant: "mochy-cover-es:nier",
        bytes: include_bytes!("../../assets/playlist-covers/es/nier.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/OO7Fg5Twf_60qmdETzyOtBSdwynMSJaTEIS5v25HuwiZXLlNhqpWnQ2rwDK3ysY2F6eqXIYcXRbh6mg",
        variant: "mochy-cover-es:mana",
        bytes: include_bytes!("../../assets/playlist-covers/es/mana.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/MNFDziJelKF7QnwpU7G9vNTBQPUrUjQQC7NobSBnlRYq22wLxeylUmdlP19bBkcWdYk1Oh5ylFY04W-A",
        variant: "mochy-cover-es:saga",
        bytes: include_bytes!("../../assets/playlist-covers/es/saga.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/RpxiGtG8Bn6UOY25t38L3S95a6kFe_IBckhi0d3-TjFxpPSP2CkTp7oifQdhyweG4I2h55hK5z1slQ",
        variant: "mochy-cover-es:chrono",
        bytes: include_bytes!("../../assets/playlist-covers/es/chrono.jpg"),
    },
    Cover {
        original: "https://yt3.googleusercontent.com/tKMyzkTtz4iXQjhGAE_Eq7Ph_YW3OJWeRElMXILERkoMq-yU3BhU1Mb9NqdXgWkiKW7QCDdl5bX1FzqY",
        variant: "mochy-cover-es:halo",
        bytes: include_bytes!("../../assets/playlist-covers/es/halo.jpg"),
    },
];

pub(super) fn spanish_variant(url: &str, language: Language) -> Option<&'static str> {
    if language != Language::Spanish {
        return None;
    }
    // YouTube appends the thumbnail dimensions after the immutable artwork identifier.
    let original = url.split_once('=').map_or(url, |(base, _)| base);
    SPANISH
        .iter()
        .find(|cover| cover.original == original)
        .map(|cover| cover.variant)
}

pub(crate) fn embedded(url: &str) -> Option<&'static [u8]> {
    SPANISH
        .iter()
        .find(|cover| cover.variant == url)
        .map(|cover| cover.bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_only_the_registered_source_artwork_in_spanish() {
        for cover in SPANISH {
            let url = format!("{}=w400-h400-l90-rj", cover.original);
            assert_eq!(
                spanish_variant(&url, Language::Spanish),
                Some(cover.variant)
            );
            assert_eq!(spanish_variant(&url, Language::English), None);
            assert_eq!(
                spanish_variant(&format!("{}/updated", cover.original), Language::Spanish),
                None
            );
            let bitmap = image::load_from_memory(embedded(cover.variant).unwrap()).unwrap();
            assert_eq!(bitmap.width(), bitmap.height());
        }
    }
}
