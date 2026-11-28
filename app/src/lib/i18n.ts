// Minimal i18n: French (default) and English for the main UI labels.
import { useUi } from '../store/ui';

const fr = {
  library: 'Bibliothèque',
  collection: 'Collection',
  favorites: 'Favoris',
  history: 'Historique',
  recent: 'Récemment lus',
  missing: 'Fichiers manquants',
  playlists: 'Playlists',
  folders: 'Dossiers',
  explorer: 'Explorateur',
  usb: 'Clés USB / disques',
  search: 'Rechercher titre, artiste, album, genre, tonalité…',
  importFolder: 'Importer un dossier',
  importFiles: 'Importer des fichiers',
  analyze: 'Analyser',
  refresh: 'Actualiser',
  settings: 'Paramètres',
  title: 'Titre',
  artist: 'Artiste',
  album: 'Album',
  duration: 'Durée',
  key: 'Tonalité',
  genre: 'Genre',
  year: 'Année',
  path: 'Chemin',
  loadA: 'Charger sur A',
  loadB: 'Charger sur B',
  harmonicFor: 'Compatibles avec',
  filters: 'Filtres',
  newPlaylist: 'Nouvelle playlist',
  eject: 'Éjecter',
  noTrack: 'Aucun morceau chargé',
  dropHere: 'Glissez un morceau ici',
  headphones: 'Casque',
  master: 'Master',
  crossfader: 'Crossfader',
};

type Dict = typeof fr;

const en: Dict = {
  library: 'Library',
  collection: 'Collection',
  favorites: 'Favorites',
  history: 'History',
  recent: 'Recently played',
  missing: 'Missing files',
  playlists: 'Playlists',
  folders: 'Folders',
  explorer: 'Explorer',
  usb: 'USB keys / drives',
  search: 'Search title, artist, album, genre, key…',
  importFolder: 'Import folder',
  importFiles: 'Import files',
  analyze: 'Analyze',
  refresh: 'Refresh',
  settings: 'Settings',
  title: 'Title',
  artist: 'Artist',
  album: 'Album',
  duration: 'Time',
  key: 'Key',
  genre: 'Genre',
  year: 'Year',
  path: 'Path',
  loadA: 'Load to A',
  loadB: 'Load to B',
  harmonicFor: 'Compatible with',
  filters: 'Filters',
  newPlaylist: 'New playlist',
  eject: 'Eject',
  noTrack: 'No track loaded',
  dropHere: 'Drop a track here',
  headphones: 'Headphones',
  master: 'Master',
  crossfader: 'Crossfader',
};

const dicts: Record<string, Dict> = { fr, en };

export function useT() {
  const lang = useUi((s) => s.prefs.language);
  const d = dicts[lang] ?? fr;
  return (k: keyof Dict) => d[k];
}
