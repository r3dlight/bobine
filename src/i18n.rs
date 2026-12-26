//! Interface texts, in French and in English.
//!
//! To add a language: a variant in [`Lang`], its code in `ALL`, `code()` and `strings()`, then a
//! translated [`Strings`] constant. The compiler flags any missing text.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Fr,
    En,
}

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::Fr, Lang::En];

    /// Code saved with the plugin state and shown on the language button.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Fr => "fr",
            Lang::En => "en",
        }
    }

    pub fn strings(self) -> &'static Strings {
        match self {
            Lang::Fr => &FR,
            Lang::En => &EN,
        }
    }

    /// The next language, for the button that cycles through them.
    pub fn next(self) -> Lang {
        let index = Self::ALL.iter().position(|&lang| lang == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }

    /// Recognises a code or a locale (`fr`, `fr_FR.UTF-8`, `en-GB`…).
    pub fn from_locale(locale: &str) -> Option<Lang> {
        let prefix = locale.get(..2)?.to_ascii_lowercase();
        Self::ALL.into_iter().find(|lang| lang.code() == prefix)
    }

    /// System language from `LC_ALL`, `LC_MESSAGES` then `LANG`; English by default.
    pub fn system() -> Lang {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(|name| std::env::var(name).ok())
            .find(|value| !value.is_empty())
            .and_then(|value| Self::from_locale(&value))
            .unwrap_or(Lang::En)
    }

    /// The saved setting is empty until the user chooses: the system is followed.
    pub fn from_setting(setting: &str) -> Lang {
        Self::from_locale(setting).unwrap_or_else(Self::system)
    }
}

