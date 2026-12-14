use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChirperDef {
    pub id: String,
    pub name: String,
    pub tagline: String,
    pub category: String,
    pub accent_color: String,
    pub secondary_color: String,
    pub emoji_badge: String,
    pub waveform: String,
    pub notes_hz: Vec<f32>,
    pub durations_ms: Vec<u32>,
    pub standby_friendly: bool,
}

pub const CHIRPER_IDS: [&str; 12] = [
    "friendo_crimson",
    "friendo_sage",
    "usagishade",
    "usagiishii",
    "sora",
    "tonic",
    "makoto",
    "lyn",
    "marlix",
    "redead",
    "rubeme",
    "furogii",
];

pub fn catalog() -> Vec<ChirperDef> {
    vec![
        ChirperDef {
            id: "friendo_crimson".into(),
            name: "Friendo Rubi".into(),
            tagline: "Pulso assinatura do Palco Friendo".into(),
            category: "Friendo Voice".into(),
            accent_color: "#d9384a".into(),
            secondary_color: "#6b1f2e".into(),
            emoji_badge: "♦".into(),
            waveform: "triangle".into(),
            notes_hz: vec![523.25, 659.25, 783.99, 1046.50],
            durations_ms: vec![70, 70, 90, 160],
            standby_friendly: true,
        },
        ChirperDef {
            id: "friendo_sage".into(),
            name: "Friendo Sálvia".into(),
            tagline: "Sinal cristalino de call e presença".into(),
            category: "Friendo Voice".into(),
            accent_color: "#2fd47a".into(),
            secondary_color: "#154f34".into(),
            emoji_badge: "✦".into(),
            waveform: "sine".into(),
            notes_hz: vec![587.33, 739.99, 880.00],
            durations_ms: vec![80, 80, 150],
            standby_friendly: true,
        },
        ChirperDef {
            id: "usagishade".into(),
            name: "Usagishade".into(),
            tagline: "Coelho espectral das madrugadas".into(),
            category: "Clássicos".into(),
            accent_color: "#7b68ee".into(),
            secondary_color: "#2b215a".into(),
            emoji_badge: "☾".into(),
            waveform: "triangle".into(),
            notes_hz: vec![440.00, 523.25, 659.25, 587.33],
            durations_ms: vec![75, 75, 110, 130],
            standby_friendly: true,
        },
        ChirperDef {
            id: "usagiishii".into(),
            name: "Usagiishii".into(),
            tagline: "Salto alegre de 16-bits".into(),
            category: "Clássicos".into(),
            accent_color: "#ff85b3".into(),
            secondary_color: "#6e2747".into(),
            emoji_badge: "✿".into(),
            waveform: "square".into(),
            notes_hz: vec![659.25, 783.99, 1046.50, 1318.51],
            durations_ms: vec![55, 55, 75, 130],
            standby_friendly: true,
        },
        ChirperDef {
            id: "sora".into(),
            name: "Sora".into(),
            tagline: "Brisa celeste no estilo XMB".into(),
            category: "Clássicos".into(),
            accent_color: "#4cc9f0".into(),
            secondary_color: "#174863".into(),
            emoji_badge: "☁".into(),
            waveform: "sine".into(),
            notes_hz: vec![523.25, 783.99, 987.77, 1174.66],
            durations_ms: vec![90, 90, 95, 170],
            standby_friendly: true,
        },
        ChirperDef {
            id: "tonic".into(),
            name: "Tonic".into(),
            tagline: "Chime cítrico de alta energia".into(),
            category: "Clássicos".into(),
            accent_color: "#f4b942".into(),
            secondary_color: "#6a4c11".into(),
            emoji_badge: "⚡".into(),
            waveform: "square".into(),
            notes_hz: vec![698.46, 880.00, 1046.50],
            durations_ms: vec![60, 60, 140],
            standby_friendly: true,
        },
        ChirperDef {
            id: "makoto".into(),
            name: "Makoto".into(),
            tagline: "Acorde sereno de JRPG".into(),
            category: "Clássicos".into(),
            accent_color: "#3b82f6".into(),
            secondary_color: "#1e3a6e".into(),
            emoji_badge: "♪".into(),
            waveform: "sine".into(),
            notes_hz: vec![392.00, 493.88, 587.33, 783.99],
            durations_ms: vec![85, 85, 90, 180],
            standby_friendly: true,
        },
        ChirperDef {
            id: "lyn".into(),
            name: "Lyn".into(),
            tagline: "Toque rápido de lâmina esmeralda".into(),
            category: "Clássicos".into(),
            accent_color: "#10b981".into(),
            secondary_color: "#14533c".into(),
            emoji_badge: "✧".into(),
            waveform: "triangle".into(),
            notes_hz: vec![783.99, 987.77, 1174.66],
            durations_ms: vec![55, 65, 140],
            standby_friendly: true,
        },
        ChirperDef {
            id: "marlix".into(),
            name: "Marlix".into(),
            tagline: "Eco sintetizado de arcade neon".into(),
            category: "Clássicos".into(),
            accent_color: "#e879f9".into(),
            secondary_color: "#5c2069".into(),
            emoji_badge: "◈".into(),
            waveform: "sawtooth".into(),
            notes_hz: vec![493.88, 622.25, 739.99, 987.77],
            durations_ms: vec![65, 65, 80, 145],
            standby_friendly: true,
        },
        ChirperDef {
            id: "redead".into(),
            name: "Redead".into(),
            tagline: "Sino grave de masmorra retrô".into(),
            category: "Clássicos".into(),
            accent_color: "#c2410c".into(),
            secondary_color: "#431407".into(),
            emoji_badge: "☠".into(),
            waveform: "sawtooth".into(),
            notes_hz: vec![293.66, 349.23, 329.63, 261.63],
            durations_ms: vec![110, 95, 95, 190],
            standby_friendly: true,
        },
        ChirperDef {
            id: "rubeme".into(),
            name: "Rubeme".into(),
            tagline: "Brilho de joia carmesim".into(),
            category: "Clássicos".into(),
            accent_color: "#fb7185".into(),
            secondary_color: "#701a32".into(),
            emoji_badge: "❖".into(),
            waveform: "triangle".into(),
            notes_hz: vec![587.33, 698.46, 880.00, 1174.66],
            durations_ms: vec![65, 65, 85, 150],
            standby_friendly: true,
        },
        ChirperDef {
            id: "furogii".into(),
            name: "Furogii".into(),
            tagline: "Coaxar melódico de lagoa pixelada".into(),
            category: "Clássicos".into(),
            accent_color: "#84cc16".into(),
            secondary_color: "#365314".into(),
            emoji_badge: "●".into(),
            waveform: "sine".into(),
            notes_hz: vec![329.63, 440.00, 392.00, 523.25],
            durations_ms: vec![70, 90, 65, 140],
            standby_friendly: true,
        },
    ]
}

pub fn get_chirper(id: &str) -> ChirperDef {
    let all = catalog();
    all.iter()
        .find(|c| c.id.eq_ignore_ascii_case(id.trim()))
        .cloned()
        .unwrap_or_else(|| all.into_iter().next().unwrap())
}

pub fn assign_for_user(user_id: &str) -> &'static str {
    let mut hash: usize = 5381;
    for b in user_id.as_bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(*b as usize);
    }
    CHIRPER_IDS[hash % CHIRPER_IDS.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chirper_catalog_has_twelve_distinct_mascots() {
        let all = catalog();
        assert_eq!(all.len(), 12);
        for id in CHIRPER_IDS {
            let found = get_chirper(id);
            assert_eq!(found.id, id);
            assert!(!found.notes_hz.is_empty());
            assert_eq!(found.notes_hz.len(), found.durations_ms.len());
        }
        assert_eq!(get_chirper("unknown_id").id, "friendo_crimson");
    }

    #[test]
    fn assign_for_user_is_deterministic() {
        let a = assign_for_user("1234567890");
        let b = assign_for_user("1234567890");
        assert_eq!(a, b);
        assert!(CHIRPER_IDS.contains(&a));
    }
}
