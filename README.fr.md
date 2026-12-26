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
- Dans Bitwig Studio sous Linux (CLAP) : le plugin se charge, sur plusieurs pistes à la fois.
- **Le réglage à l'oreille est en cours.** Le dosage des effets est parti de chiffres publiés pour
  des machines de studio. La première écoute a trouvé les presets inaudibles sur des pistes
  faibles : l'entrée se règle maintenant d'après le niveau mesuré de la piste, les presets poussent
  davantage la bande et le réglage Chaleur a été ajouté. Le réglage Colle est venu ensuite. Rien de
  tout cela n'a encore été écouté.
- **Trois corrections plus récentes changent le son, et n'ont pas été écoutées non plus.** Les
  tables du dosage n'ont pas été touchées, mais :
  - avec Pleurage au-dessus de 0 %, les aigus ne sont plus ternis : l'ancienne lecture du retard de
    pleurage perdait en moyenne 1,4 dB à 15 kHz et 3,3 dB à 20 kHz (à 48 kHz), et cette perte
    fluctuait. Le réglage par défaut (Pleurage à 15 %) est donc un peu plus brillant tout en haut ;
  - Colle n'écoute plus en dessous de 100 Hz, donc elle retient moins qu'avant un mix chargé en
    grave : la bande reçoit plus de niveau et sature davantage sur le grave ;
  - avec Mix entre 0 et 100 % et Pleurage au-dessus de 0 %, le signal d'origine ondule maintenant en
    hauteur avec le signal traité. Rien ne filtre en peigne, mais la part d'origine n'est plus
    l'entrée à l'échantillon près : un test d'annulation contre la piste intacte ne s'annule plus
    (il s'annule toujours à 0 %).
- **Le limiteur à lampes est le dernier arrivé, et n'a presque pas été écouté.** Une première
  écoute sur un master dans Bitwig Studio l'a trouvé correct ; ses trois presets ne sont pas
  réglés à l'oreille, et le réglage Fer, ajouté depuis, n'a pas été écouté. Le reste a été
  vérifié par le calcul : bande passante et distorsion tiennent dans les chiffres de la notice du
  Fairchild 670, ses courbes statiques sont à 1,2 dB (écart quadratique moyen) de celles de cette
  notice, ses temps de retour sont ceux du circuit. Aucune comparaison avec un vrai appareil n'a
  été faite. Il a été mesuré à côté d'une émulation du commerce du même appareil, avec les mêmes
  signaux : les deux courbes de limitation au seuil maximum sont à moins de 0,5 dB l'une de
  l'autre. Pour lui faire de la place, la latence est passée de 144 à 192 échantillons à 48 kHz,
  quel que soit le limiteur choisi.

## Ce que fait le plugin

Le signal suit le chemin d'une vraie machine :

1. **Entrée** règle le niveau envoyé sur la bande. **Colle** compresse ensuite ce niveau en
   douceur, de la même façon sur les deux canaux : un taux de 3:1 au plus, un coude doux, une
   attaque de 3 ms qui laisse passer le tout début d'un coup, et un relâchement qui dépend du
   programme (un coup isolé est relâché en un dixième de seconde, un passage dense est tenu environ
   une seconde, pour que le niveau ne pompe pas). Elle n'écoute pas en dessous de 100 Hz : une note
   de basse ou une grosse caisse ne fait pas baisser tout le mix. Cet étage est un choix de
   conception, pas un phénomène qui se produit sur l'oxyde.
   À la place de cette compression douce, **Limiteur** met un limiteur à lampes de la fin des années
   50, celui par lequel passaient voix et batteries avant la bande dans les studios des années 60 :
   voir [Le limiteur à lampes](#le-limiteur-à-lampes).
2. L'égalisation d'enregistrement relève les aigus avant la bande : ils saturent donc les premiers.
   C'est ce qui adoucit cymbales et sifflantes quand on pousse une bande.
3. **La bande.** Une bande polarisée suit la courbe de saturation douce de son oxyde, et une partie
   de son aimantation prend du retard (hystérésis, d'après le modèle de Jiles-Atherton). Il en sort
   surtout de l'harmonique 3, un peu d'harmonique 2, et une compression qui s'installe
   progressivement. Cet étage tourne à 176,4 kHz ou plus, pour que les harmoniques ne se replient
   pas dans la bande audio.
4. L'égalisation de lecture défait l'étape 2.
5. **L'amplificateur de lecture** (Chaleur) remplit le bas-médium, adoucit le haut et, en décalant
   le point de fonctionnement de la bande, ajoute des harmoniques pairs. Sur une voix ou une
   guitare, c'est ce qui s'entend en premier : la bosse de grave est trop basse pour les toucher.
6. **La tête de lecture** atténue l'extrême aigu, fait une bosse dans le grave et laisse s'éteindre
   l'octave la plus basse. Les trois se déplacent avec la vitesse de la bande.
7. **Le souffle**, différent sur chaque canal.
8. **Le pleurage**, identique sur les deux canaux, qui partagent le même défilement.

Chiffres pour la bande de référence (« Classique ») à 15 ips avec Chaleur et Colle à 0 %, mesurés avec `examples/measure.rs` :

| Niveau sur la bande | Gain | Harmonique 3 |
|---|---|---|
| 0 VU (−18 dBFS) | 0,0 dB | 0,8 % |
| +6 VU | −0,1 dB | 1,7 % |
| +9 VU | −0,4 dB | 2,7 % |
| +12 VU | −0,9 dB | 4,5 % |
| +18 VU | −3,4 dB | 10,8 % |

### Le limiteur à lampes

Les positions 1 à 6 de **Limiteur** suivent le circuit du Fairchild 670 tel que le décrit
P. Raffensperger dans « Toward a Wave Digital Filter Model of the Fairchild 670 Limiter »
(DAFx-12, 2012) : la lampe, les transformateurs (spires, inductances, capacités), la chaîne de
commande et les six réseaux de temps viennent de cet article. Les rapports de spires concordent
avec ceux des transformateurs de remplacement vendus pour l'appareil (1+1:9+9 en entrée, 9+9:1+1
en sortie, 1:17+17 vers la commande), dont les chiffres publiés donnent la résistance des
enroulements et le niveau que chaque noyau accepte (+24 dBu à 50 Hz en entrée, +30 dBu en sortie,
sur de l'acier au silicium). Le code est écrit pour Bobine ; rien n'est
repris d'un autre plugin.

- **Le transformateur d'entrée** monte la ligne vers les grilles. Son inductance de fuite et la
  capacité de son secondaire fixent le haut de la bande, son inductance magnétisante le bas.
  Son noyau prend son courant magnétisant à travers les 600 Ω de la ligne : ce que le fer fait à
  ce courant manque sur les grilles, si bien que plus la note est grave, plus elle est colorée.
- **Les lampes.** Deux moitiés symétriques de triodes à pente variable (6386), dont le gain baisse
  quand leur grille est polarisée plus négativement. Le courant de plaque suit la formule ajustée
  dans l'article sur la fiche technique de la lampe.
- **Le transformateur de sortie** ramène la ligne de 600 Ω sur les plaques. La tension des plaques
  bouge donc avec le signal, à l'encontre du courant : cette contre-réaction locale fixe le gain de
  l'étage et l'essentiel de sa distorsion. Elle est résolue à chaque échantillon, avec les lampes
  (méthode de Newton), à 176,4 kHz ou plus. Son inductance magnétisante dérive le grave, d'autant
  plus que les lampes sont retenues (leur résistance de plaque monte) : sous une limitation
  profonde, le bas s'allège d'un demi-décibel à 20 Hz. Son noyau est résolu avec les lampes, dans
  la même équation.
- **Le fer des deux transformateurs.** Un noyau fait deux choses au courant qu'il prend. Il
  sature : passé un certain flux, le courant s'envole. Et il a de l'hystérésis : une part du
  courant va avec le sens dans lequel le flux bouge, et se retourne sur une courte distance quand
  ce sens change, ce qui dessine le cycle du fer, avec ses petits cycles à l'intérieur. C'est la
  part irréversible du modèle de Jiles-Atherton, écrite avec le flux comme donnée. Elle ne dépend
  pas de la vitesse, donc son effet suit le flux, qui est la tension divisée par la fréquence :
  0,3 % d'harmonique 3 à 30 Hz et 0,1 % à 50 Hz à 0 VU, rien de mesurable venant du fer à 1 kHz ;
  dix décibels de moins en entrée, dix de moins par rapport à la note ; 0,9 % à 30 Hz à +18 dBm, et
  quelques pour cent à 50 Hz au-delà du niveau pour lequel le noyau d'entrée est donné. Les petits
  signaux trouvent aussi les noyaux un peu plus raides que les grands, comme avec un vrai acier.
  Ces chiffres sont ceux du limiteur seul ; **Fer** prend les noyaux pour plus petits, afin d'en
  entendre davantage.
- **La commande** écoute la *sortie* à travers son propre transformateur (le canal le plus fort,
  et tient les deux pareillement) : un étage qui ignore ce qui est sous son seuil, un gain, un
  redresseur qui charge un condensateur à travers une petite résistance (l'attaque, 0,2 à 0,4 ms),
  lequel se vide dans une grande (le retour). Il n'y a pas de taux fixe : la courbe se plie de plus
  en plus, jusqu'à une vraie limitation.
- **Les six positions** sont les six réseaux de l'article. Les temps de retour annoncés pour
  l'appareil d'origine : 0,3 s, 0,8 s, 2 s, 5 s ; en 5, 2 s après un pic et jusqu'à 10 s si le
  niveau reste fort ; en 6, 0,3 s après un pic et jusqu'à 25 s. Mesuré sur le modèle, pour revenir
  aux deux tiers : 0,13 s, 0,36 s, 1,05 s, 2,1 s ; en 5, de 0,5 s (après 50 ms de signal) à 3,1 s
  (après 10 s) ; en 6, de 0,11 s à 7,9 s.

Ce que cela donne, mesuré sur le modèle seul :

| | Modèle | Notice de l'appareil |
|---|---|---|
| Bande passante | −0,2 dB à 40 Hz, −0,7 dB à 15 kHz (−0,6 dB à 20 Hz, −2,2 dB à 20 kHz) | 40 Hz à 15 kHz à ±1 dB |
| Harmonique 3 à 1 kHz, sans limitation | 0,02 % à 0 VU, 0,5 % à +18 dBm | moins de 1 % jusqu'à +18 dBm |
| Harmonique 3 à 30 Hz, sans limitation | 0,3 % à 0 VU, 0,9 % à +18 dBm | |
| Harmonique 3 à 1 kHz, retenu de 9 dB | 0,3 % | |
| Harmoniques pairs | aucun | |
| Courbes de limitation | à 1,2 dB (écart quadratique moyen, 3,0 dB au pire) des trois courbes de la notice, lues à l'œil sur une figure de l'article | |

**Colle est son seuil.** Sous le seuil, le limiteur a un gain de un : aucun gain n'est rattrapé,
c'est **Sortie** qui s'en charge. Réduction mesurée sur une sinusoïde tenue à 1 kHz :

| Colle | 0 VU | +4 VU | +8 VU | +12 VU |
|---|---|---|---|---|
| 25 % | 0,0 dB | 0,2 dB | 1,5 dB | 4,3 dB |
| 50 % | 0,1 dB | 1,0 dB | 3,5 dB | 6,7 dB |
| 75 % | 0,3 dB | 2,0 dB | 4,9 dB | 8,0 dB |
| 100 % | 0,7 dB | 2,8 dB | 5,9 dB | 8,8 dB |

À 100 %, la limitation commence un décibel sous 0 VU et tient la sortie vers +3 VU.

Trois choses ne viennent pas du circuit, et sont de mon choix :

- le gain de la chaîne de commande, huit fois celui de l'article, ce qui rapproche au mieux les
  courbes de la notice ;
- la position du réglage interne du seuil (« DC threshold »), que la notice laisse à celui qui
  aligne l'appareil ; le bouton suit en outre la racine carrée de Colle, sans quoi sa première
  moitié ne ferait presque rien ;
- le fer lui-même : la nature de chaque noyau (un alliage au nickel en entrée, au cycle étroit ;
  de l'acier au silicium en sortie, comme la pièce de remplacement, au cycle plus large), la
  largeur des cycles et la brusquerie de la saturation. Ils sont réglés d'après ce que font de
  tels fers, faute de mesure sur l'original ; seul le flux auquel chacun sature vient de chiffres
  publiés.

Ce qui n'est pas modélisé : le condensateur entre les cathodes, pris comme un découplage parfait
(avec les valeurs de l'article le grave tomberait de 3 dB à 40 Hz, là où la notice annonce
1 dB) ; le haut de la bande du transformateur de sortie ; l'alimentation ; l'écart entre les deux moitiés, donc tout
harmonique pair ; le mode latéral/vertical. À la différence de la colle douce, ce limiteur écoute
tout le spectre : une grosse caisse fait baisser tout le mix, comme sur l'original. À 0 %, les
lampes et leurs transformateurs sont hors circuit.

**La bande reste derrière.** Le limiteur à lampes seul est propre (0,02 % à 1 kHz à 0 VU) ; la bande qui
le suit ne l'est pas (0,8 % à 0 VU, plus sa bosse de grave, Chaleur, le pleurage et le souffle).
Pour entendre surtout le limiteur, mettez Chaleur, Graves, Pleurage et Souffle à 0 %, la bande sur
Moderne à 30 ips, et gardez les aiguilles sous 0 VU.

## Réglages

| Réglage | Effet |
|---|---|
| **Entrée** | Niveau envoyé sur la bande, de −12 à +24 dB. Les vumètres l'affichent : autour de 0 VU pour une couleur légère, +3 et plus pour saturer. Le voyant d'un vumètre s'allume quand les crêtes atteignent 16 dB au-dessus de 0 VU (−2 dBFS sur la bande) : éteint au niveau de travail, allumé quand la bande est franchement poussée. **Si les aiguilles restent à gauche, la bande ne fait presque rien** : montez Entrée, ou cliquez sur **Auto**. |
| **Niveau lié** | Retire à la sortie ce que l'entrée ajoute : on règle la saturation sans changer le volume. Actif par défaut. |
| **Vitesse** | 7,5 ips : bosse à 28 Hz, aigus doux (−4 dB à 15 kHz), plus de souffle et de pleurage. 15 ips : bosse à 55 Hz, aigus presque droits. 30 ips : bosse à 110 Hz, aigus ouverts, extrême grave allégé (−4 dB à 30 Hz). |
| **Bande** | Moderne : 3 dB de réserve en plus, moins de souffle. Classique : la référence. Vintage : 3 dB de réserve en moins, plus d'harmonique 2, plus de souffle, aigus plus doux. |
| **Limiteur** | Ce qui tient le niveau quand on monte Colle. Doux : la compression légère décrite plus haut. 1 à 6 : le limiteur à lampes, sur l'une des six positions de son sélecteur de temps de retour, rappelé à côté du titre. On peut passer de l'un à l'autre pendant la lecture. |
| **Colle** | Avec le limiteur doux : compression du niveau envoyé sur la bande, de rien à 3:1, avec compensation du gain (2 dB à 100 %). Avec le limiteur à lampes : son seuil, sans compensation du gain. Dans les deux cas elle agit davantage quand Entrée monte. La barre sous le bouton indique la réduction (pleine à 12 dB) et garde un instant la plus forte, avec son chiffre. |
| **Fer** | Le fer des transformateurs du limiteur à lampes. ×1 (le repère) : les vrais noyaux. Au-delà, des noyaux d'autant de fois plus petits, jusqu'à ×8 : ils saturent plus tôt et leur hystérésis pèse plus, si bien que le bas grossit, puis se salit. En dessous, de moins en moins, jusqu'à ×0 : plus de fer du tout. Il n'agit que sous 100 Hz environ, et la bande, derrière, distord autant de son côté : sur un mix avec basse et grosse caisse, ×1 déplace le son de moins d'un centième (42 dB dessous), ×8 d'environ quatre centièmes (28 dB dessous). Sans effet avec le limiteur sur Doux. |
| **Chaleur** | Couleur de l'électronique. À 100 % : +3,8 dB autour de 200 Hz (une cloche large, encore +2 dB à 80 et 400 Hz), −3,7 dB au-dessus de 5 kHz, et environ 2,5 % d'harmonique 2 à +6 VU. À 0 % il ne reste que la bande. |
| **Graves** | Hauteur de la bosse de grave, jusqu'à 3,5 dB. |
| **Aigus** | Égalisation de lecture au-dessus de 6 kHz, ±6 dB. |
| **Pleurage** | Pleurage et scintillement. À 100 % la vitesse varie d'environ 0,3 % ; 15 % correspond à une machine en bon état. |
| **Souffle** | D'environ −96 dBFS à −56 dBFS. À 0 % il est coupé. |
| **Mix** | Part du signal traité. Le signal d'origine est retardé d'autant et, dès qu'il est mélangé au signal traité, suit le même pleurage : pas de filtrage en peigne. À 0 % il ressort intact ; quand Mix quitte 0 % ou y revient, le signal d'origine met un tiers de seconde à se caler, pour que le passage ne fasse pas de clic. |
| **Sortie** | Niveau de sortie, de −24 à +12 dB. L'indicateur sous le bouton montre le niveau de crête de chaque canal, de −48 à 0 dBFS, et garde un instant le plus haut ; son voyant rouge reste allumé dès que la sortie a dépassé 0 dBFS, jusqu'à ce qu'on clique dessus. |

Glissez un bouton vers le haut ou le bas pour le tourner ; tenez Maj pour un réglage fin ;
double-cliquez pour revenir à la valeur par défaut ; la molette avance pas à pas. Tous les réglages
sont automatisables par l'hôte.

### Presets

Le menu du haut propose des réglages tout faits, et les flèches à côté les font défiler. Un preset
ne touche ni à **Sortie** ni à **Niveau lié**, et remet **Fer** sur ×1.

Le niveau envoyé sur la bande dépend du volume de la piste : un preset ne porte donc pas de gain
d'entrée fixe. Le plugin mesure le niveau de ce qui est joué, avant le gain d'entrée, et un preset
règle **Entrée** pour que les passages forts atteignent le niveau donné dans sa colonne « Niveau
sur la bande ». **Lancez la lecture quelques secondes sur un passage fort avant de choisir un
preset** ; tant que rien n'a été mesuré, le chiffre sert de gain en décibels, ce qui n'est juste
que pour une piste autour de 0 VU (−18 dBFS). Le bouton **Auto**, sous le bouton Entrée, refait ce
réglage à tout moment (vers 0 VU quand les réglages ne sont sur aucun preset). Le menu continue
d'afficher le nom du preset quand Entrée bouge, et affiche « Réglage personnel » dès qu'un autre
bouton est déplacé.

| Preset | Vitesse | Bande | Niveau sur la bande | Colle | Chaleur | Graves | Aigus | Pleurage | Souffle | Mix |
|---|---|---|---|---|---|---|---|---|---|---|
| Par défaut | 15 | Classique | 0 VU | 20 % | 30 % | 50 % | 0 % | 15 % | 10 % | 100 % |
| Master : colle légère | 15 | Classique | +2 VU | 45 % | 25 % | 40 % | 0 % | 10 % | 0 % | 100 % |
| Master : propre, 30 ips | 30 | Moderne | 0 VU | 10 % | 10 % | 30 % | +10 % | 5 % | 0 % | 100 % |
| Chaleur années 70 | 15 | Vintage | +6 VU | 40 % | 70 % | 75 % | −35 % | 25 % | 20 % | 100 % |
| Brillance années 80 | 30 | Classique | +4 VU | 35 % | 35 % | 45 % | +15 % | 8 % | 5 % | 100 % |
| Acoustique douce | 15 | Classique | +4 VU | 30 % | 55 % | 35 % | −20 % | 12 % | 8 % | 100 % |
| Voix veloutée | 15 | Classique | +6 VU | 30 % | 80 % | 20 % | −40 % | 8 % | 0 % | 100 % |
| Batterie poussée | 30 | Classique | +10 VU | 55 % | 30 % | 60 % | 0 % | 5 % | 0 % | 100 % |
| Basse ronde | 15 | Vintage | +7 VU | 45 % | 60 % | 80 % | −30 % | 5 % | 0 % | 100 % |
| Saturation parallèle | 15 | Vintage | +14 VU | 70 % | 50 % | 50 % | 0 % | 10 % | 0 % | 40 % |
| Lo-fi, 7,5 ips | 7,5 | Vintage | +8 VU | 40 % | 60 % | 70 % | −40 % | 60 % | 45 % | 100 % |
| Bande fatiguée | 7,5 | Vintage | +4 VU | 30 % | 50 % | 50 % | −60 % | 85 % | 30 % | 100 % |
| Lampes : voix | 15 | Classique | +4 VU | 75 %, lampes 2 | 50 % | 30 % | −10 % | 8 % | 0 % | 100 % |
| Lampes : batterie écrasée | 30 | Classique | +8 VU | 100 %, lampes 1 | 30 % | 50 % | 0 % | 5 % | 0 % | 100 % |
| Lampes : master | 15 | Classique | +2 VU | 60 %, lampes 5 | 25 % | 40 % | 0 % | 10 % | 0 % | 100 % |

Les presets sont dans `src/presets.rs` et leurs noms dans `src/i18n.rs`. Comme le reste du dosage,
ils ont été fixés d'après des chiffres et pas encore réglés à l'oreille.

## Limites

- **Latence.** Le plugin annonce 184 échantillons à 44,1 kHz, 192 à 48 kHz (4 ms), que l'hôte
  compense, et qui ne change pas avec les réglages. Il n'est pas fait pour l'écoute en direct pendant une prise.
- **Fréquence d'échantillonnage.** La bande et le limiteur à lampes tournent quatre fois plus vite
  que l'hôte jusqu'à 48 kHz, deux fois jusqu'à 96 kHz, et à la fréquence de l'hôte au-delà.
- **Charge processeur.** Le limiteur à lampes triple celle du plugin (de 4 % à 13,5 % d'un cœur
  en stéréo à 48 kHz sur la machine de développement) : ses lampes et les noyaux de ses
  transformateurs sont résolus à chaque échantillon suréchantillonné.
- **Aucune machine à bande précise n'est modélisée.** Bobine reproduit ce que les machines à bande
  ont en commun, avec des ordres de grandeur pris sur des magnétophones de studio. Il ne prétend en
  imiter aucun. Le limiteur à lampes suit un circuit précis, mais n'a été comparé à aucun appareil :
  ce n'est pas une copie certifiée.
- **Crêtes d'échantillons.** Les voyants des vumètres, l'indicateur de sortie et son voyant
  d'écrêtage lisent l'échantillon le plus haut, pas la crête vraie entre les échantillons, qui peut
  être un peu plus haute.
- Pas de diaphonie entre canaux, pas d'effet d'écho, pas de réducteur de bruit.

## Compatibilité

Bobine est un plugin CLAP et VST3 pour pistes mono et stéréo. **Seul Linux x86-64 a été compilé**,
et le seul hôte essayé est Bitwig Studio, avec le plugin CLAP (voir l'état du projet plus haut) ; le
plugin VST3 n'a été chargé dans aucun hôte. Il faut X11 ou XWayland, et OpenGL. L'intégration
continue compile aussi le plugin pour Windows x86-64 (voir Développement) ; personne n'a lancé
cette version dans un hôte. macOS n'est pas compilé.

## Installation depuis les sources

Il faut [Rust](https://rustup.rs) 1.88 ou plus récent, et les paquets de développement ci-dessous
(noms Debian, Ubuntu, Pop!_OS).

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
cargo run --release --example render -- prise.wav 3 [entrée dB] [sortie.wav] [fer]   # un preset sur une prise
BOBINE_DEMO=1 cargo run --release --bin bobine-standalone -- --backend dummy   # l'interface seule
```

Le son est dans `src/machine.rs` (le chemin du signal et les tables de dosage), `src/tape.rs`
(l'aimantation), `src/glue.rs` et `src/valve.rs` (les deux limiteurs), `src/oversample.rs`, `src/flutter.rs` et `src/filters.rs`. Aucun ne dépend du cadre
de plugin. `src/lib.rs` déclare les paramètres et `src/editor.rs` dessine l'interface.

### Intégration continue

`.github/workflows/ci.yml` s'exécute à chaque push et à chaque pull request. Sous Linux x86-64 il
vérifie la mise en forme et les avertissements, lance les tests, crée les plugins, valide la version
CLAP avec clap-validator et met à disposition une archive contenant les deux plugins, le script
d'installation, la licence et les README. Sous Windows x86-64 il lance les tests, crée les plugins, les valide et met à disposition une
archive zip, qui contient `install.bat` : un double-clic copie le plugin CLAP dans
`%LOCALAPPDATA%\Programs\Common\CLAP`, le dossier de l'utilisateur courant, sans droits
d'administrateur (`install.bat vst3` pour le plugin VST3, `install.bat uninstall` pour retirer les
deux). **Personne n'a lancé la version Windows dans un hôte, et ce script n'a jamais été exécuté
sur une machine Windows.** Pousser une étiquette comme `v0.1.0`,
qui doit correspondre à la version de `Cargo.toml`, publie en plus une version avec ces archives et
leurs sommes de contrôle. C'est la version Linux qui décide : si Windows échoue, la version sort
sans son archive. macOS n'est pas compilé.

## À faire

- Écouter dans Bitwig Studio sur de vrais mixages et retoucher le dosage.
- Régler à l'oreille le limiteur à lampes et ses trois presets, et écouter le réglage Fer.
- Essayer le plugin VST3 et la version Windows dans un hôte.
- URL du plugin et première version étiquetée.

## Licence

GPL-3.0-or-later, voir [LICENSE](LICENSE).
