export type RecordingState = 
  | 'idle'
  | 'recording'
  | 'paused'
  | 'processing'
  | 'inserting'
  | 'completed'
  | 'failed';

export interface ForegroundWindowInfo {
  hwnd: number;
  title: string;
  process_name: string;
}

export interface RecordingStateResponse {
  is_recording: boolean;
  is_paused: boolean;
  is_processing: boolean;
  target_app: string;
  target_title: string;
  duration_ms: number;
}

export interface AudioDeviceInfo {
  name: string;
  is_default: boolean;
}

export interface HistoryItem {
  id: string;
  timestamp: string;
  duration_ms: number;
  raw_text: string;
  cleaned_text: string;
  target_app: string;
  word_count: number;
  style: string;
  provider: string;
}

export interface DictionaryItem {
  id: string;
  word: string;
  replacement: string;
  category: string;
  created_at: string;
}

export interface SnippetItem {
  id: string;
  trigger: string;
  expansion: string;
  description: string;
  created_at: string;
}

export interface MeetingItem {
  id: string;
  title: string;
  timestamp: string;
  duration_sec: number;
  transcript: string;
  summary: string;
  decisions: string[];
  action_items: string[];
}

export interface AnalyticsSummary {
  total_words: number;
  total_dictations: number;
  today_words: number;
  estimated_minutes_saved: number;
  average_wpm: number;
}

export interface LocalSpeechModelInfo {
  id: string;
  name: string;
  size_mb: number;
  ram_required_mb: number;
  description: string;
  is_downloaded: boolean;
  file_path: string;
  tier?: string;
  latency_ms?: number;
  wer_benchmark?: string;
  quantization?: string;
  tags?: string[];
  parameters?: string;
}

export interface LocalLlmModelInfo {
  id: string;
  name: string;
  size_mb: number;
  ram_required_mb: number;
  description: string;
  is_downloaded: boolean;
  file_path: string;
  tier?: string;
  latency_ms?: number;
  context_tokens?: number;
  quantization?: string;
  tags?: string[];
  parameters?: string;
}

export interface OfflineSystemStatus {
  is_offline_ready: boolean;
  active_stt_engine: string;
  active_llm_engine: string;
  vad_enabled: boolean;
  memory_allocated_mb: number;
  cpu_threads: number;
  metal_or_cuda_available: boolean;
  model_downloaded?: boolean;
  runtime_available?: boolean;
  hotkey_error?: string | null;
}

export interface AppSettings {
  hotkey: string;
  hold_to_talk: string;
  style: string;
  language: string;
  local_stt_model: string;
  local_llm_model: string;
  custom_stt_path: string;
  custom_llm_path: string;
  vad_enabled: string;
  vad_auto_stop?: string;
  silence_cutoff_ms: string;
  continuation_stitching?: string;
  auto_insert: string;
  use_clipboard: string;
  restore_clipboard_delay_ms: string;
  audio_retention: string;
  theme: string;
  audio_device: string;
  remove_filler_words?: string;
  remove_repeated_words?: string;
  remove_self_corrections?: string;
  clean_sentences?: string;
  custom_filler_words?: string;
  [key: string]: string | undefined;
}

export interface CloudProviderMeta {
  id: string;
  name: string;
  description: string;
  default_model: string;
  supported_models: string[];
  docs_url: string;
  requires_custom_endpoint: boolean;
  requires_key?: boolean;
}

export interface OllamaStatus {
  is_running: boolean;
  version: string;
  endpoint: string;
  error?: string;
}

export interface OllamaModelItem {
  name: string;
  size_bytes: number;
  size_human: string;
  modified_at: string;
  parameter_size?: string;
  quantization_level?: string;
  size?: number;
  digest?: string;
}

export type AiOperatingMode = 'Local' | 'Cloud' | 'Hybrid';

export interface TaskRoutingRule {
  engine_type: 'local' | 'cloud';
  provider_id: string;
  model: string;
}

export interface AiRouterConfig {
  mode: AiOperatingMode;
  default_local_model: string;
  default_cloud_provider: string;
  default_cloud_model: string;
  ollama_endpoint: string;
  custom_endpoint?: string;
  task_rules: Record<string, TaskRoutingRule>;
  allow_cloud_fallback: boolean;
}

export interface NetworkAuditEvent {
  id: string;
  timestamp: string;
  destination: string;
  is_local: boolean;
  request_type: string;
  status: string;
  latency_ms: number;
  approx_tokens: number;
}

export type PageId =
  | 'dashboard'
  | 'live-dictation'
  | 'history'
  | 'dictionary'
  | 'snippets'
  | 'writing-styles'
  | 'meeting-assistant'
  | 'local-models'
  | 'cloud-providers'
  | 'ai-router'
  | 'privacy-center'
  | 'analytics'
  | 'settings';
