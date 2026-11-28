# NEXUS DJ — 1.0 Professional Edition

**▶ Essayer dans le navigateur (ordinateur ou téléphone) : https://sanctimaps-gif.github.io/DJ/** — version web : le même moteur audio (Rust compilé en WebAssembly) avec morceaux de démo ; vos fichiers restent sur votre appareil.

Logiciel DJ desktop deux platines (Windows 10/11, macOS) : lecture simultanée de deux morceaux, table de mixage, effets, analyse musicale (BPM, tonalité, Camelot), bibliothèque SQLite, gestion des clés USB, contrôleurs MIDI. Fonctionne entièrement hors ligne, sur vos fichiers locaux (disque, SSD externe, clé USB). Aucun service de streaming.

![Capture](docs/img/nexus-dj.png)

## Ce qui est livré

| Élément | Emplacement |
|---|---|
| Moteur audio natif (Rust) | `engine/` — crates `dsp`, `media`, `analysis`, `library`, `engine` |
| Application (Electron + React + TypeScript + Vite + Tailwind + Zustand) | `app/` |
| Base de données SQLite + migrations | `engine/crates/library/src/schema.rs` |
| Tests (≈ 100 Rust, 18 unitaires UI, 22 E2E Electron) | `engine/crates/*/tests`, `app/tests`, `app/e2e` |
| Fixtures audio (MP3, WAV, FLAC, AIFF, AAC, M4A/ALAC, OGG, 96 kHz, mono, corrompus) | `engine/fixtures/` (régénérables : `scripts/make_fixtures.py`) |
| Packaging (NSIS Windows, DMG macOS, AppImage Linux) | `app/electron-builder.yml`, `.github/workflows/build.yml` |
| Documentation | `docs/` |

Documentation :

- [Guide utilisateur](docs/GUIDE_UTILISATEUR.md)
- [Guide de dépannage audio](docs/DEPANNAGE_AUDIO.md)
- [Contrôleurs MIDI](docs/MIDI.md)
- [Architecture et protocole](docs/ARCHITECTURE.md)
- [Rapport de tests et validations restantes](docs/TESTS.md)
- [Licences tierces](THIRD_PARTY_LICENSES.md)

## Commandes façon Rekordbox (ajoutées)

- **Pads de performance** : HOT CUE (A à H, nom + couleur), BEAT JUMP (±1, ±4, ±8, ±16 temps), BEAT LOOP (1/4 à 32 temps).
- **SLIP** : la lecture continue en arrière-plan pendant un scratch, une boucle ou un hot cue maintenu, puis reprend là où le morceau serait.
- **KEY SYNC** (accorde la tonalité sur l’autre platine), **MASTER / BEAT SYNC** (l’autre platine suit le tempo), **MT** (key lock), **Q**, **TAP** (BPM au tapotement), **VINYL BRAKE**.
- **VOCAL / INST / BASS / DRUMS** : coupures par isolation **approximative** (filtres et analyse des transitoires). Ce n’est pas une séparation par IA comme les « stems » de Rekordbox : la voix est atténuée, pas parfaitement retirée.
- **● REC** : enregistrement du mix (WAV dans `%APPDATA%\NEXUS DJ\data\recordings` sur l’application Windows ; fichier téléchargé dans la version navigateur).
- Bibliothèque : colonnes pochette et note (étoiles cliquables) ; **section Ordinateur** (Edge/Chrome) pour parcourir les dossiers de l’ordinateur et de la clé USB, et raccourcis Musique / Bureau / Téléchargements / lecteurs dans l’application Windows.
- **Tout sur un seul écran** : platines, mixer et bibliothèque visibles ensemble, sans défilement ; glisser un morceau de la liste vers une platine.

## Fonctionnalités (toutes reliées au moteur audio)

