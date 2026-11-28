# Architecture de NEXUS DJ

## Vue d’ensemble

```
┌──────────────────────── Electron ────────────────────────┐
│ Renderer (sandbox, contextIsolation, pas de Node)         │
│  React + TypeScript + Zustand + Tailwind                  │
│  Canvas 2D : waveforms, jogs, VU (requestAnimationFrame)  │
│        │ window.nexus.request(cmd, args)  ▲ événements    │
│ Preload (contextBridge, API explicite)    │               │
│        ▼ ipcMain.handle('engine:request') │               │
│ Main : validation IPC (liste blanche), dialogues,         │
│        protocole nexus-art://, supervision du moteur      │
└────────┬───────────────────────────────────▲─────────────┘
         │ stdin  JSON-lines (requêtes)       │ stdout (réponses + événements)
┌────────▼───────────────────────────────────┴─────────────┐
│ nexus-engine (processus natif Rust)                        │
│  Thread contrôle ── ring buffer SPSC (rtrb) ──► Thread audio│
│   │  ▲ statut 100 Hz / événements RT / buffers à libérer   │
│   ├─ Thread bibliothèque (SQLite)                          │
│   ├─ Pool d’analyse (BPM, tonalité, waveform)              │
│   ├─ Threads de chargement (décodage + rééchantillonnage)  │
│   ├─ Thread périphériques (flux CPAL, non-Send)            │
│   ├─ Surveillance des volumes (USB) · Entrées MIDI (midir) │
│   └─ Écrivain stdout                                       │
└────────────────────────────────────────────────────────────┘
```

### Choix techniques documentés

| Décision | Choix | Raison |
|---|---|---|
| Liaison Electron ↔ Rust | **Processus séparé + JSON-lines sur stdio** | Isolation des pannes (un plantage de l’UI n’arrête pas le son et inversement, redémarrage automatique du moteur), aucun module natif à recompiler pour chaque version d’Electron, protocole explicite et testable en ligne de commande. Le surcoût (< 1 ms) ne touche que le contrôle, jamais le signal audio. |
| E/S audio | **CPAL 0.15** | WASAPI (Windows), CoreAudio (macOS), ALSA (Linux) ; formats f32/i16/i32/u16. ASIO non inclus (SDK Steinberg propriétaire). |
| Décodage | **Symphonia 0.5** (MPL-2.0) | Pur Rust : MP3, WAV, FLAC, AIFF, AAC-LC (ADTS/MP4), ALAC, Vorbis. Testé sur fixtures réelles. |
| Rééchantillonnage | **Rubato** (sinc, MIT) au chargement | Le morceau est converti une fois à la fréquence du moteur ; aucune conversion en temps réel. |
| Métadonnées / pochettes | **Lofty** | ID3v2, Vorbis comments, MP4, AIFF/WAV. |
| Time-stretch (key lock) | **WSOLA maison** (pur Rust) | Aucune contrainte de licence (Rubber Band est GPL/commercial), temps réel, sans allocation. Combiné à un rééchantillonnage pour le changement de tonalité indépendant du tempo. |
| Base de données | **SQLite (rusqlite, bundled)** | Migrations versionnées (`PRAGMA user_version`), WAL, sauvegarde en ligne via l’API backup. |
| Analyse | Flux spectral + autocorrélation + ajustement de grille ; chromagramme + profils Krumhansl-Kessler | Précision mesurée par les tests (voir TESTS.md). |

## Temps réel

- Le thread audio (callback CPAL) n’alloue pas, ne verrouille pas (seul un `try_lock` non bloquant protège le moteur pendant une reconstruction de fréquence ; en cas de conflit il produit du silence), ne fait aucune E/S.
- Les commandes arrivent par un ring buffer SPSC lock-free ; les statuts repartent par un autre. Les buffers de morceaux remplacés sont renvoyés au thread de contrôle pour être libérés hors du callback.
- Traitement interne par blocs de 256 trames ; toutes les mémoires (lignes de retard, réverbération, WSOLA, mixer) sont pré-allouées.
- Les morceaux sont décodés entièrement en mémoire (float 32 bits) : lecture, scratch et boucles sans accès disque, et la lecture continue même si la clé USB est retirée.
- Anti-clic : fondus de 64 échantillons sur les sauts (cue, hot cue, seek), fondu croisé de 128 échantillons aux bouclages, lissage de tous les paramètres.
- Limiteur look-ahead (1,5 ms, −0,3 dBFS) garanti sans dépassement sur le Master, limiteur de protection sur le casque.

## Modules du moteur (correspondance cahier des charges)

| Module demandé | Implémentation |
|---|---|
| AudioEngine | `engine/crates/engine/src/rt/engine.rs` |
| AudioDeviceManager | `engine/crates/engine/src/audio/device.rs` (+ thread `DeviceThread`) |
| DeckEngine | `engine/crates/engine/src/rt/deck.rs` |
| MixerEngine | `engine/crates/engine/src/rt/mixer.rs` |
| EffectsEngine | `engine/crates/dsp/src/effects.rs` (slots pré-alloués) |
| MasterOutput / CueMonitor | routage `Routing` + flux casque secondaire dans `audio/device.rs` |
| AudioMeter | `engine/crates/dsp/src/meter.rs` |

