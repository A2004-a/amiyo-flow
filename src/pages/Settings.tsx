import React, { useEffect, useState } from 'react';
import {
  Settings as SettingsIcon,
  Mic,
  Keyboard,
  Send,
  ShieldCheck,
  Trash2,
  Cpu,
  Sparkles,
  AlertTriangle,
  RefreshCw,
} from 'lucide-react';
import { useSettingsStore } from '../stores/useSettingsStore';
import { useWorkspaceStore } from '../stores/useWorkspaceStore';
import { api, isMac, onDictationEvent } from '../lib/tauri';

export const Settings: React.FC = () => {
  const { settings, devices, updateSetting, updateSettings, loadDevices, selectDevice } = useSettingsStore();
  const { clearAllHistory } = useWorkspaceStore();
  const [confirmPurge, setConfirmPurge] = useState(false);
  const [hotkeyError, setHotkeyError] = useState<string | null>(null);
  const [settingsError, setSettingsError] = useState<string | null>(null);

  useEffect(() => {
    loadDevices();
    api.getOfflineSystemStatus()
      .then((status) => {
        if (status.hotkey_error) {
          setHotkeyError(status.hotkey_error);
        }
      })
      .catch(() => {});
    const unlistenHotkey = onDictationEvent<string>('amiyo-hotkey-error', (msg) => {
      setHotkeyError(msg || null);
    });
    return () => {
      unlistenHotkey();
    };
  }, [loadDevices]);

  const hotkeys = [
    { value: 'Control+Space', label: 'Control+Space (Ctrl + Space) — Recommended' },
    { value: 'Alt+Space', label: 'Alt+Space (Alt + Space)' },
    { value: 'Control+Shift+Space', label: 'Control+Shift+Space (Ctrl + Shift + Space)' },
    { value: 'F8', label: 'F8 (Function Key)' },
    { value: 'F9', label: 'F9 (Function Key)' },
  ];

  const isEnglishOnly = (settings.local_stt_model || 'base.en').includes('.en');

  return (
    <div className="p-6 space-y-6 max-w-5xl mx-auto overflow-y-auto h-[calc(100vh-40px)] scroll-smooth custom-scrollbar">
      {/* Header */}
      <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4 border-b border-slate-800 pb-4">
        <div>
          <h1 className="text-xl font-bold text-white flex items-center gap-2">
            <SettingsIcon className="w-5 h-5 text-cyan-400" />
            Application Settings
          </h1>
          <p className="text-xs text-slate-400">
            Hardware audio selection, global keyboard shortcuts, and native OS insertion behavior.
          </p>
        </div>
        {settingsError && (
          <div className="px-3 py-1.5 rounded-lg bg-rose-500/15 border border-rose-500/30 text-rose-300 text-xs">
            {settingsError}
          </div>
        )}
      </div>

      <div className="space-y-6">
        {/* Hardware Microphone Section */}
        <div className="p-5 rounded-2xl bg-slate-900/80 border border-slate-800 space-y-4">
          <div className="flex items-center gap-2">
            <Mic className="w-4 h-4 text-cyan-400" />
            <h2 className="text-sm font-bold text-white">Audio Input Hardware</h2>
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label className="text-xs text-slate-400 block font-medium">Select Microphone Device</label>
              <button
                type="button"
                onClick={() => loadDevices()}
                className="text-[11px] text-cyan-400 hover:text-cyan-300 flex items-center gap-1 cursor-pointer"
                title="Rescan connected audio input devices"
              >
                <RefreshCw className="w-3 h-3" />
                <span>Refresh Devices</span>
              </button>
            </div>
            <select
              aria-label="Microphone"
                value={settings.audio_device}
              onChange={(e) => selectDevice(e.target.value)}
              className="w-full px-3.5 py-2.5 rounded-xl bg-slate-950 border border-slate-800 text-xs text-white focus:outline-none focus:border-cyan-500 font-medium"
            >
              <option value="default">System Default Input</option>
              {devices.map((d) => (
                <option key={d.name} value={d.name}>
                  {d.name} {d.is_default ? '(Default)' : ''}
                </option>
              ))}
            </select>
            <p className="text-[11px] text-slate-500">
              Native cpal streaming captures at 16,000 Hz, 16-bit mono with hardware noise suppression.
            </p>
          </div>
        </div>

        {/* Global Shortcut Configuration */}
        <div className="p-5 rounded-2xl bg-slate-900/80 border border-slate-800 space-y-4">
          <div className="flex items-center gap-2">
            <Keyboard className="w-4 h-4 text-cyan-400" />
            <h2 className="text-sm font-bold text-white">Global Shortcut & Activation</h2>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <div className="space-y-2">
              <label className="text-xs text-slate-400 block font-medium">Activation Hotkey</label>
              <select
                aria-label="Activation hotkey"
                value={settings.hotkey === 'CommandOrControl+Shift+Space' ? 'Control+Space' : (settings.hotkey || 'Control+Space')}
                onChange={async (e) => {
                  setHotkeyError(null);
                  try {
                    await updateSetting('hotkey', e.target.value);
                  } catch (err: any) {
                    setHotkeyError(err?.message || String(err));
                  }
                }}
                className="w-full px-3.5 py-2.5 rounded-xl bg-slate-950 border border-slate-800 text-xs text-white focus:outline-none focus:border-cyan-500 font-mono"
              >
                {hotkeys.map((h) => (
                  <option key={h.value} value={h.value}>
                    {h.label}
                  </option>
                ))}
              </select>
              {hotkeyError && (
                <p className="text-[11px] text-rose-400">{hotkeyError}</p>
              )}
              <p className="text-[10px] text-slate-500">
                Recommended: <code className="text-cyan-400">Control+Space</code> or <code className="text-cyan-400">F8</code>. (Windows reserves Alt+Space for window menus).
              </p>
            </div>

            <div className="space-y-2">
              <label className="text-xs text-slate-400 block font-medium">Activation Mode</label>
              <div className="flex gap-2">
                <button
                  type="button"
                  onClick={() => updateSetting('hold_to_talk', 'false')}
                  className={`flex-1 py-2 px-3 rounded-xl text-xs font-medium border transition-all ${
                    settings.hold_to_talk === 'false'
                      ? 'bg-cyan-500/20 text-cyan-300 border-cyan-500/40'
                      : 'bg-slate-950 text-slate-400 border-slate-800'
                  }`}
                >
                  Toggle to Talk (Tap once)
                </button>
                <button
                  type="button"
                  onClick={() => updateSetting('hold_to_talk', 'true')}
                  className={`flex-1 py-2 px-3 rounded-xl text-xs font-medium border transition-all ${
                    settings.hold_to_talk === 'true'
                      ? 'bg-cyan-500/20 text-cyan-300 border-cyan-500/40'
                      : 'bg-slate-950 text-slate-400 border-slate-800'
                  }`}
                >
                  Hold to Talk (Press & Hold)
                </button>
              </div>
            </div>
          </div>
        </div>

        {/* On-Device Speech Recognition Engine */}
        <div className="p-5 rounded-2xl bg-slate-900/80 border border-slate-800 space-y-4">
          <div className="flex items-center gap-2">
            <Cpu className="w-4 h-4 text-emerald-400" />
            <h2 className="text-sm font-bold text-white">On-Device Speech Recognition Engine</h2>
          </div>

          <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
            <div className="space-y-2">
              <label className="text-xs text-slate-400 block font-medium">Speech model</label>
              <select
                aria-label="Speech model"
                value={settings.local_stt_model || 'base.en'}
                onChange={(e) => updateSetting('local_stt_model', e.target.value)}
                className="w-full px-3.5 py-2.5 rounded-xl bg-slate-950 border border-slate-800 text-xs text-white focus:outline-none focus:border-cyan-500 font-medium"
              >
                <option value="tiny.en">Whisper Tiny (English) — 31 MB</option>
                <option value="base.en">Whisper Base (English) — 57 MB (Default)</option>
                <option value="small.en">Whisper Small (English) — 181 MB (More accurate)</option>
                <option value="base">Whisper Base (Multilingual) — 57 MB</option>
                <option value="small">Whisper Small (Multilingual) — 181 MB</option>
                <option value="distil-large-v3">Whisper Distil-Large v3 — 1,449 MB</option>
                <option value="large-v3-turbo">Whisper Large v3 Turbo — 547 MB</option>
                <option value="medium.en">Whisper Medium (English) — 514 MB</option>
                <option value="medium">Whisper Medium (Multilingual) — 514 MB</option>
              </select>
              <p className="text-[10px] text-slate-500">
                Runs on this computer. Download other models on the Local AI Models page first.
              </p>
            </div>

            <div className="space-y-2">
              <label className="text-xs text-slate-400 block font-medium">Spoken Dictation Language</label>
              <select
                aria-label="Spoken language"
                value={settings.language || 'auto'}
                onChange={(e) => updateSetting('language', e.target.value)}
                className="w-full px-3.5 py-2.5 rounded-xl bg-slate-950 border border-slate-800 text-xs text-white focus:outline-none focus:border-cyan-500 font-medium"
              >
                <option value="auto">Auto-Detect Language</option>
                <option value="en">English (US / UK / Global)</option>
                <option value="hi">Hindi (हिंदी)</option>
                <option value="bn">Bengali (বাংলা)</option>
                <option value="es">Spanish (Español)</option>
                <option value="fr">French (Français)</option>
                <option value="de">German (Deutsch)</option>
              </select>
              <p className={`text-[10px] ${isEnglishOnly ? 'text-amber-400' : 'text-slate-500'}`}>
                {isEnglishOnly
                  ? 'The selected speech model understands English only. For other languages, download a multilingual model on the Local AI Models page.'
                  : 'The language you speak. Choosing it is more reliable than Auto-Detect.'}
              </p>
            </div>
          </div>

          <div className="space-y-3 border-t border-slate-800 pt-3">
            <div className="flex items-center justify-between">
              <div>
                <span className="text-xs font-semibold text-white block">Auto-Stop on Silence (VAD)</span>
                <span className="text-[11px] text-slate-400">
                  Automatically stops recording when you pause speaking. Turn off for Manual Hotkey Stop Only.
                </span>
              </div>
              <input
                type="checkbox"
                aria-label="Auto-stop on silence"
                checked={settings.vad_auto_stop !== 'false' && settings.silence_cutoff_ms !== '0'}
                onChange={async (e) => {
                  const enabled = e.target.checked;
                  const nextCutoff = !enabled
                    ? '0'
                    : settings.silence_cutoff_ms === '0'
                    ? '2500'
                    : settings.silence_cutoff_ms || '2500';
                  try {
                    setSettingsError(null);
                    await updateSettings({
                      vad_auto_stop: enabled ? 'true' : 'false',
                      silence_cutoff_ms: nextCutoff,
                    });
                  } catch (err: any) {
                    setSettingsError(err?.message || String(err));
                  }
                }}
                className="w-4 h-4 rounded text-cyan-500 bg-slate-950 border-slate-700"
              />
            </div>

            <div className="flex items-center justify-between">
              <div>
                <span className="text-xs font-semibold text-white block">Silence Wait Before Auto-Stop</span>
                <span className="text-[11px] text-slate-400">
                  How long to wait when you pause speaking before finishing dictation (2 to 3s recommended).
                </span>
              </div>
              <select
                aria-label="Silence before auto-stop"
                value={settings.silence_cutoff_ms || '2500'}
                onChange={async (e) => {
                  const val = e.target.value;
                  try {
                    setSettingsError(null);
                    await updateSettings({
                      silence_cutoff_ms: val,
                      vad_auto_stop: val === '0' ? 'false' : 'true',
                    });
                  } catch (err: any) {
                    setSettingsError(err?.message || String(err));
                  }
                }}
                className="px-3 py-1.5 rounded-lg bg-slate-950 border border-slate-800 text-xs text-white"
              >
                <option value="2000">2.0 seconds (Fast Dictation)</option>
                <option value="2500">2.5 seconds (Recommended for Claude & Thinking)</option>
                <option value="3000">3.0 seconds (Relaxed Conversational)</option>
                <option value="3500">3.5 seconds (Extended Pauses)</option>
                <option value="4000">4.0 seconds (Deep Thinking)</option>
                <option value="5000">5.0 seconds (Long Thinker)</option>
                <option value="0">Disabled (Manual Hotkey Stop Only)</option>
              </select>
            </div>

            <div className="flex items-center justify-between border-t border-slate-800/60 pt-2">
              <div>
                <span className="text-xs font-semibold text-white block">Incomplete Sentence & Seamless Stitching</span>
                <span className="text-[11px] text-slate-400">
                  Prevents premature periods on incomplete clauses (&quot;and&quot;, &quot;because&quot;) and stitches subsequent speech where you left off.
                </span>
              </div>
              <input
                type="checkbox"
                aria-label="Incomplete sentence stitching"
                checked={settings.continuation_stitching !== 'false'}
                onChange={(e) => updateSetting('continuation_stitching', e.target.checked ? 'true' : 'false')}
                className="w-4 h-4 rounded text-emerald-500 bg-slate-950 border-slate-700"
              />
            </div>
          </div>
        </div>

        {/* Text Insertion & OS Automation */}
        <div className="p-5 rounded-2xl bg-slate-900/80 border border-slate-800 space-y-4">
          <div className="flex items-center gap-2">
            <Send className="w-4 h-4 text-cyan-400" />
            <h2 className="text-sm font-bold text-white">Universal Text Insertion</h2>
          </div>

          <div className="space-y-4">
            <div className="flex items-center justify-between">
              <div>
                <span className="text-xs font-semibold text-white block">Auto-Insert into Target Cursor</span>
                <span className="text-[11px] text-slate-400">
                  Automatically inject refined text into the active window when recording finishes.
                </span>
              </div>
              <input
                type="checkbox"
                aria-label="Insert text at the cursor"
                checked={settings.auto_insert === 'true'}
                onChange={(e) => updateSetting('auto_insert', e.target.checked ? 'true' : 'false')}
                className="w-4 h-4 rounded text-cyan-500 bg-slate-950 border-slate-700"
              />
            </div>

            <div className="flex items-center justify-between border-t border-slate-800 pt-3">
              <div>
                <span className="text-xs font-semibold text-white block">Insertion Mechanism</span>
                <span className="text-[11px] text-slate-400">
                  {isMac()
                    ? 'Text is pasted at your cursor, then your previous clipboard (including images and files) is put back. Needs Accessibility access in System Settings.'
                    : 'Direct OS Unicode dispatch (recommended on Windows, never alters clipboard) or Clipboard Paste (with clipboard preservation).'}
                </span>
              </div>
              {!isMac() && (
              <select
                aria-label="Text insertion method"
                value={settings.use_clipboard}
                onChange={(e) => updateSetting('use_clipboard', e.target.value)}
                className="px-3 py-1.5 rounded-lg bg-slate-950 border border-slate-800 text-xs text-white"
              >
                <option value="false">Direct Unicode Keystrokes (Recommended)</option>
                <option value="true">Clipboard Paste (Preserve Clipboard)</option>
              </select>
              )}
            </div>

            <div className="flex items-center justify-between border-t border-slate-800 pt-3 gap-4">
              <div>
                <span className="text-xs font-semibold text-white block">Clipboard Restore Buffer Delay</span>
                <span className="text-[11px] text-slate-400">
                  Delay before restoring user's original clipboard content after pasting.
                </span>
              </div>
              <div className="flex items-center gap-3 shrink-0">
                <input
                  type="range"
                  min={isMac() ? '400' : '100'}
                  max="1500"
                  step="50"
                  value={settings.restore_clipboard_delay_ms || '350'}
                  onChange={(e) => updateSetting('restore_clipboard_delay_ms', e.target.value)}
                  className="w-28 accent-cyan-500 bg-slate-800"
                />
                <span className="font-mono text-xs text-cyan-400 font-bold w-16 text-right">
                  {settings.restore_clipboard_delay_ms || 350} ms
                </span>
              </div>
            </div>
          </div>
        </div>

        {/* Speech Cleanser & Disfluencies */}
        <div className="p-5 rounded-2xl bg-slate-900/80 border border-slate-800 space-y-4">
          <div className="flex items-center gap-2">
            <Sparkles className="w-4 h-4 text-amber-400" />
            <h2 className="text-sm font-bold text-white">Speech Cleanser & Disfluency Filters</h2>
          </div>

          <div className="space-y-4">
            <div className="flex items-center justify-between">
              <div>
                <span className="text-xs font-semibold text-white block">Remove Filler Words</span>
                <span className="text-[11px] text-slate-400">
                  Strip hesitation particles like <span className="text-amber-300 font-mono">"um", "nu", "na", "uh", "erm", "ah", "you know", "basically"</span>.
                </span>
              </div>
              <input
                type="checkbox"
                aria-label="Remove filler words"
                checked={settings.remove_filler_words !== 'false'}
                onChange={(e) => updateSetting('remove_filler_words', e.target.checked ? 'true' : 'false')}
                className="w-4 h-4 rounded text-amber-500 bg-slate-950 border-slate-700"
              />
            </div>

            <div className="flex items-center justify-between border-t border-slate-800 pt-3">
              <div>
                <span className="text-xs font-semibold text-white block">Remove Repeated Words & Stutters</span>
                <span className="text-[11px] text-slate-400">
                  Deduplicate accidental repeated words and 2-word stutters (<span className="text-cyan-300 font-mono">"the the"</span>, <span className="text-cyan-300 font-mono">"we can we can"</span>).
                </span>
              </div>
              <input
                type="checkbox"
                aria-label="Remove repeated words"
                checked={settings.remove_repeated_words !== 'false'}
                onChange={(e) => updateSetting('remove_repeated_words', e.target.checked ? 'true' : 'false')}
                className="w-4 h-4 rounded text-cyan-500 bg-slate-950 border-slate-700"
              />
            </div>

            <div className="flex items-center justify-between border-t border-slate-800 pt-3">
              <div>
                <span className="text-xs font-semibold text-white block">Remove Spoken Self-Corrections</span>
                <span className="text-[11px] text-slate-400">
                  Detect backtrack phrases like <span className="text-emerald-300 font-mono">"no wait"</span>, <span className="text-emerald-300 font-mono">"scratch that"</span> and keep only your intended correction.
                </span>
              </div>
              <input
                type="checkbox"
                aria-label="Apply spoken corrections"
                checked={settings.remove_self_corrections !== 'false'}
                onChange={(e) => updateSetting('remove_self_corrections', e.target.checked ? 'true' : 'false')}
                className="w-4 h-4 rounded text-emerald-500 bg-slate-950 border-slate-700"
              />
            </div>

            <div className="flex items-center justify-between border-t border-slate-800 pt-3">
              <div>
                <span className="text-xs font-semibold text-white block">Clean Sentences &amp; Punctuation</span>
                <span className="text-[11px] text-slate-400">
                  Capitalize sentences, expand contractions (<span className="text-violet-300 font-mono">dont → don't</span>), and apply smart punctuation.
                </span>
              </div>
              <input
                type="checkbox"
                aria-label="Clean up sentences"
                checked={settings.clean_sentences !== 'false'}
                onChange={(e) => updateSetting('clean_sentences', e.target.checked ? 'true' : 'false')}
                className="w-4 h-4 rounded text-violet-500 bg-slate-950 border-slate-700"
              />
            </div>
          </div>
        </div>

        {/* Privacy & Retention */}
        <div className="p-5 rounded-2xl bg-slate-900/80 border border-slate-800 space-y-4">
          <div className="flex items-center gap-2">
            <ShieldCheck className="w-4 h-4 text-emerald-400" />
            <h2 className="text-sm font-bold text-white">Privacy & Audio Retention</h2>
          </div>

          <div className="space-y-3">
            <div className="flex items-center justify-between">
              <div>
                <span className="text-xs font-semibold text-white block">Audio Buffer Lifecycle</span>
                <span className="text-[11px] text-slate-400">
                  Audio is buffered strictly in RAM and deleted immediately upon transcript completion.
                </span>
              </div>
              <span className="text-xs text-emerald-400 font-mono font-medium">Delete Immediately</span>
            </div>

            <div className="flex items-center justify-between border-t border-slate-800 pt-3">
              <div>
                <span className="text-xs font-semibold text-white block">Purge Local History Database</span>
                <span className="text-[11px] text-slate-400">
                  Permanently delete all SQLite records and transcripts on this machine.
                </span>
              </div>
              {confirmPurge ? (
                <div className="flex items-center gap-2">
                  <span className="text-[11px] text-rose-300 flex items-center gap-1">
                    <AlertTriangle className="w-3.5 h-3.5" /> Confirm?
                  </span>
                  <button
                    type="button"
                    onClick={() => {
                      clearAllHistory();
                      setConfirmPurge(false);
                    }}
                    className="px-2.5 py-1 rounded-lg bg-rose-600 hover:bg-rose-500 text-white text-xs font-semibold cursor-pointer"
                  >
                    Yes, Purge
                  </button>
                  <button
                    type="button"
                    onClick={() => setConfirmPurge(false)}
                    className="px-2.5 py-1 rounded-lg bg-slate-800 hover:bg-slate-700 text-slate-300 text-xs cursor-pointer"
                  >
                    Cancel
                  </button>
                </div>
              ) : (
                <button
                  type="button"
                  onClick={() => setConfirmPurge(true)}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-rose-500/10 hover:bg-rose-500/20 text-rose-400 text-xs font-medium border border-rose-500/30 transition-all cursor-pointer"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>Purge Database</span>
                </button>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
