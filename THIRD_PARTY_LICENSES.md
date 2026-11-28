# Licences des composants tiers

NEXUS DJ est un logiciel propriétaire. Il utilise les composants suivants, dont les licences autorisent un usage commercial. Les textes complets sont fournis par chaque projet (dossiers `node_modules/*/LICENSE`, `~/.cargo/registry/.../LICENSE*`, `LICENSES.chromium.html` dans l’application packagée).

## Moteur (Rust)

| Composant | Usage | Licence |
|---|---|---|
| Symphonia | décodage audio | MPL-2.0 (copyleft au niveau fichier : les fichiers Symphonia modifiés devraient être publiés ; aucun n’est modifié) |
| CPAL | E/S audio | Apache-2.0 |
| Rubato | rééchantillonnage | MIT |
| Lofty | métadonnées | MIT / Apache-2.0 |
| rusqlite + SQLite | base de données | MIT / domaine public |
| RustFFT | FFT d’analyse | MIT / Apache-2.0 |
| rtrb | ring buffer temps réel | MIT / Apache-2.0 |
| midir | MIDI | MIT |
| sysinfo | volumes | MIT |
| walkdir, xxhash-rust, crossbeam-channel, serde, serde_json, base64, anyhow, log | utilitaires | MIT / Apache-2.0 / Unlicense |

Le time-stretch WSOLA, l’analyse musicale, les filtres et effets sont des implémentations originales de NEXUS DJ.

## Application

| Composant | Licence |
|---|---|
| Electron (Chromium, Node.js) | MIT (+ licences Chromium, cf. LICENSES.chromium.html) |
| React, React DOM | MIT |
| Zustand | MIT |
| Tailwind CSS | MIT |
| Vite, TypeScript, Vitest, electron-builder (outils de build) | MIT / Apache-2.0 |

## Codecs et brevets

- MP3 : brevets expirés.
- AAC : le décodage AAC-LC est fourni par Symphonia ; la distribution commerciale d’un décodeur AAC peut relever de licences de brevets (Via Licensing) selon les pays. À vérifier avant commercialisation.
- FLAC, Vorbis, ALAC, PCM : libres.