## Gestion des périphériques

- Ouverture : fréquence demandée si supportée, sinon celle par défaut ; buffer fixe demandé, sinon repli sur le buffer par défaut.
- Changement de fréquence : le moteur est reconstruit, les réglages rejoués et les morceaux rechargés à la même position.
- Perte du périphérique (`DeviceNotAvailable`) : détection chaque seconde, réouverture, repli sur le périphérique par défaut puis sur la sortie silencieuse ; retour automatique sur le périphérique préféré dès qu’il réapparaît.
- Préécoute : canaux supplémentaires du même périphérique, ou second périphérique alimenté par un ring buffer avec compensation de dérive. Si aucune configuration valide : `cue_available = false` et message explicite dans l’interface.

## Protocole IPC (extrait)

Requête : `{"id": 7, "cmd": "deck.play", "args": {"deck": 0, "on": true}}`
Réponse : `{"type":"response","id":7,"ok":true,"result":true}`
Événement : `{"type":"event","event":"status","data":{...}}`

Commandes principales :

- `engine.hello`, `engine.status`
- `audio.devices`, `audio.status`, `audio.configure`, `audio.test_tone`
- `deck.load|unload|play|cue|set_cue|seek|seek_relative|pitch|pitch_range|bend|keylock|key_shift|jog|jog_touch|jog_search|jog_mode|sync|sync_lock|quantize|hotcue|hotcue_meta|loop_in|loop_out|loop_toggle|loop_off|auto_loop|loop_scale|loop_set|loop_save|loop_delete|beat_jump|grid`
- `mixer.set` (`gain`, `eq_low|mid|high`, `filter`, `filter_res`, `volume`, `pfl`, `xf_assign`, `crossfader`, `xf_curve`, `master`, `cue_mix`, `headphone`, `split_cue`, `limiter`)
- `fx.set`, `fx.list`
- `library.query|track|stats|distinct|import|add_folder|remove_folder|folders|refresh|analyze|analysis_status|favorite|rating|set_bpm|set_key|update|remove|check_missing|relocate|backup|restore|clear_cache|history_clear|browse`
- `playlist.list|create|rename|delete|add|remove|reorder`
- `volumes.list|eject|tag`
- `settings.get_all|set`
- `midi.devices|actions|learn|set_mapping|get_mapping|profiles|save_profile|delete_profile` (+ `midi.inject` en mode test uniquement)

Événements : `ready`, `status` (≈ 30 Hz), `deck.loading|loaded|analyzed|load_error|hotcues|loop|ended|media_lost`, `analysis.done`, `library.changed|scan_progress|history_changed`, `volumes.changed`, `audio.device`, `midi.devices|message|action|control`, `fx.changed`, `log`.

Chaque argument est validé par le moteur (types, bornes, longueurs, chemins absolus) ; le process principal Electron n’accepte que les familles de commandes listées et refuse `engine.shutdown`.

## Sécurité Electron

`contextIsolation: true`, `nodeIntegration: false`, `sandbox: true`, CSP stricte (`default-src 'self'`, aucun script distant), navigation et nouvelles fenêtres bloquées, permissions web refusées, preload n’exposant qu’une API nommée, vérification de l’origine des appels IPC, protocole `nexus-art://` limité aux empreintes hexadécimales du cache de pochettes. Aucun code n’est téléchargé à l’exécution.

## Base de données

Tables : `tracks`, `artists`, `albums`, `playlists`, `playlist_tracks`, `hot_cues`, `loops`, `analysis` (valeurs détectées **et** corrigées), `audio_devices`, `settings`, `history`, `midi_profiles`, `volumes`, `music_folders`. Migrations dans `schema.rs` (v1 initial, v2 point de cue). Sauvegarde automatique quotidienne (7 conservées) + sauvegarde/restauration manuelle validée (`integrity_check`, copie de sécurité avant restauration).

Identification des fichiers : chemin absolu + chemin relatif au volume + empreinte xxh3-128 (taille, 64 Kio de début et de fin). Identification des volumes : fichier `.nexusdj-volume` (si l’utilisateur l’a demandé), sinon UUID/numéro de série du système, sinon empreinte (libellé, système de fichiers, capacité).

## Extensibilité

- Nouvel effet : ajouter un type dans `EffectKind` et son traitement dans `EffectSlot` (pré-alloué) ; l’UI le liste via `fx.list`.
- Nouvelle commande : un cas dans `controller/handlers.rs`, une ligne dans la liste blanche si nouvelle famille.
- Nouvelle colonne/table : une migration ajoutée à `MIGRATIONS`.
- Plus de platines : `NUM_DECKS` est une constante ; l’UI et le mixer sont paramétrés par index.