pub struct Strings {
    pub subtitle: &'static str,
    /// Names of [`crate::presets::PRESETS`], in the same order.
    pub presets: [&'static str; crate::presets::COUNT],
    /// Shown instead of a name when the controls are on no preset.
    pub custom: &'static str,
    pub preset_tip: &'static str,
    pub previous_tip: &'static str,
    pub auto: &'static str,
    pub auto_tip: &'static str,
    pub auto_waiting_tip: &'static str,
    pub next_tip: &'static str,
    pub link: &'static str,
    pub link_tip: &'static str,
    pub language_tip: &'static str,
    pub speed: &'static str,
    pub speed_tip: &'static str,
    pub formula: &'static str,
    pub formula_tip: &'static str,
    pub formulas: [&'static str; 3],
    pub input: &'static str,
    pub input_tip: &'static str,
    pub glue: &'static str,
    pub glue_tip: &'static str,
    pub iron: &'static str,
    pub iron_tip: &'static str,
    pub reduction_tip: &'static str,
    pub limiter: &'static str,
    pub limiter_tip: &'static str,
    /// The first choice of the limiter, before the six positions of the valve limiter.
    pub limiter_soft: &'static str,
    /// Shown beside the title with the valve limiter: what it is, then how long each of the six
    /// positions takes to let go.
    pub valves: &'static str,
    pub releases: [&'static str; 6],
    pub warmth: &'static str,
    pub warmth_tip: &'static str,
    pub lows: &'static str,
    pub lows_tip: &'static str,
    pub highs: &'static str,
    pub highs_tip: &'static str,
    pub flutter: &'static str,
    pub flutter_tip: &'static str,
    pub hiss: &'static str,
    pub hiss_tip: &'static str,
    pub mix: &'static str,
    pub mix_tip: &'static str,
    pub output: &'static str,
    pub output_tip: &'static str,
    pub output_linked_tip: &'static str,
    pub output_meter_tip: &'static str,
    pub left: &'static str,
    pub right: &'static str,
    pub meter_tip: &'static str,
    pub hints: &'static str,
}

const FR: Strings = Strings {
    subtitle: "machine à bande",
    presets: [
        "Par défaut",
        "Master : colle légère",
        "Master : propre, 30 ips",
        "Chaleur années 70",
        "Brillance années 80",
        "Acoustique douce",
        "Voix veloutée",
        "Batterie poussée",
        "Basse ronde",
        "Saturation parallèle",
        "Lo-fi, 7,5 ips",
        "Bande fatiguée",
        "Lampes : voix",
        "Lampes : batterie écrasée",
        "Lampes : master",
    ],
    custom: "Réglage personnel",
    preset_tip: "Réglages tout faits. Un preset ne touche ni à la sortie ni à « Niveau lié ».\nSi de la musique vient d'être jouée, Entrée est réglée d'après son niveau.",
    previous_tip: "Preset précédent",
    auto: "Auto",
    auto_tip: "Règle Entrée d'après le niveau de ce qui vient d'être joué, pour que les passages forts\natteignent sur la bande le niveau prévu par le preset (0 VU sans preset).",
    auto_waiting_tip: "Lancez la lecture quelques secondes sur un passage fort : le plugin mesure le niveau de la piste,\npuis ce bouton règle Entrée tout seul.",
    next_tip: "Preset suivant",
    link: "Niveau lié",
    link_tip: "La sortie baisse d'autant que l'entrée monte : on règle la saturation sans changer le volume.",
    language_tip: "Langue de l'interface",
    speed: "VITESSE",
    speed_tip: "Vitesse de défilement, en pouces par seconde.\n7,5 : grave profond, aigus doux, plus de souffle.\n15 : la vitesse de studio habituelle.\n30 : plus propre et plus ouvert, bosse de grave plus haute.",
    formula: "BANDE",
    formula_tip: "Type de bande.\nModerne : plus de réserve, plus propre.\nClassique : la référence des studios des années 70 et 80.\nVintage : sature plus tôt, plus chaude, plus de souffle.",
    formulas: ["Moderne", "Classique", "Vintage"],
    input: "ENTRÉE",
    input_tip: "Niveau envoyé sur la bande. Plus on pousse, plus la bande compresse et colore.\nVisez autour de 0 VU pour une couleur légère, +3 et plus pour saturer.",
    glue: "COLLE",
    iron: "FER",
    iron_tip: "Le fer des transformateurs du limiteur à lampes : ce qu'il ajoute au grave, d'autant plus que la note est basse et forte.\n×1 (le repère) : les vrais noyaux. Au-delà, des noyaux d'autant de fois plus petits, qui saturent plus tôt : le bas grossit, puis se salit. À ×0, plus de fer du tout.\nSans effet avec le limiteur sur Doux.",
    glue_tip: "Tient le niveau envoyé sur la bande, de la même façon sur les deux canaux : soude le mix et arrondit les attaques.\nAvec le limiteur à lampes (à gauche), ce bouton est son seuil : plus il est haut, plus le limiteur travaille.\nLa barre sous le bouton indique de combien le niveau est baissé.",
    limiter: "LIMITEUR",
    limiter_tip: "Ce qui tient le niveau quand on monte Colle.\nDoux : une compression légère, qui laisse passer les attaques.\n1 à 6 : un limiteur à lampes de la fin des années 50, celui par lequel passaient voix et batteries\ndans les studios des années 60. Il attrape les pics en une fraction de milliseconde, et ses lampes colorent\nd'autant plus qu'il baisse le niveau. Le chiffre est la position de son sélecteur de temps de retour :\n1 : 0,3 s   ·   2 : 0,8 s   ·   3 : 2 s   ·   4 : 5 s\n5 : 2 s après un pic, jusqu'à 10 s si le niveau reste fort\n6 : 0,3 s après un pic, jusqu'à 25 s si le niveau reste fort",
    limiter_soft: "Doux",
    valves: "lampes",
    releases: ["0,3 s", "0,8 s", "2 s", "5 s", "2 à 10 s", "0,3 à 25 s"],
    reduction_tip: "De combien la colle baisse le niveau, en décibels (la barre est pleine à 12 dB).\nLe repère et le chiffre gardent un instant la réduction la plus forte.",
    warmth: "CHALEUR",
    warmth_tip: "Couleur de l'électronique de la machine : du corps dans le bas-médium (autour de 180 Hz),\ndes aigus adoucis et des harmoniques pairs. C'est le réglage qui s'entend le plus sur une voix.",
    lows: "GRAVES",
    lows_tip: "Bosse de grave de la tête de lecture. Sa fréquence dépend de la vitesse.",
    highs: "AIGUS",
    highs_tip: "Égalisation de lecture des aigus : sombre à gauche, brillant à droite.",
    flutter: "PLEURAGE",
    flutter_tip: "Pleurage et scintillement : les petites variations de vitesse de la bande.",
    hiss: "SOUFFLE",
    hiss_tip: "Souffle de la bande. À zéro, il est coupé.",
    mix: "MIX",
    mix_tip: "Part du signal traité. Le signal d'origine est retardé d'autant, sans décalage.",
    output: "SORTIE",
    output_tip: "Niveau de sortie.",
    output_linked_tip: "Niveau de sortie, en plus de la compensation de l'entrée (« Niveau lié »).",
    output_meter_tip: "Niveau de crête en sortie, de −48 à 0 dBFS. Le chiffre garde un instant la crête la plus haute.\nLe voyant rouge reste allumé dès que la sortie a dépassé 0 dBFS : cliquez pour l'éteindre.",
    left: "G",
    right: "D",
    meter_tip: "Niveau envoyé sur la bande. 0 VU = −18 dBFS.\nLe voyant s'allume quand la bande sature franchement.",
    hints: "Glisser : régler   ·   Maj + glisser : réglage fin   ·   Double-clic : valeur par défaut   ·   Molette : pas à pas",
};

const EN: Strings = Strings {
    subtitle: "tape machine",
    presets: [
        "Default",
        "Master: light glue",
        "Master: clean, 30 ips",
        "1970s warmth",
        "1980s polish",
        "Soft acoustic",
        "Velvet vocal",
        "Pushed drums",
        "Round bass",
        "Parallel saturation",
        "Lo-fi, 7.5 ips",
        "Worn tape",
        "Valves: vocal",
        "Valves: squashed drums",
        "Valves: master",
    ],
    custom: "Custom",
    preset_tip: "Ready-made settings. A preset leaves the output and \"Gain link\" alone.\nIf music was just played, Input is set from its level.",
    previous_tip: "Previous preset",
    auto: "Auto",
    auto_tip: "Sets Input from the level of what was just played, so that the loud passages reach on the tape\nthe level the preset calls for (0 VU with no preset).",
    auto_waiting_tip: "Play a loud passage for a few seconds: the plugin measures the level of the track,\nthen this button sets Input by itself.",
    next_tip: "Next preset",
    link: "Gain link",
    link_tip: "The output goes down as much as the input goes up: set the saturation without changing the volume.",
    language_tip: "Interface language",
    speed: "SPEED",
    speed_tip: "Tape speed, in inches per second.\n7.5: deep lows, soft highs, more hiss.\n15: the usual studio speed.\n30: cleaner and more open, with a higher head bump.",
    formula: "TAPE",
    formula_tip: "Kind of tape.\nModern: more headroom, cleaner.\nClassic: the studio standard of the 70s and 80s.\nVintage: saturates sooner, warmer, more hiss.",
    formulas: ["Modern", "Classic", "Vintage"],
    input: "INPUT",
    input_tip: "Level sent to the tape. The harder it is driven, the more the tape compresses and colours.\nAim around 0 VU for a light colour, +3 and above to saturate.",
    glue: "GLUE",
    iron: "IRON",
    iron_tip: "The iron of the transformers of the valve limiter: what it adds to the lows, the more so as the note is low and loud.\n×1 (the mark): the real cores. Above, cores that many times smaller, which saturate sooner: the bottom thickens, then gets dirty. At ×0, no iron at all.\nDoes nothing with the limiter on Soft.",
    glue_tip: "Holds the level sent to the tape, the same way on both channels: it holds the mix together and rounds off the attacks.\nWith the valve limiter (on the left), this knob is its threshold: the higher, the more the limiter works.\nThe bar under the knob shows how much the level is brought down.",
    limiter: "LIMITER",
    limiter_tip: "What holds the level when Glue is turned up.\nSoft: a light compression, which lets the attacks through.\n1 to 6: a valve limiter of the late 50s, the one vocals and drums went through\nin the studios of the 60s. It catches the peaks in a fraction of a millisecond, and its valves colour\nall the more as it brings the level down. The figure is the position of its release time switch:\n1: 0.3 s   ·   2: 0.8 s   ·   3: 2 s   ·   4: 5 s\n5: 2 s after a peak, up to 10 s if the level stays high\n6: 0.3 s after a peak, up to 25 s if the level stays high",
    limiter_soft: "Soft",
    valves: "valves",
    releases: ["0.3 s", "0.8 s", "2 s", "5 s", "2 to 10 s", "0.3 to 25 s"],
    reduction_tip: "How much the glue brings the level down, in decibels (the bar is full at 12 dB).\nThe mark and the figure hold the deepest reduction for a moment.",
    warmth: "WARMTH",
    warmth_tip: "Colour of the electronics of the machine: body in the low mids (around 180 Hz),\nsofter highs and even harmonics. This is the control heard the most on a voice.",
    lows: "LOWS",
    lows_tip: "Low-end bump of the playback head. Its frequency depends on the speed.",
    highs: "HIGHS",
    highs_tip: "Playback equalisation of the highs: dark to the left, bright to the right.",
    flutter: "WOW",
    flutter_tip: "Wow and flutter: the small speed variations of the tape.",
    hiss: "HISS",
    hiss_tip: "Tape hiss. At zero it is switched off.",
    mix: "MIX",
    mix_tip: "Share of the processed signal. The original signal is delayed by as much, with no offset.",
    output: "OUTPUT",
    output_tip: "Output level.",
    output_linked_tip: "Output level, on top of the input compensation (\"Gain link\").",
    output_meter_tip: "Peak level at the output, from −48 to 0 dBFS. The figure holds the highest peak for a moment.\nThe red light stays on once the output has gone over 0 dBFS: click to put it out.",
    left: "L",
    right: "R",
    meter_tip: "Level sent to the tape. 0 VU = −18 dBFS.\nThe lamp lights up when the tape saturates heavily.",
    hints: "Drag: adjust   ·   Shift + drag: fine   ·   Double-click: default value   ·   Wheel: step by step",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locales_are_recognised() {
        assert_eq!(Lang::from_locale("fr_FR.UTF-8"), Some(Lang::Fr));
        assert_eq!(Lang::from_locale("en-GB"), Some(Lang::En));
        assert_eq!(Lang::from_locale("de_DE"), None);
        assert_eq!(Lang::from_setting("fr"), Lang::Fr);
        assert_eq!(Lang::Fr.next().next(), Lang::Fr);
    }
}
