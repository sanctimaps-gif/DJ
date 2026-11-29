# Contrôleurs MIDI

NEXUS DJ détecte les ports d’entrée MIDI au démarrage et toutes les 3 secondes (branchement à chaud). Tous les ports détectés sont ouverts. Les messages sont traités dans le moteur natif, sans passer par l’interface, pour une latence minimale.

**Version web (site)** : le même système fonctionne dans le navigateur grâce à Web MIDI — **Microsoft Edge ou Google Chrome** (Firefox et Safari ne le permettent pas ou mal). Au premier chargement, le navigateur demande « Autoriser l’accès aux appareils MIDI » : répondez **Autoriser**. Le branchement à chaud est géré.

## Toutes les platines : 3 façons

1. **Profil intégré automatique** : Pioneer DDJ-400 et DDJ-FLX4 (la FLX4 utilise la même table MIDI que la DDJ-400 pour les commandes principales).
2. **Assistant « Configurer ma platine »** (Paramètres → Contrôleurs) : fonctionne avec n’importe quel contrôleur MIDI (Pioneer, Numark, Hercules, Denon, Reloop, Traktor, Roland…). Il demande de bouger chaque commande (PLAY, CUE, SYNC, jog, tempo, volume, EQ, filtre, casque, LOAD, boucles, 4 hot cues par platine, crossfader, navigation), détecte tout seul le type (bouton, fader 7 ou 14 bits, encodeur), et « Passer » saute ce que votre platine n’a pas. Le profil est enregistré au nom du contrôleur et **rechargé automatiquement à chaque branchement**.
3. **Importer un mapping Mixxx (.midi.xml)** : le logiciel libre Mixxx publie des mappings pour la plupart des contrôleurs du marché. NEXUS DJ reprend toutes les commandes directes (lecture, cue, sync, mixer, EQ, filtre, crossfader, hot cues, boucles, sauts, navigation, voyants). Les commandes que Mixxx gère par script (souvent les jogs et la touche Shift) ne peuvent pas être reprises : le nombre ignoré est affiché, complétez-les avec l’assistant ou l’apprentissage.

Les contrôleurs « HID » sans MIDI (rares, ex. certains anciens Traktor Kontrol) ne sont pas pris en charge.

## Pioneer DDJ-400 (profil intégré)

Branchez la DDJ-400 en USB : le profil « Pioneer DDJ-400 » s’active tout seul (message « Profil intégré activé »), dans l’application comme sur le site. Aucun fichier à importer. Il est utilisé même si la platine porte un autre nom (toute « DDJ » / « Pioneer »), ou si elle est reconnue à ses messages (jogs, PLAY, CUE). Un profil personnel ne le remplace que si vous l’avez créé vous-même (assistant, ⇅, « Enregistrer le profil ») ; le bouton « Utiliser le profil intégré DDJ-400 » revient au profil d’origine. Le **moniteur** (Paramètres → Contrôleurs) affiche chaque commande reçue et l’action déclenchée.

| Contrôleur | NEXUS DJ |
|---|---|
| PLAY/PAUSE, CUE, ◀ (retour début), BEAT SYNC (Shift + BEAT SYNC = MASTER / sync lock) | Platine correspondante |
| Jog : dessus = scratch, bord = pitch bend, Shift + jog = recherche rapide | Jog |
| Tempo (14 bits), Trim, EQ Hi/Mid/Low, Volume (14 bits), Filtre CFX, bouton CUE casque | Platine / mixer |
| Crossfader (14 bits) | Crossfader |
| LOOP IN / OUT / RELOOP-EXIT, ½X / 2X, 4 BEAT | Boucles |
| Pads HOT CUE (Shift + pad = effacer), BEAT LOOP (¼ à 32 temps), BEAT JUMP (±1, ±2, ±4, ±8) | Pads |
| Encodeur BROWSE (tourner = sélection, appuyer = charger), LOAD A / LOAD B | Bibliothèque |

**Voyants** : PLAY (fixe en lecture, clignote à l’arrêt), CUE (clignote hors point de cue), SYNC, casque, boucles, pads (hot cues posés, BEAT LOOP / BEAT JUMP), indicateurs de niveau des voies (cc 0x02, canaux 1/2). Tout est renvoyé toutes les 2 secondes, pour corriger un message perdu. Bouton « 💡 Tester les lumières » dans Paramètres → Contrôleurs.

**Synchronisation avec la platine**
- Au branchement, NEXUS DJ demande à la DDJ-400 / FLX4 la position de tous ses faders et boutons (message SysEx Pioneer) : le logiciel démarre dans le même état que la platine. Sur le site, le navigateur demande alors l’accès MIDI « avec messages exclusifs » : acceptez.
- **Pickup (anti-saut)** du fader de tempo et du crossfader : après un SYNC ou un réglage à la souris, bouger le fader ne fait pas sauter la valeur ; il reprend la main quand il atteint la valeur actuelle (un message indique dans quel sens le pousser).
- Voyants : site et application desktop.

**Sens et sensibilité** (Paramètres → Contrôleurs → « Sensibilité de la platine »)
- Boutons ⇅ Tempo / Jogs / Navigation / Filtre / Crossfader : inversent le sens d’un clic ; chaque ligne du mapping a aussi son bouton ⇅.
- Curseurs : pitch bend au bord du jog (×2,5 par défaut), scratch (×1 = vinyle), navigation (morceaux par cran) ; case « tempo sans saut ».

