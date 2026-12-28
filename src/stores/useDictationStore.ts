import { create } from 'zustand';
import { api, onAudioLevel, onDictationEvent } from '../lib/tauri';
import { ForegroundWindowInfo, RecordingState } from '../types';
import { useWorkspaceStore } from './useWorkspaceStore';

interface DictationStore {
  state: RecordingState;
  audioLevel: number;
  durationMs: number;
  targetApp: ForegroundWindowInfo | null;
  rawText: string;
  cleanedText: string;
  errorMessage: string | null;
  timerInterval: ReturnType<typeof setInterval> | null;
  unlistenAudio: (() => void) | null;
  listenersInitialized: boolean;

  initListeners: () => () => void;
  startRecording: () => Promise<void>;
  stopRecording: () => Promise<void>;
  pauseRecording: () => Promise<void>;
  resumeRecording: () => Promise<void>;
  cancelRecording: () => Promise<void>;
  reset: () => void;
  setAudioLevel: (lvl: number) => void;
}

let autoResetTimer: ReturnType<typeof setTimeout> | null = null;

const scheduleAutoReset = (ms = 2500) => {
  if (autoResetTimer) {
    clearTimeout(autoResetTimer);
  }
  autoResetTimer = setTimeout(() => {
    const current = useDictationStore.getState();
    if (current.state === 'failed' || current.state === 'completed') {
      useDictationStore.setState({
        state: 'idle',
        audioLevel: 0,
        durationMs: 0,
        errorMessage: null,
      });
    }
    autoResetTimer = null;
  }, ms);
};

/** Advances durationMs in real time, standing still while recording is paused. */
const startDurationTimer = () => {
  let last = Date.now();
  return setInterval(() => {
    const now = Date.now();
    const elapsed = now - last;
    last = now;
    const { state, durationMs } = useDictationStore.getState();
    if (state === 'recording') {
      useDictationStore.setState({ durationMs: durationMs + elapsed });
    }
  }, 100);
};

