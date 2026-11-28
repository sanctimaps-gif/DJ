// Shared types mirroring the engine protocol (see docs/ARCHITECTURE.md).

export interface Meter {
  peak_l: number;
  peak_r: number;
  rms_l: number;
  rms_r: number;
  clip: boolean;
}

export interface DeckStatus {
  loaded: boolean;
  load_id: number;
  track_id: number;
  playing: boolean;
  position: number;
  duration: number;
  speed: number;
  pitch: number;
  pitch_range: number;
  bpm: number;
  current_bpm: number;
  first_beat: number;
  keylock: boolean;
  key_shift: number;
  cue_point: number;
  loop_active: boolean;
  loop_start: number;
  loop_end: number;
  loop_in_pending: number;
  hot_cues: (number | null)[];
  sync_lock: boolean;
  quantize: boolean;
  jog_touched: boolean;
  vinyl_mode: boolean;
  scratching: boolean;
  end_reached: boolean;
  slip: boolean;
  slip_active: boolean;
  slip_position: number;
  braking: boolean;
  beat_phase: number;
  meter: Meter;
}

export interface MixerStatus {
  crossfader: number;
  master: number;
  cue_mix: number;
  headphone: number;
  master_meter: Meter;
  cue_meter: Meter;
  limiter_gain: number;
  pfl: boolean[];
}

export interface EngineStatus {
  decks: DeckStatus[];
  mixer: MixerStatus;
  dsp_load: number;
  dsp_load_max: number;
  frames_rendered: number;
  sample_rate: number;
}

export interface TrackRow {
  id: number;
  path: string;
  title: string;
  artist: string;
  album: string;
  genre: string;
  year: number | null;
  duration: number;
  bpm: number | null;
  camelot: string;
  key_name: string;
  rating: number;
  favorite: boolean;
  play_count: number;
  last_played: number | null;
  available: boolean;
  analyzed: boolean;
  artwork: string;
  comment: string;
  bitrate: number | null;
  added_at: number;
  entry_id: number | null;
  played_at: number | null;
}

export interface AnalysisRecord {
  version: number;
  bpm_detected: number | null;
  bpm_corrected: number | null;
  bpm_confidence: number | null;
  first_beat: number | null;
  grid_corrected: number | null;
  key_detected: string;
  key_corrected: string | null;
  key_confidence: number | null;
  loudness_db: number | null;
  peak: number | null;
  transients: number[];
  analyzed_at: number;
}

export interface HotCue {
  slot: number;
  position: number;
  color: string;
  name: string;
}

export interface SavedLoop {
  slot: number;
  start: number;
  end: number;
  name: string;
  color: string;
}

export interface Playlist {
  id: number;
  name: string;
  parent_id: number | null;
  position: number;
  track_count: number;
  duration: number;
}

export interface VolumeInfo {
  key: string;
  label: string;
  mount_point: string;
  removable: boolean;
  total_bytes: number;
  available_bytes: number;
  file_system: string;
}

export interface ActiveAudio {
  backend: string;
  host: string;
  device: string;
  sample_rate: number;
  buffer_size: number | null;
  channels: number;
  latency_ms: number;
  sample_format: string;
  cue_available: boolean;
  cue_device: string;
  cue_message: string;
}

export interface DeviceInfo {
  host: string;
  name: string;
  max_channels: number;
  sample_rates: number[];
  default_sample_rate: number;
  buffer_min: number | null;
  buffer_max: number | null;
  is_default: boolean;
}

export type CueRouting =
  | { mode: 'none' }
  | { mode: 'same_device'; left: number; right: number }
  | { mode: 'device'; host: string | null; device: string; left: number; right: number };

export interface AudioConfig {
  host: string | null;
  device: string | null;
  sample_rate: number | null;
  buffer_size: number | null;
  master_left: number;
  master_right: number;
  cue: CueRouting;
  null: boolean;
}

export type Source =
  | { type: 'collection' }
  | { type: 'playlist'; id: number }
  | { type: 'favorites' }
  | { type: 'history' }
  | { type: 'recent' }
  | { type: 'missing' }
  | { type: 'folder'; path: string }
  | { type: 'volume'; key: string };

export interface SortSpec {
  column: string;
  desc: boolean;
}

export interface TrackQuery {
  source: Source;
  search: string;
  bpm_min?: number | null;
  bpm_max?: number | null;
  camelot: string[];
  artist?: string | null;
  genre?: string | null;
  available_only: boolean;
  sort: SortSpec[];
  limit?: number;
}

export interface MappingEntry {
  kind: 'note' | 'cc' | 'pitchbend';
  channel: number;
  data1: number;
  action: string;
  control: 'button' | 'absolute' | 'relative_twos' | 'relative_offset';
  invert?: boolean;
  scale?: number;
  msb14?: boolean;
  led?: boolean;
}

export interface MidiMessage {
  kind: 'note_on' | 'note_off' | 'cc' | 'pitch_bend';
  channel: number;
  data1: number;
  value: number;
  value14: number;
}

export interface FxSlotState {
  kind: string;
  on: boolean;
  wet: number;
  p1: number;
  p2: number;
  beats: number;
  bpm_sync: boolean;
}