- **2 platines indépendantes** : play/pause, cue type CDJ (preview au maintien), pitch ±8/16/50 %, key lock (time-stretch WSOLA, tonalité préservée), changement de tonalité ±12 demi-tons, pitch bend, sync tempo + phase (et sync permanent), 8 hot cues (couleur, nom), loops (auto 1/4 à 32 temps, in/out, reloop, ½, ×2, mémorisation), beat jump, quantize, retour au début. Le chargement d’une platine n’interrompt jamais l’autre.
- **Jog wheels** : rotation synchronisée sur la position réelle (33⅓ tr/min), mode **Vinyl** (scratch réel : la main déplace la tête de lecture, le son suit), mode **CDJ** (pitch bend en lecture, scrub audible à l’arrêt), recherche rapide (Maj).
- **Mixer** : gain, EQ 3 bandes isolateur (kill total, Linkwitz-Riley 24 dB/oct), filtre LPF/HPF résonant, volume, VU-mètres crête/RMS + clip, PFL, crossfader (progressif, rapide, personnalisé, inversion), master avec **limiteur look-ahead** anti-saturation, sortie casque (cue/master, split).
- **Préécoute** sur canaux d’une carte multicanale ou sur un second périphérique ; si impossible, l’interface l’indique clairement.
- **Effets** (3 par platine) : Echo, Reverb, Filter, Flanger, Phaser, Delay, Noise — Dry/Wet, 2 paramètres, synchro BPM, queues d’écho naturelles.
- **Analyse** : BPM (précision < 0,05 BPM sur les tests), grille rythmique (< 1 ms), tonalité + Camelot + Open Key, transitoires, loudness, waveform 3 bandes mise en cache. Corrections manuelles conservant les valeurs détectées.
- **Bibliothèque** : import dossier/fichiers/clé USB, tri multicritère, recherche, filtres (BPM, tonalité, Camelot, artiste, genre), recherche harmonique, playlists, favoris, historique, récents, fichiers manquants, explorateur, sauvegarde/restauration. Les fichiers ne sont jamais copiés ni supprimés.
- **USB** : détection, espace libre, exploration, import, déconnexion sans plantage (lecture en cours poursuivie depuis la mémoire), morceaux marqués indisponibles, **restauration automatique des chemins** au retour (même si la lettre de lecteur change), éjection sécurisée.
- **MIDI** : détection à chaud, profils intégrés **Pioneer DDJ-400 / DDJ-FLX4** (activés au branchement, voyants compris), assistant « Configurer ma platine » pour tout contrôleur MIDI, import des mappings Mixxx, mapping personnalisable, apprentissage (MIDI learn), profils sauvegardés. Fonctionne aussi sur le site (Edge/Chrome, Web MIDI).
- **Raccourcis clavier** configurables avec détection des conflits.
- **Paramètres** : audio (API, périphérique, fréquence, buffer, canaux master/casque, son test), interface (thème, luminosité, tailles, couleurs, disposition), bibliothèque, contrôleurs, général (langue FR/EN, démarrage, sauvegarde, historique).

## Version web (GitHub Pages)

L’adresse ci-dessus ouvre l’application elle-même (dossier `web/`, construit par `cd app && npm run build:web`).

- Moteur : le code temps réel des platines, du mixer et des effets est **le même** que celui de l’application desktop, compilé en WebAssembly et exécuté dans un AudioWorklet. Décodage, tags et analyse (BPM, tonalité, waveform) tournent dans un Web Worker.
- Bibliothèque stockée dans le navigateur (IndexedDB) : les morceaux importés ne quittent pas l’appareil.
- Mise en page téléphone automatique (onglets Mix / Bibliothèque).
- Limites de la version web, affichées dans l’interface : préécoute casque séparée seulement si le navigateur voit une carte son 4 canaux (ex. DDJ-400), pas de gestion des clés USB ni d’explorateur de disques ; MIDI uniquement sous Edge/Chrome. Sur iPhone, touchez l’écran d’accueil pour activer le son ; le bouton silencieux de l’iPhone peut couper le son du navigateur.

## Installer NEXUS DJ comme une application sur Windows

**Option 1 — en 30 secondes, depuis le navigateur (Chrome ou Edge)**

1. Ouvrez https://sanctimaps-gif.github.io/DJ/ dans **Microsoft Edge** ou **Google Chrome**.
2. Cliquez sur le bouton **⬇ Installer l’application** en haut de NEXUS DJ, ou sur l’icône d’installation à droite de la barre d’adresse (petit écran avec une flèche). Dans Edge : menu **…** → **Applications** → **Installer ce site en tant qu’application**. Dans Chrome : menu **⋮** → **Caster, enregistrer et partager** → **Installer la page en tant qu’application**.
3. NEXUS DJ s’ouvre dans sa propre fenêtre, avec une icône sur le Bureau, dans le menu Démarrer et la barre des tâches (clic droit → Épingler). Il démarre aussi sans connexion Internet.

Pour la désinstaller : Paramètres Windows → Applications → NEXUS DJ → Désinstaller.