**Son par la DDJ-400** : la DDJ-400 a sa propre carte son (Master sur les sorties 1/2, casque sur 3/4).
- Application desktop : Paramètres → Audio → périphérique « DDJ-400 », Master 1/2, casque 3/4.
- Site : une enceinte branchée sur la sortie MASTER de la platine reçoit le son dès que le site envoie l’audio vers la carte son de la platine. Si le navigateur cache le nom des cartes son, un bandeau « Envoyer le son vers la platine » apparaît en bas : un clic (et « Autoriser » sur la demande du navigateur) suffit. On peut aussi cliquer sur le nom de la sortie, en haut à gauche, pour la changer.
- Site : le son est envoyé automatiquement vers la sortie « DDJ-400 » si le navigateur en révèle le nom ; sinon Paramètres → Audio → **Afficher les noms des sorties audio** puis choisir la DDJ-400 (Edge/Chrome demandent alors une autorisation « micro » uniquement pour dévoiler les noms des cartes son). Si Windows présente la carte en 4 canaux, le casque est séparé (préécoute réelle) ; si elle n’apparaît qu’en stéréo, utilisez le mode **Split** du mixer. Autre solution : choisir la DDJ-400 comme sortie par défaut de Windows.

> Honnêteté : ce profil a été écrit d’après la table MIDI publiée de la DDJ-400 et testé avec des messages MIDI simulés (tests automatiques), pas encore avec une DDJ-400 physique. Si une commande ne répond pas ou est inversée (ex. sens du fader de tempo), corrigez-la par apprentissage (ci-dessous) et enregistrez le profil.

## Apprentissage (MIDI learn)

1. Paramètres → Contrôleurs.
2. Choisissez l’action dans la liste « Apprendre », puis le type de commande :
   - **Bouton** (note on/off ou CC ≥ 64 = appuyé)
   - **Potentiomètre / fader** (CC 0-127, ou pitch bend 14 bits)
   - **Encodeur relatif** (complément à 2 : 1..63 = +, 65..127 = −) ou **centré 64**
3. Bougez la commande : l’association est enregistrée immédiatement.
4. **Enregistrer le profil** pour sauvegarder l’ensemble sous un nom ; **Charger un profil** pour le réactiver.

## Actions disponibles

Pour chaque platine (`a` ou `b`) : `deck.a.play`, `cue`, `sync`, `sync_lock`, `keylock`, `pfl`, `jog` (relatif, 128 crans/tour), `jog_touch` (bouton tactile du plateau), `jog_search`, `pitch` (absolu), `bend_up`, `bend_down`, `eq_high`, `eq_mid`, `eq_low`, `gain`, `filter`, `volume`, `loop_in`, `loop_out`, `loop_toggle`, `loop_halve`, `loop_double`, `auto_loop_4`, `auto_loop_8`, `beatjump_back`, `beatjump_fwd`, `load`, `hotcue.1` … `hotcue.8`, `hotcue_delete.1` … `hotcue_delete.8`.

Effets : `fx.a.1.on`, `fx.a.1.wet`, `fx.a.1.p1` (slots 1 à 3, platines a/b).

Aussi : `start` (retour au début), `slip`, `brake`, `loop.0.25` … `loop.32` (boucle de N temps), `jump.-8` … `jump.8` (saut de N temps).

Mixer et navigation : `mixer.crossfader`, `mixer.master`, `mixer.cue_mix`, `mixer.headphone`, `browser.scroll` (encodeur), `browser.up`, `browser.down`, `browser.load_focused` (charge la sélection sur la platine libre).

## Format d’un mapping (JSON)

```json
[
  { "kind": "note", "channel": 0, "data1": 11, "action": "deck.a.play",  "control": "button" },
  { "kind": "note", "channel": 0, "data1": 12, "action": "deck.a.cue",   "control": "button" },
  { "kind": "cc",   "channel": 0, "data1": 33, "action": "deck.a.jog",   "control": "relative_twos" },
  { "kind": "note", "channel": 0, "data1": 54, "action": "deck.a.jog_touch", "control": "button" },
  { "kind": "cc",   "channel": 0, "data1": 0,  "action": "deck.a.pitch", "control": "absolute", "invert": false },
  { "kind": "cc",   "channel": 6, "data1": 31, "action": "mixer.crossfader", "control": "absolute" }
]
```

- `kind` : `note`, `cc`, `pitchbend` ; `channel` : 0-15 (canal MIDI 1-16) ; `data1` : numéro de note / CC.
- `invert` : inverse le sens (faders de pitch, encodeurs).
- Le pitch suit la convention platine : valeur 0 = +plage, 127 = −plage.

## Limites actuelles

- Retour LED : boutons (notes) seulement, pour les entrées du mapping marquées `"led": true`.
- Pas de « shift » matériel ni de mappings scriptés ; prévus via l’architecture (les actions sont des chaînes, extensibles dans `engine/crates/engine/src/controller/handlers.rs`).
- Jog : sensibilité par défaut 128 crans par tour, réglable par entrée avec `"scale"` (tours par cran ; DDJ-400 : 1/720).
- Faders 14 bits : `"msb14": true` (MSB sur `data1`, LSB sur `data1 + 32`, convention Pioneer).

## Validation à faire avec un contrôleur réel

Play/Cue, jog en scratch (sensibilité et latence), pitch 14 bits si disponible, EQ/crossfader sans saut de valeur, branchement/débranchement à chaud.
