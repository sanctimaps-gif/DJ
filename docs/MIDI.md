# Contrôleurs MIDI

NEXUS DJ détecte les ports d’entrée MIDI au démarrage et toutes les 3 secondes (branchement à chaud). Tous les ports détectés sont ouverts. Les messages sont traités dans le moteur natif, sans passer par l’interface, pour une latence minimale.

> Aucun modèle de contrôleur n’est « certifié » : NEXUS DJ n’a pas encore été validé sur un contrôleur physique. Les mappings se créent par apprentissage ou s’importent.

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

Mixer et navigation : `mixer.crossfader`, `mixer.master`, `mixer.cue_mix`, `mixer.headphone`, `browser.scroll` (encodeur), `browser.up`, `browser.down`.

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

- Pas de retour LED (sortie MIDI) dans cette version.
- Pas de « shift » matériel ni de mappings scriptés ; prévus via l’architecture (les actions sont des chaînes, extensibles dans `engine/crates/engine/src/controller/handlers.rs`).
- Jog : la sensibilité est fixée à 128 crans par tour ; certains contrôleurs ont une résolution différente (le scratch sera plus ou moins rapide).

## Validation à faire avec un contrôleur réel

Play/Cue, jog en scratch (sensibilité et latence), pitch 14 bits si disponible, EQ/crossfader sans saut de valeur, branchement/débranchement à chaud.