**Option 2 — l’application desktop complète (recommandée pour mixer en public)**

Téléchargez l’installateur `NEXUS-DJ-Setup-1.0.0-x64.exe` (onglet *Actions* du dépôt GitHub → dernier « build » → artefact `nexus-dj-windows`), lancez-le et suivez l’assistant. Elle ajoute ce que le navigateur ne permet pas : sortie casque séparée sur carte son multicanale, gestion et éjection des clés USB, explorateur de disques, contrôleurs MIDI, moteur audio natif à plus faible latence. L’installateur n’étant pas signé, Windows SmartScreen peut afficher « Windows a protégé votre ordinateur » → **Informations complémentaires** → **Exécuter quand même**.

## Musiques conservées sans la clé USB

- **Application desktop** : quand vous importez depuis une clé USB ou un disque externe, les fichiers sont **copiés** dans le dossier de NEXUS DJ (`%APPDATA%\NEXUS DJ\data\music`) — option *Paramètres → Bibliothèque → Morceaux des clés USB*, activée par défaut. Retirer la clé ne change rien : morceaux, hot cues, boucles et playlists restent disponibles. Pour des morceaux déjà importés : clic droit → *Copier dans l’application*. Les fichiers de la clé ne sont jamais modifiés ni supprimés.
- **Version web / application installée depuis le navigateur** : les morceaux importés sont toujours copiés dans le stockage de l’application ; ils restent après retrait de la clé.

## Installation (utilisateur)

- **Windows** : exécuter `NEXUS-DJ-Setup-1.0.0-x64.exe` (artefact `nexus-dj-windows` du workflow CI), ou décompresser `NEXUS-DJ-1.0.0-win-x64.zip` et lancer `NEXUS DJ.exe`. Les binaires ne sont pas signés : SmartScreen peut demander « Exécuter quand même ».
- **macOS** : ouvrir le `.dmg` (artefact `nexus-dj-macos`), glisser NEXUS DJ dans Applications, puis clic droit → Ouvrir la première fois (application non notarisée).

## Compilation (développeur)

Prérequis : Rust stable (≥ 1.80), Node.js 22, (Linux : `libasound2-dev`).

```bash
# Moteur + tests
cd engine && cargo test --workspace --release

# Application
cd app
npm ci
npm run build:engine     # compile le moteur en release et le copie dans app/resources/bin
npm run build            # renderer (Vite) + process principal (tsc)
npm start                # lance l’application
npm test                 # tests unitaires UI (Vitest)
npm run e2e              # tests E2E Electron (Linux headless : xvfb-run -a npm run e2e)

# Installateurs
npm run dist:win         # sous Windows (NSIS + zip). Depuis Linux : cible x86_64-pc-windows-gnu + Wine requis pour NSIS
npm run dist:mac         # sous macOS (DMG)
```

Mode développement à chaud : `npm run dev`.
Variables utiles : `NEXUS_NULL_AUDIO=1` (sortie silencieuse, sans carte son), `NEXUS_USER_DATA=<dossier>` (profil isolé).

## État du projet — honnêteté sur ce qui est validé

- Tous les tests automatisés passent localement et sur GitHub Actions : tests Rust, tests UI, 22 tests E2E Electron. Le job « Windows installer (NSIS) » construit sur un runner Windows natif l’installateur `NEXUS-DJ-Setup-1.0.0-x64.exe` et le zip portable (artefact `nexus-dj-windows` de l’onglet Actions).
- **macOS** : le job DMG est prêt dans `.github/workflows/build.yml`, mais les runners macOS sont annulés immédiatement sur ce dépôt (non disponibles pour le compte). Le DMG se construit sur un Mac avec `npm run dist:mac`, ou en activant les runners macOS de GitHub Actions. La version macOS n’a donc pas encore été compilée ni testée.
- **Non validé sur matériel réel** (l’environnement de développement n’a ni carte son ni contrôleur) : sortie sur interface audio réelle, latence mesurée, préécoute sur carte multicanale, déconnexion physique d’une carte son ou d’une clé USB, contrôleurs MIDI physiques. Ces points sont implémentés et testés par simulation, la liste des validations matérielles à faire est dans [docs/TESTS.md](docs/TESTS.md).
- Limites connues : pas d’ASIO (Windows : WASAPI) ; HE-AAC non pris en charge par Symphonia ; analyse BPM pensée pour des tempos constants ; profil DDJ-400 testé en MIDI simulé, pas encore sur l’appareil physique.
