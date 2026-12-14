<img src="docs/logo.svg" alt="Bobine" width="230">

# Bobine

*[English](README.md) · Français*

Une **machine à bande** pour Linux, en plugin CLAP et VST3 : la saturation et la compression douce
de la bande, la bosse de grave de la tête de lecture, des aigus adoucis, le pleurage, le souffle.
Elle se pose sur le master, un groupe ou une piste seule, quand un mixage sonne trop propre et qu'il
lui manque la chaleur d'un magnétophone de studio des années 70 ou 80.

![L'interface de Bobine](docs/bobine.fr.png)

## État du projet

Bobine est tout neuf. Ce qui a été vérifié à ce jour :

- Par les tests automatiques et par la mesure (`examples/measure.rs`) : niveau et distorsion selon
  le niveau d'entrée, réponse en fréquence à chaque vitesse, niveau du souffle, profondeur du
  pleurage, alignement du signal d'origine, comportement à 44,1, 48, 96 et 192 kHz, réglages
  extrêmes.
- À la main : l'interface, dans le binaire autonome.
- **Pas encore :** l'écoute dans un hôte. Le dosage des effets a été fixé d'après des chiffres
  publiés pour des machines de studio, pas à l'oreille face à une vraie machine ni face à une autre
  émulation. Il faut s'attendre à le retoucher.

## Ce que fait le plugin

Le signal suit le chemin d'une vraie machine :

1. **Entrée** règle le niveau envoyé sur la bande.
2. L'égalisation d'enregistrement relève les aigus avant la bande : ils saturent donc les premiers.
   C'est ce qui adoucit cymbales et sifflantes quand on pousse une bande.
3. **La bande.** Une bande polarisée suit la courbe de saturation douce de son oxyde, et une partie
   de son aimantation prend du retard (hystérésis, d'après le modèle de Jiles-Atherton). Il en sort
   surtout de l'harmonique 3, un peu d'harmonique 2, et une compression qui s'installe
   progressivement. Cet étage tourne à 176,4 kHz ou plus, pour que les harmoniques ne se replient
   pas dans la bande audio.
4. L'égalisation de lecture défait l'étape 2.
5. **La tête de lecture** atténue l'extrême aigu, fait une bosse dans le grave et laisse s'éteindre
   l'octave la plus basse. Les trois se déplacent avec la vitesse de la bande.
6. **Le souffle**, différent sur chaque canal.
7. **Le pleurage**, identique sur les deux canaux, qui partagent le même défilement.

Chiffres pour la bande de référence (« Classique ») à 15 ips, mesurés avec `examples/measure.rs` :

| Niveau sur la bande | Gain | Harmonique 3 |
|---|---|---|
| 0 VU (−18 dBFS) | 0,0 dB | 0,8 % |
| +6 VU | −0,1 dB | 1,7 % |
| +9 VU | −0,4 dB | 2,7 % |
| +12 VU | −0,9 dB | 4,5 % |
| +18 VU | −3,4 dB | 10,8 % |

## Réglages

| Réglage | Effet |
|---|---|
| **Entrée** | Niveau envoyé sur la bande, de −12 à +24 dB. Les vumètres l'affichent : autour de 0 VU pour une couleur légère, +3 et plus pour saturer. Le voyant d'un vumètre s'allume 9 dB au-dessus de 0 VU. |
| **Niveau lié** | Retire à la sortie ce que l'entrée ajoute : on règle la saturation sans changer le volume. Actif par défaut. |
| **Vitesse** | 7,5 ips : bosse à 28 Hz, aigus doux (−4 dB à 15 kHz), plus de souffle et de pleurage. 15 ips : bosse à 55 Hz, aigus presque droits. 30 ips : bosse à 110 Hz, aigus ouverts, extrême grave allégé (−4 dB à 30 Hz). |
| **Bande** | Moderne : 3 dB de réserve en plus, moins de souffle. Classique : la référence. Vintage : 3 dB de réserve en moins, plus d'harmonique 2, plus de souffle, aigus plus doux. |
| **Graves** | Hauteur de la bosse de grave, jusqu'à 3,5 dB. |
| **Aigus** | Égalisation de lecture au-dessus de 6 kHz, ±6 dB. |
| **Pleurage** | Pleurage et scintillement. À 100 % la vitesse varie d'environ 0,3 % ; 15 % correspond à une machine en bon état. |
| **Souffle** | D'environ −96 dBFS à −56 dBFS. À 0 % il est coupé. |
| **Mix** | Part du signal traité. Le signal d'origine est retardé d'autant : pas de filtrage en peigne. |
| **Sortie** | Niveau de sortie, de −24 à +12 dB. |

Glissez un bouton vers le haut ou le bas pour le tourner ; tenez Maj pour un réglage fin ;
double-cliquez pour revenir à la valeur par défaut ; la molette avance pas à pas. Tous les réglages
sont automatisables par l'hôte.

### Points de départ

- **Master, une colle légère :** 15 ips, Classique, Entrée réglée pour que les aiguilles tournent
  autour de 0 VU, Graves 50 %, Pleurage 10 à 15 %.
- **Chaleur années 70 :** 15 ips, Vintage, aiguilles vers +3 VU, Graves 60 %, Aigus −20 %,
  Pleurage 20 %, Souffle 20 %.
- **Batterie ou basse, poussée :** 30 ips, Classique, aiguilles à +6 VU et plus, Graves au goût.
- **Lo-fi :** 7,5 ips, Vintage, Pleurage à 50 % et plus.

## Limites

- **Latence.** Le plugin annonce 136 échantillons à 44,1 kHz, 144 à 48 kHz (3 ms), que l'hôte
  compense. Il n'est pas fait pour l'écoute en direct pendant une prise.
- **Fréquence d'échantillonnage.** La bande tourne quatre fois plus vite que l'hôte jusqu'à 48 kHz,
  deux fois jusqu'à 96 kHz, et à la fréquence de l'hôte au-delà.
- **Aucune machine précise n'est modélisée.** Bobine reproduit ce que les machines à bande ont en
  commun, avec des ordres de grandeur pris sur des magnétophones de studio. Il ne prétend en imiter
  aucun.
- Pas de diaphonie entre canaux, pas d'effet d'écho, pas de réducteur de bruit.

## Compatibilité

Bobine est un plugin CLAP et VST3 pour pistes mono et stéréo. **Seul Linux x86-64 a été compilé** ;
aucun hôte n'a encore été essayé. Il faut X11 ou XWayland, et OpenGL. Le cadre utilisé (nih-plug)
gère aussi Windows et macOS, où le plugin n'a jamais été compilé.

## Installation depuis les sources

Il faut [Rust](https://rustup.rs) et les paquets de développement ci-dessous (noms Debian, Ubuntu,
Pop!_OS).

```sh
sudo apt install build-essential pkg-config \
    libx11-dev libx11-xcb-dev libxcursor-dev libxcb1-dev libxcb-icccm4-dev libxcb-dri2-0-dev \
    libxkbcommon-dev libgl-dev libasound2-dev libjack-jackd2-dev
```

```sh
cargo xtask bundle bobine --release
cp packaging/install.sh target/bundled/ && target/bundled/install.sh        # CLAP, dans ~/.clap
# ou : target/bundled/install.sh vst3                                       # VST3, dans ~/.vst3
```

N'installez qu'un des deux formats pour éviter les doublons dans la liste de l'hôte, puis relancez
le scan des plugins.

## Développement

```sh
cargo test --lib                              # les tests
cargo run --release --example measure 48000   # réponse, distorsion, bruit et charge processeur
BOBINE_DEMO=1 cargo run --release --bin bobine-standalone -- --backend dummy   # l'interface seule
```

Le son est dans `src/machine.rs` (le chemin du signal et les tables de dosage), `src/tape.rs`
(l'aimantation), `src/oversample.rs`, `src/flutter.rs` et `src/filters.rs`. Aucun ne dépend du cadre
de plugin. `src/lib.rs` déclare les paramètres et `src/editor.rs` dessine l'interface.

## À faire

- Écouter dans Bitwig Studio sur de vrais mixages et retoucher le dosage.
- Valider le plugin CLAP avec clap-validator.
- URL du plugin et archive de publication.

## Licence

GPL-3.0-or-later, voir [LICENSE](LICENSE).
