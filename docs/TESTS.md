# Rapport de tests — NEXUS DJ 1.0

## Comment lancer

```bash
cd engine && cargo test --workspace --release          # ≈ 100 tests Rust
cd app && npm test                                       # 18 tests unitaires (Vitest)
cd app && npm run build:engine && npm run build && xvfb-run -a npm run e2e   # 22 scénarios E2E
```

Les tests E2E pilotent la **vraie application Electron** et le **vrai moteur natif** (sortie audio « null » : le moteur calcule réellement le signal, seul l’envoi vers une carte son est remplacé). Ils passent aussi sur l’application **packagée** (`NEXUS_E2E_EXECUTABLE=release/linux-unpacked/nexus-dj`).

Les tests du graphe audio (`engine/crates/engine/tests/engine_offline.rs`) rendent le signal et **mesurent le résultat** (détection de fréquences par Goertzel, RMS, crêtes) : on vérifie ce qui sort, pas seulement l’état interne.

## Couverture des 25 tests obligatoires

| # | Exigence | Test(s) automatisé(s) | Résultat |
|---|---|---|---|
| 1 | Chargement Deck A | `t01_t02_load_both_decks`, protocole `full_session_over_ipc`, E2E « chargement platine A » | ✅ |
| 2 | Chargement Deck B | idem + E2E menu contextuel | ✅ |
| 3 | Lecture simultanée | `t03_simultaneous_playback` (440 Hz et 660 Hz présents dans le Master), E2E | ✅ |
| 4 | Pause indépendante | `t04_…` (B en pause, A continue ; chargement de B sans interruption de A, bloc RMS minimal vérifié), E2E | ✅ |
| 5 | Cue | `t05_cue_cdj_behaviour` (pose, preview au maintien, retour), E2E | ✅ |
| 6 | Crossfader | `t06_crossfader` (extrémités exclusives, centre équilibré, courbe rapide), tests de courbes DSP, E2E glisser | ✅ |
| 7 | EQ | `t07_eq_kills_band` (kill 60 Hz / 6 kHz), `eq::tests` (planéité ±0,03, kill, boost), E2E KILL | ✅ |
| 8 | Gain | `t08_t09_gain_and_volume` (rapport ×0,5 mesuré) | ✅ |
| 9 | Volume | idem (fader bas = silence, loi audio x²), E2E fader → Master silencieux | ✅ |
| 10 | Pitch | `t10_…` (+8 % → 1080 Hz et vitesse ×1,08 ; key lock → 1000 Hz conservés ; transposition +12 → 2 kHz ; pitch bend +4 %), WSOLA `stretch::tests`, E2E fader | ✅ |
| 11 | Synchronisation | `t11_sync_matches_tempo_and_phase` (tempo exact, phase < 2 %, sync permanent), E2E | ✅ |
| 12 | Waveforms | `waveform::tests` (bandes cohérentes, sérialisation), `deck.loaded` contient la waveform (protocole), cache disque | ✅ |
| 13 | BPM | `tempo::tests` (85, 100, 120, 124, 128, 140, 174, 126,5 BPM ; erreur < 0,05), fichiers réels MP3/FLAC/M4A/WAV | ✅ |
| 14 | Tonalité | `key::tests` (La mineur, Do majeur, Fa# mineur, silence), fichiers réels | ✅ |
| 15 | Camelot | `camelot::tests` (table, Open Key, parsing, règles harmoniques), tests UI `harmonic` | ✅ |
| 16 | Hot cues | `t16_hot_cues` (pose, saut, quantize, suppression, événements), persistance SQLite (`hot_cues_and_loops_persist`), E2E | ✅ |
| 17 | Loops | `t17_loops_and_beat_jump` (auto-loop, bouclage sans clic mesuré, ½, sortie, in/out, beat jump), E2E | ✅ |
| 18 | Effets | `t18_effects_alter_signal` (les 7 effets modifient le signal, restent bornés, signal sec rétabli), `effects::tests` (écho à 125 ms, queue de réverbération, stabilité) | ✅ |
| 19 | Playlists | `playlists_crud_and_order`, protocole, E2E | ✅ |
| 20 | Tri et recherche | `search_sort_and_filters` (BPM ±, Camelot, multicritère, filtres, échappement LIKE), E2E | ✅ |
| 21 | Importation USB | `import_folder_reads_metadata_and_skips_non_audio` (volume simulé), `usb_…` | ✅ (simulé) |
| 22 | Déconnexion USB | `usb_disconnect_and_reconnect_at_new_mount_point` (indisponibles, playlists/cues conservés, restauration à un nouveau point de montage) | ✅ (simulé) |
| 23 | Sauvegarde SQLite | `backup_and_restore`, persistance après réouverture, migrations v1→v2 | ✅ |
| 24 | Restauration | `backup_and_restore` (y compris rejet d’une sauvegarde invalide), protocole | ✅ |
| 25 | Sorties audio | `routing_to_multichannel_device` (Master 1-2, casque 3-4), `t25_pfl_cue_bus_independent_of_master` (PFL absent du Master, split cue), `master_never_clips_with_hot_input` | ✅ (graphe) / ⏳ matériel |

### Formats audio (décodage réellement testé)

`engine/crates/media/tests/formats.rs` : MP3, WAV, FLAC, AIFF, AAC (M4A et ADTS), ALAC, OGG Vorbis, WAV 96 kHz float + rééchantillonnage, mono, identité bit à bit des formats sans perte, fichier corrompu, fichier non audio, fichier absent, métadonnées + pochette, annulation. Testé sous Linux ; le CI exécute les mêmes tests sous Windows et macOS si les runners sont disponibles (le décodeur est en Rust pur, indépendant de l’OS).

### Stabilité

`stability_long_random_session` : **10 minutes de signal** avec deux platines, une commande aléatoire toutes les 50 ms (pitch, key lock, boucles, sauts, hot cues, EQ, filtre, crossfader, effets, jog, sync, transposition) : aucune valeur non finie, aucun échantillon > 0 dBFS, positions toujours valides. Rendu en ≈ 30 s (≈ 20× le temps réel) sur la machine de CI ; pire bloc de 50 ms traité en ≈ 19 ms.

### Sécurité / robustesse

- Validation IPC (main et moteur) : commandes inconnues, index hors bornes, valeurs non finies, chemins relatifs, tailles excessives — testés (Vitest + protocole + E2E).
- Fichier manquant au chargement : erreur propre, la platine garde son morceau précédent.
- Moteur : redémarrage automatique en cas d’arrêt (supervision Electron).

## Intégration continue (GitHub Actions)

| Job | Statut |
|---|---|
| Engine tests (Rust, Ubuntu) | ✅ |
| App tests (Vitest + 22 E2E Electron sous Xvfb) | ✅ |
| Windows installer (NSIS + zip, windows-latest) | ✅ installateur produit |
| macOS DMG | ⛔ runner macOS non disponible sur ce dépôt (job annulé au démarrage) |

## Validations matérielles restant à effectuer

L’environnement de développement ne dispose ni de carte son, ni de clé USB physique, ni de contrôleur MIDI. Les points suivants sont **implémentés mais non validés sur matériel** :

1. Lecture réelle sur interface audio Windows (WASAPI) et macOS (CoreAudio) ; mesure de latence aux buffers 128/256/512.
2. Préécoute sur carte multicanale (sorties 3-4) et sur second périphérique (dérive d’horloge sur une longue session).
3. Débranchement / rebranchement physique de la carte son en cours de lecture.
4. Clé USB physique : détection, libellé, espace libre, éjection (Windows : PowerShell Shell.Application, macOS : `diskutil eject`), rebranchement sur une autre lettre.
5. Contrôleur MIDI : apprentissage, jog (sensibilité), latence.
6. Session de 2 heures sur machine cible (dérive mémoire, charge DSP).
7. Installateur NSIS sur Windows 10 et 11 ; DMG sur macOS Intel et Apple Silicon.

## Contrôleur DDJ-400 (version web, MIDI simulé)

`node app/e2e/web-midi-e2e.mjs <dossierSortie>` (site servi sur http://127.0.0.1:8765/web/) : remplace Web MIDI et la sortie audio du navigateur par une fausse DDJ-400 et vérifie la détection du profil, la sortie 4 canaux, LOAD, PLAY + voyant, tempo 14 bits, mixer, hot cue + voyant, boucle, scratch au jog (11 tests). Côté desktop : `cargo test -p nexus-engine --test protocol` (`ddj400_profile_drives_the_engine`).

À valider sur l’ppareil réel : sens du fader de tempo, sensibilité du jog, voyants, nombre de canaux de la carte son vus par Windows.