export const useDictationStore = create<DictationStore>((set, get) => ({
  state: 'idle',
  audioLevel: 0,
  durationMs: 0,
  targetApp: null,
  rawText: '',
  cleanedText: '',
  errorMessage: null,
  timerInterval: null,
  unlistenAudio: null,
  listenersInitialized: false,

  setAudioLevel: (lvl) => set({ audioLevel: lvl }),

  initListeners: () => {
    if (get().listenersInitialized) {
      return () => {};
    }
    set({ listenersInitialized: true });

    // Query initial backend state on mount to prevent any desync
    api.getRecordingState().then((backendState) => {
      if (backendState && backendState.is_recording && backendState.duration_ms < 3_600_000) {
        const { timerInterval, unlistenAudio } = get();
        if (timerInterval) clearInterval(timerInterval);
        if (unlistenAudio) unlistenAudio();

        const timer = startDurationTimer();

        const unlisten = onAudioLevel((level) => {
          set({ audioLevel: level });
        });

        set({
          state: backendState.is_paused ? 'paused' : 'recording',
          durationMs: backendState.duration_ms,
          targetApp: {
            hwnd: 0,
            title: backendState.target_title,
            process_name: backendState.target_app,
          },
          timerInterval: timer,
          unlistenAudio: unlisten,
          errorMessage: null,
        });
      } else {
        const current = get();
        if (current.state !== 'processing' && current.state !== 'inserting') {
          current.reset();
        }
      }
    }).catch(() => {});

    const unlistens: (() => void)[] = [];

    // Backend recording started (via global shortcut or native tray)
    unlistens.push(
      onDictationEvent<ForegroundWindowInfo>('amiyo-recording-started', (fgInfo) => {
        const { timerInterval, unlistenAudio } = get();
        if (timerInterval) clearInterval(timerInterval);
        if (unlistenAudio) unlistenAudio();

        const timer = startDurationTimer();

        const unlisten = onAudioLevel((level) => {
          set({ audioLevel: level });
        });

        set({
          state: 'recording',
          targetApp: fgInfo,
          durationMs: 0,
          errorMessage: null,
          timerInterval: timer,
          unlistenAudio: unlisten,
        });
      })
    );

    // Backend paused
    unlistens.push(
      onDictationEvent('amiyo-recording-paused', () => {
        set({ state: 'paused' });
      })
    );

    // Backend resumed
    unlistens.push(
      onDictationEvent('amiyo-recording-resumed', () => {
        set({ state: 'recording' });
      })
    );

    // Backend processing started
    unlistens.push(
      onDictationEvent('amiyo-processing-started', () => {
        const { timerInterval, unlistenAudio } = get();
        if (timerInterval) clearInterval(timerInterval);
        if (unlistenAudio) unlistenAudio();
        set({ state: 'processing', timerInterval: null, unlistenAudio: null, audioLevel: 0 });
      })
    );

    // Backend inserting text
    unlistens.push(
      onDictationEvent('amiyo-inserting-text', () => {
        set({ state: 'inserting' });
      })
    );

    // Backend dictation completed
    unlistens.push(
      onDictationEvent<any>('amiyo-dictation-completed', (res) => {
        const { timerInterval, unlistenAudio } = get();
        if (timerInterval) clearInterval(timerInterval);
        if (unlistenAudio) unlistenAudio();

        if (res && res.success) {
          set({
            state: 'completed',
            rawText: res.raw_text || '',
            cleanedText: res.cleaned_text || '',
            durationMs: res.duration_ms || 0,
            timerInterval: null,
            unlistenAudio: null,
            audioLevel: 0,
          });
          scheduleAutoReset(res.cleaned_text ? 1800 : 2500);
          try {
            useWorkspaceStore.getState().loadHistory();
            useWorkspaceStore.getState().loadAnalytics();
          } catch {
            // ignore
          }
        } else {
          set({
            state: 'failed',
            errorMessage: res?.error || 'Dictation insertion failed',
            timerInterval: null,
            unlistenAudio: null,
            audioLevel: 0,
          });
          scheduleAutoReset(15000);
        }
      })
    );

    // Backend dictation failed
    unlistens.push(
      onDictationEvent<string>('amiyo-dictation-failed', (errMsg) => {
        const { timerInterval, unlistenAudio } = get();
        if (timerInterval) clearInterval(timerInterval);
        if (unlistenAudio) unlistenAudio();

        set({
          state: 'failed',
          errorMessage: errMsg || 'Audio capture or dictation error',
          timerInterval: null,
          unlistenAudio: null,
          audioLevel: 0,
        });
        scheduleAutoReset(15000);
      })
    );

    // Backend recording cancelled
    unlistens.push(
      onDictationEvent('amiyo-recording-cancelled', () => {
        get().reset();
      })
    );

    return () => {
      unlistens.forEach((u) => u());
      set({ listenersInitialized: false });
    };
  },

  startRecording: async () => {
    // If currently failed, reset error state first
    if (get().state === 'failed') {
      get().reset();
    }

    const { timerInterval, unlistenAudio } = get();
    if (timerInterval) clearInterval(timerInterval);
    if (unlistenAudio) unlistenAudio();

    try {
      const target = await api.startRecording();
      const timer = startDurationTimer();

      const unlisten = onAudioLevel((level) => {
        set({ audioLevel: level });
      });

      set({
        state: 'recording',
        targetApp: target,
        durationMs: 0,
        errorMessage: null,
        timerInterval: timer,
        unlistenAudio: unlisten,
      });
    } catch (err: unknown) {
      const { timerInterval, unlistenAudio } = get();
      if (timerInterval) clearInterval(timerInterval);
      if (unlistenAudio) unlistenAudio();
      set({
        state: 'failed',
        errorMessage: err instanceof Error ? err.message : String(err),
        timerInterval: null,
        unlistenAudio: null,
        audioLevel: 0,
      });
      scheduleAutoReset(15000);
    }
  },

  stopRecording: async () => {
    if (get().state !== 'recording' && get().state !== 'paused') {
      return;
    }
    // Meetings are finished from their own page, which holds the title and notes
    if (useWorkspaceStore.getState().isMeetingRecording) {
      useWorkspaceStore.getState().setActivePage('meeting-assistant');
      return;
    }

    const { timerInterval, unlistenAudio } = get();
    if (timerInterval) clearInterval(timerInterval);
    if (unlistenAudio) unlistenAudio();

    set({ state: 'processing', timerInterval: null, unlistenAudio: null, audioLevel: 0 });

    try {
      const res = await api.stopRecordingAndInsert();
      // Another stop request got there first; its events carry the real result
      if (res.ignored) {
        const backend = await api.getRecordingState();
        if (!backend.is_processing && get().state === 'processing') get().reset();
        return;
      }
      if (res.success) {
        set({
          state: 'completed',
          rawText: res.raw_text,
          cleanedText: res.cleaned_text,
          durationMs: res.duration_ms,
        });
        scheduleAutoReset(res.cleaned_text ? 1800 : 2500);
        try {
          useWorkspaceStore.getState().loadHistory();
          useWorkspaceStore.getState().loadAnalytics();
        } catch {
          // ignore
        }
      } else {
        set({
          state: 'failed',
          errorMessage: res.error || 'Failed to complete dictation insertion',
          rawText: res.raw_text,
          cleanedText: res.cleaned_text,
        });
        scheduleAutoReset(15000);
      }
    } catch (err: unknown) {
      const { timerInterval, unlistenAudio } = get();
      if (timerInterval) clearInterval(timerInterval);
      if (unlistenAudio) unlistenAudio();
      set({
        state: 'failed',
        errorMessage: err instanceof Error ? err.message : String(err),
        timerInterval: null,
        unlistenAudio: null,
        audioLevel: 0,
      });
      scheduleAutoReset(15000);
    }
  },

  pauseRecording: async () => {
    if (get().state !== 'recording') return;
    await api.pauseRecording();
    set({ state: 'paused' });
  },

  resumeRecording: async () => {
    if (get().state !== 'paused') return;
    await api.resumeRecording();
    set({ state: 'recording' });
  },

  cancelRecording: async () => {
    const { timerInterval, unlistenAudio } = get();
    if (timerInterval) clearInterval(timerInterval);
    if (unlistenAudio) unlistenAudio();

    await api.cancelRecording();
    set({
      state: 'idle',
      audioLevel: 0,
      durationMs: 0,
      timerInterval: null,
      unlistenAudio: null,
      errorMessage: null,
    });
  },

  reset: () => {
    const { timerInterval, unlistenAudio } = get();
    if (timerInterval) clearInterval(timerInterval);
    if (unlistenAudio) unlistenAudio();

    set({
      state: 'idle',
      audioLevel: 0,
      durationMs: 0,
      errorMessage: null,
      rawText: '',
      cleanedText: '',
      timerInterval: null,
      unlistenAudio: null,
    });
  },
}));
