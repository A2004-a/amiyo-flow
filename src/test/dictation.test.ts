import { describe, it, expect, beforeEach } from 'vitest';
import { useDictationStore } from '../stores/useDictationStore';
import { useWorkspaceStore } from '../stores/useWorkspaceStore';
import { useSettingsStore } from '../stores/useSettingsStore';
import { api, formatHotkeyDisplay } from '../lib/tauri';

describe('AMIYO FLOW Frontend Store & Pipeline Tests', () => {
  beforeEach(() => {
    useDictationStore.getState().reset();
  });

  it('initializes dictation store in idle state', () => {
    const store = useDictationStore.getState();
    expect(store.state).toBe('idle');
    expect(store.audioLevel).toBe(0);
    expect(store.rawText).toBe('');
    expect(store.cleanedText).toBe('');
    expect(store.errorMessage).toBeNull();
  });

  it('updates audio level accurately in store', () => {
    const store = useDictationStore.getState();
    store.setAudioLevel(0.85);
    expect(useDictationStore.getState().audioLevel).toBe(0.85);
  });

  it('loads and stores settings properly', async () => {
    await useSettingsStore.getState().loadSettings();
    expect(useSettingsStore.getState().settings.hotkey).toBe('Control+Space');
    expect(useSettingsStore.getState().settings.style).toBe('Professional');

    await useSettingsStore.getState().updateSetting('style', 'Developer');
    expect(useSettingsStore.getState().settings.style).toBe('Developer');
  });

  it('adds and filters dictionary words in workspace store', async () => {
    await useWorkspaceStore.getState().loadDictionary();
    const initialCount = useWorkspaceStore.getState().dictionary.length;

    await useWorkspaceStore.getState().addDictionaryWord('K8s', 'Kubernetes', 'Technical');
    expect(useWorkspaceStore.getState().dictionary.length).toBe(initialCount + 1);

    const added = useWorkspaceStore.getState().dictionary.find((d) => d.word === 'K8s');
    expect(added).toBeDefined();
    expect(added?.replacement).toBe('Kubernetes');

    if (added) {
      await useWorkspaceStore.getState().deleteDictionaryWord(added.id);
      expect(useWorkspaceStore.getState().dictionary.length).toBe(initialCount);
    }
  });

  it('adds and expands snippets properly in workspace store', async () => {
    await useWorkspaceStore.getState().loadSnippets();
    const initialCount = useWorkspaceStore.getState().snippets.length;

    await useWorkspaceStore.getState().addSnippet(';flow', 'AMIYO FLOW Voice Typing', 'Product Name');
    expect(useWorkspaceStore.getState().snippets.length).toBe(initialCount + 1);

    const found = useWorkspaceStore.getState().snippets.find((s) => s.trigger === ';flow');
    expect(found).toBeDefined();
    expect(found?.expansion).toBe('AMIYO FLOW Voice Typing');

    if (found) {
      await useWorkspaceStore.getState().deleteSnippet(found.id);
      expect(useWorkspaceStore.getState().snippets.length).toBe(initialCount);
    }
  });

  it('handles meeting recording workflow', async () => {
    await useWorkspaceStore.getState().loadMeetings();
    const meetings = useWorkspaceStore.getState().meetings;
    expect(meetings.length).toBeGreaterThan(0);
    expect(meetings[0].title).toBeDefined();
    expect(meetings[0].decisions.length).toBeGreaterThan(0);
    expect(meetings[0].action_items.length).toBeGreaterThan(0);
  });

  it('retrieves local models and offline system status', async () => {
    const speechModels = await api.listLocalSpeechModels();
    expect(speechModels.length).toBeGreaterThan(0);
    expect(speechModels.some((m) => m.id === 'base.en')).toBe(true);
    expect(speechModels.some((m) => m.id === 'distil-large-v3')).toBe(true);
    expect(speechModels.some((m) => m.id === 'large-v3-turbo')).toBe(true);

    const llmModels = await api.listLocalLlmModels();
    expect(llmModels.length).toBeGreaterThan(0);
    expect(llmModels.some((m) => m.id === 'heuristic-rule-engine')).toBe(true);
    expect(llmModels.some((m) => m.id === 'llama-3.2-3b-q4_k_m')).toBe(true);

    const status = await api.getOfflineSystemStatus();
    expect(status.is_offline_ready).toBe(true);
    expect(status.vad_enabled).toBe(true);
  });

  it('retrieves cloud providers catalog and manages keys', async () => {
    const providers = await api.listCloudProviders();
    expect(providers.length).toBe(11);
    expect(providers.some((p) => p.id === 'nvidia')).toBe(true);
    expect(providers.some((p) => p.id === 'openai')).toBe(true);
    expect(providers.some((p) => p.id === 'deepseek')).toBe(true);

    await api.setCloudApiKey('deepseek', 'sk-test-key-1234');
    const hasKey = await api.hasCloudApiKey('deepseek');
    expect(hasKey).toBe(true);

    const testMsg = await api.testCloudProvider('deepseek');
    expect(testMsg).toContain('verified successfully');

    await api.deleteCloudApiKey('deepseek');
    const hasKeyAfter = await api.hasCloudApiKey('deepseek');
    expect(hasKeyAfter).toBe(false);
  });

  it('manages AI router configuration and modes', async () => {
    const config = await api.getAiRouterConfig();
    expect(config.mode).toBe('Local');
    expect(config.task_rules.dictation).toBeDefined();

    await api.saveAiRouterConfig({
      ...config,
      mode: 'Hybrid',
      allow_cloud_fallback: false,
    });

    const updated = await api.getAiRouterConfig();
    expect(updated.mode).toBe('Hybrid');
    expect(updated.allow_cloud_fallback).toBe(false);
  });

  it('records and clears network audit events', async () => {
    const events = await api.getNetworkAuditEvents();
    expect(Array.isArray(events)).toBe(true);

    await api.clearNetworkAuditEvents();
    const cleared = await api.getNetworkAuditEvents();
    expect(cleared.length).toBe(0);
  });

  it('handles window titlebar controls without errors', async () => {
    await expect(api.windowMinimize()).resolves.toBeUndefined();
    await expect(api.windowToggleMaximize()).resolves.toBeDefined();
    await expect(api.windowClose()).resolves.toBeUndefined();
  });

  it('handles pill widget controls and positioning', async () => {
    await expect(api.showPillWindow()).resolves.toBeUndefined();
    await expect(api.resetPillPosition()).resolves.toBeUndefined();
    await expect(api.hidePillWindow()).resolves.toBeUndefined();
  });

  it('cleans up timers and state on reset', () => {
    const store = useDictationStore.getState();
    store.reset();
    expect(store.state).toBe('idle');
    expect(store.durationMs).toBe(0);
    expect(store.audioLevel).toBe(0);
    expect(store.timerInterval).toBeNull();
    expect(store.unlistenAudio).toBeNull();
  });

  it('correctly formats hotkey display labels without collapsing distinct modifiers', () => {
    expect(formatHotkeyDisplay('Control+Space')).toBe('Ctrl+Space');
    expect(formatHotkeyDisplay('CommandOrControl+Space')).toBe('Ctrl+Space');
    expect(formatHotkeyDisplay('CommandOrControl+Shift+Space')).toBe('Ctrl+Shift+Space');
    expect(formatHotkeyDisplay('Control+Shift+Space')).toBe('Ctrl+Shift+Space');
    expect(formatHotkeyDisplay('Alt+Space')).toBe('Alt+Space');
    expect(formatHotkeyDisplay('F8')).toBe('F8');
    expect(formatHotkeyDisplay('')).toBe('Ctrl+Space');
    expect(formatHotkeyDisplay(undefined)).toBe('Ctrl+Space');
  });

  it('updates VAD silence cutoff duration and auto-stop configuration', async () => {
    await useSettingsStore.getState().updateSetting('silence_cutoff_ms', '2500');
    expect(useSettingsStore.getState().settings.silence_cutoff_ms).toBe('2500');

    await useSettingsStore.getState().updateSetting('vad_auto_stop', 'false');
    expect(useSettingsStore.getState().settings.vad_auto_stop).toBe('false');

    await useSettingsStore.getState().updateSetting('continuation_stitching', 'true');
    expect(useSettingsStore.getState().settings.continuation_stitching).toBe('true');
  });

  it('verifies irritation words and developer tech settings persistence', async () => {
    await useSettingsStore.getState().updateSetting('remove_filler_words', 'true');
    expect(useSettingsStore.getState().settings.remove_filler_words).toBe('true');

    await useSettingsStore.getState().updateSetting('clean_sentences', 'true');
    expect(useSettingsStore.getState().settings.clean_sentences).toBe('true');

    const result = await api.transcribeAndClean('Take Claude, we need a API and a SDK', 'Casual', 'general');
    expect(typeof result).toBe('string');
    expect(result.length).toBeGreaterThan(0);
  });

  it('manages custom filler words and speech cleanser disfluency options in settings', async () => {
    await useSettingsStore.getState().updateSetting('custom_filler_words', 'like,literally,yaar');
    expect(useSettingsStore.getState().settings.custom_filler_words).toBe('like,literally,yaar');

    await useSettingsStore.getState().updateSetting('remove_repeated_words', 'true');
    expect(useSettingsStore.getState().settings.remove_repeated_words).toBe('true');

    await useSettingsStore.getState().updateSetting('remove_self_corrections', 'true');
    expect(useSettingsStore.getState().settings.remove_self_corrections).toBe('true');
  });

  it('guarantees universal smooth scrolling and custom scrollbar across all workspace pages', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const pagesDir = path.resolve(__dirname, '../pages');
    const pageFiles = fs.readdirSync(pagesDir).filter((f) => f.endsWith('.tsx'));

    expect(pageFiles.length).toBeGreaterThanOrEqual(12);

    for (const file of pageFiles) {
      const content = fs.readFileSync(path.join(pagesDir, file), 'utf-8');
      expect(content).toContain('overflow-y-auto');
      expect(content).toContain('custom-scrollbar');
    }

    const cssContent = fs.readFileSync(path.resolve(__dirname, '../index.css'), 'utf-8');
    expect(cssContent).toContain('.custom-scrollbar');
    expect(cssContent).toContain('::-webkit-scrollbar');
    expect(cssContent).toContain('scrollbar-width: thin');
  });

  it('verifies all 4 expanded speech cleanser modules in WritingStyles', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const wsContent = fs.readFileSync(path.resolve(__dirname, '../pages/WritingStyles.tsx'), 'utf-8');

    // Card 1: Remove Filler Words (hesitations, throat clears, thinking pauses, regional slang)
    expect(wsContent).toContain('Remove Filler Words');
    expect(wsContent).toContain('ahem');
    expect(wsContent).toContain('what was I saying');
    expect(wsContent).toContain('arre yaar');

    // Card 2: Remove Stutters (syllable stutters, 4-word, 3-word, 2-word, single repeats)
    expect(wsContent).toContain('Remove Stutters');
    expect(wsContent).toContain('w- we');

    // Card 3: Self-Corrections (backtrack triggers: or rather, make that, scratch that last word)
    expect(wsContent).toContain('Self-Corrections');
    expect(wsContent).toContain('or rather');
    expect(wsContent).toContain('make that');

    // Card 4: Clean Sentences (expanded contractions, quote & bracket balancing, pronoun I)
    expect(wsContent).toContain('Clean Sentences');
    expect(wsContent).toContain("couldn't have");
    expect(wsContent).toContain('quoteCount');
    expect(wsContent).toContain('openParens');
  });

  it('verifies expanded spoken style command triggers and reactive style synchronization', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const wsContent = fs.readFileSync(path.resolve(__dirname, '../pages/WritingStyles.tsx'), 'utf-8');

    expect(wsContent).toContain('using');
    expect(wsContent).toContain('business style');
    expect(wsContent).toContain('proper prompt');

    // Verify reactive store handles style updates
    await useSettingsStore.getState().updateSetting('style', 'Developer');
    expect(useSettingsStore.getState().settings.style).toBe('Developer');

    await useSettingsStore.getState().updateSetting('style', 'Professional');
    expect(useSettingsStore.getState().settings.style).toBe('Professional');
  });

  it('verifies OpenCode acoustic homophones and mid-sentence restart stripper in WritingStyles', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const wsContent = fs.readFileSync(path.resolve(__dirname, '../pages/WritingStyles.tsx'), 'utf-8');

    expect(wsContent).toContain('OpenCode & Mid-Sentence Restart');
    expect(wsContent).toContain('Hey open port');
    expect(wsContent).toContain('OpenCode');
    expect(wsContent).toContain('keyboard interface');
    expect(wsContent).toContain("tasks we've done");
  });

  it('verifies MeetingAssistant live audio meter, demo loader, and inline editing', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const maContent = fs.readFileSync(path.resolve(__dirname, '../pages/MeetingAssistant.tsx'), 'utf-8');

    expect(maContent).toContain('loadMeetings');
    expect(maContent).toContain('loadSettings');
    expect(maContent).toContain('audioLevel');
    expect(maContent).toContain('handleCreateDemoMeeting');
    expect(maContent).toContain('editingDecisionIndex');
    expect(maContent).toContain('editingActionIndex');
    expect(maContent).toContain('renderHighlightedTranscript');
    expect(maContent).toContain('TITLE_SUGGESTIONS');
    expect(maContent).toContain('insertBookmarkIntoLiveNotes');
  });

  it('verifies exact Image 1 four cards previews and extended pause times in WritingStyles', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const wsContent = fs.readFileSync(path.resolve(__dirname, '../pages/WritingStyles.tsx'), 'utf-8');

    // 1. Verify exact 4 cards previews from Image 1
    expect(wsContent).toContain('"um hello nu we can start"');
    expect(wsContent).toContain('"Hello we can start."');

    expect(wsContent).toContain('"we can we can deploy"');
    expect(wsContent).toContain('"We can deploy."');

    expect(wsContent).toContain('"Friday no wait Monday"');
    expect(wsContent).toContain('"Monday."');

    expect(wsContent).toContain('"we arrived. it works. dont worry"');
    expect(wsContent).toContain('"We arrived. It works. Don\'t worry."');

    // 2. Verify Silence Auto-Stop extended pause wait options
    expect(wsContent).toContain('2.5s Pause Wait (Recommended)');
    expect(wsContent).toContain('3.0s Pause Wait (Relaxed)');
    expect(wsContent).toContain('3.5s Pause Wait (Deep Thinking)');
    expect(wsContent).toContain('5.0s Pause Wait (Long Thinker)');
    expect(wsContent).toContain('Manual Only (No Auto-Stop)');
  });

  it('verifies OpenCode acoustic homophones, false start stripping, and expanded regional slang in WritingStyles', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const wsContent = fs.readFileSync(path.resolve(__dirname, '../pages/WritingStyles.tsx'), 'utf-8');

    // 1. Verify OpenCode and mic check patterns
    expect(wsContent).toContain('open\\s+port');
    expect(wsContent).toContain('Hey OpenCode');
    expect(wsContent).toContain('mic\\s+check');
    expect(wsContent).toContain('check\\s+check');

    // 2. Verify expanded regional slang in WritingStyles
    expect(wsContent).toContain('thik\\s+ache');
    expect(wsContent).toContain('ekta\\s+kotha');
    expect(wsContent).toContain('bolchi');
  });

  it('verifies Image 2 AI agents, DeepSeek, and ChatGPT-like service restoration in WritingStyles', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const wsContent = fs.readFileSync(path.resolve(__dirname, '../pages/WritingStyles.tsx'), 'utf-8');

    // 1. Verify Image 2 homophone patterns
    expect(wsContent).toContain('head[- ]plot');
    expect(wsContent).toContain('charging\\s+device');
    expect(wsContent).toContain('DPC\\s+Kermit');
    expect(wsContent).toContain('DeepSeek');
    expect(wsContent).toContain('ChatGPT-like service');
    expect(wsContent).toContain('AI Agents & DeepSeek (Image 2)');

    // 2. Verify expanded 4 cards descriptions
    expect(wsContent).toContain('Filters vocal throat clearing');
    expect(wsContent).toContain('Deduplicates 1-to-5 word phrase loops');
    expect(wsContent).toContain('Detects spoken backtrack triggers');
    expect(wsContent).toContain('enforces grammatical articles');
  });

  it('verifies DictationStore StrictMode listener re-initialization and processing state', () => {
    const store = useDictationStore.getState();
    const unlisten1 = store.initListeners();
    expect(useDictationStore.getState().listenersInitialized).toBe(true);
    unlisten1();
    expect(useDictationStore.getState().listenersInitialized).toBe(false);

    const unlisten2 = store.initListeners();
    expect(useDictationStore.getState().listenersInitialized).toBe(true);
    unlisten2();
  });

  it('verifies Analytics uses real history aggregation without hardcoded fake charts', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const analyticsContent = fs.readFileSync(path.resolve(__dirname, '../pages/Analytics.tsx'), 'utf-8');

    expect(analyticsContent).not.toContain('[340, 520, 810, 430, 950, 240');
    expect(analyticsContent).toContain('dayBuckets');
    expect(analyticsContent).toContain('efficiencyBoostPct');
  });

  it('verifies MeetingAssistant pause/resume wiring, HTML escaping, and no fake fallback transcript', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const maContent = fs.readFileSync(path.resolve(__dirname, '../pages/MeetingAssistant.tsx'), 'utf-8');

    expect(maContent).toContain('await api.pauseRecording()');
    expect(maContent).toContain('await api.resumeRecording()');
    expect(maContent).toContain('escapeHtml');
    expect(maContent).not.toContain('Team reviewed operational status, aligned on key milestones');
  });

  it('verifies Settings and LocalModels expose all models, clipboard delay control, and path saver', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const settingsContent = fs.readFileSync(path.resolve(__dirname, '../pages/Settings.tsx'), 'utf-8');
    const localModelsContent = fs.readFileSync(path.resolve(__dirname, '../pages/LocalModels.tsx'), 'utf-8');

    expect(settingsContent).toContain('distil-large-v3');
    expect(settingsContent).toContain('large-v3-turbo');
    expect(settingsContent).toContain('restore_clipboard_delay_ms');
    expect(settingsContent).toContain('clean_sentences');
    expect(localModelsContent).toContain('handleSaveCustomPath');
    expect(localModelsContent).not.toContain('wpm: 280');
  });

  it('verifies offline HTML (no external font requests), AiRouter default selectors, and workspace upsert deduplication', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const htmlContent = fs.readFileSync(path.resolve(__dirname, '../../index.html'), 'utf-8');
    const routerContent = fs.readFileSync(path.resolve(__dirname, '../pages/AiRouter.tsx'), 'utf-8');
    const wsContent = fs.readFileSync(path.resolve(__dirname, '../pages/WritingStyles.tsx'), 'utf-8');

    expect(htmlContent).not.toContain('fonts.googleapis.com');
    expect(routerContent).toContain('default_local_model');
    expect(routerContent).toContain('default_cloud_provider');
    expect(routerContent).toContain('default_cloud_model');
    expect(wsContent).not.toContain('(?:^|[.!?\n]\\s*)(?:.+?)[,\\s]+(wait let me start over');

    // Verify duplicate dictionary/snippet updates do not duplicate items in workspace store
    await useWorkspaceStore.getState().loadDictionary();
    const beforeLen = useWorkspaceStore.getState().dictionary.length;
    await useWorkspaceStore.getState().addDictionaryWord('Amiyo', 'Amiyo', 'Names');
    await useWorkspaceStore.getState().addDictionaryWord('Amiyo', 'Amiyo Garai', 'Names');
    const afterLen = useWorkspaceStore.getState().dictionary.length;
    expect(afterLen).toBeLessThanOrEqual(beforeLen + 1);
  });

  it('verifies PillWidget drag stopPropagation, Dashboard/LiveDictation error banners, and Settings error feedback', async () => {
    const fs = await import('fs');
    const path = await import('path');
    const pillContent = fs.readFileSync(path.resolve(__dirname, '../components/layout/PillWidget.tsx'), 'utf-8');
    const dashContent = fs.readFileSync(path.resolve(__dirname, '../pages/Dashboard.tsx'), 'utf-8');
    const liveContent = fs.readFileSync(path.resolve(__dirname, '../pages/LiveDictation.tsx'), 'utf-8');
    const settingsContent = fs.readFileSync(path.resolve(__dirname, '../pages/Settings.tsx'), 'utf-8');

    expect(pillContent).toContain('e.stopPropagation()');
    expect(pillContent).toContain('No speech');
    expect(dashContent).toContain('testResult.ok');
    expect(liveContent).toContain('testFeedback.ok');
    expect(liveContent).toContain('NO SPEECH DETECTED');
    expect(settingsContent).toContain('hotkeyError');
    expect(settingsContent).toContain('Refresh Devices');
  });

  it('verifies end-to-end store dictation lifecycle, atomic settings update & rollback, and page sync fixes', async () => {
    const fs = await import('fs');
    const path = await import('path');

    // 1. Default clipboard restore delay consistency
    expect(useSettingsStore.getState().settings.restore_clipboard_delay_ms).toBe('350');

    // 2. Atomic multi-key settings update & rollback on API failure
    await useSettingsStore.getState().updateSettings({
      vad_auto_stop: 'false',
      silence_cutoff_ms: '0',
    });
    expect(useSettingsStore.getState().settings.vad_auto_stop).toBe('false');
    expect(useSettingsStore.getState().settings.silence_cutoff_ms).toBe('0');

    const origSave = api.saveSettings;
    api.saveSettings = async () => {
      throw new Error('simulated IPC error');
    };
    await expect(
      useSettingsStore.getState().updateSettings({ vad_auto_stop: 'true', silence_cutoff_ms: '5000' })
    ).rejects.toThrow('simulated IPC error');
    // Must roll back cleanly
    expect(useSettingsStore.getState().settings.vad_auto_stop).toBe('false');
    expect(useSettingsStore.getState().settings.silence_cutoff_ms).toBe('0');
    api.saveSettings = origSave;

    // 3. DictationStore start -> pause -> resume -> stop workflow
    await useDictationStore.getState().startRecording();
    expect(useDictationStore.getState().state).toBe('recording');
    await useDictationStore.getState().pauseRecording();
    expect(useDictationStore.getState().state).toBe('paused');
    await useDictationStore.getState().resumeRecording();
    expect(useDictationStore.getState().state).toBe('recording');
    await useDictationStore.getState().stopRecording();
    expect(useDictationStore.getState().state).toBe('completed');
    expect(useDictationStore.getState().cleanedText.length).toBeGreaterThan(0);

    // 4. Auto-reset timer preserves cleanedText for Live Studio inspection while resetting state to idle
    await new Promise((r) => setTimeout(r, 1950));
    expect(useDictationStore.getState().state).toBe('idle');
    expect(useDictationStore.getState().cleanedText.length).toBeGreaterThan(0);

    // 5. Verify page synchronization improvements
    const localModels = fs.readFileSync(path.resolve(__dirname, '../pages/LocalModels.tsx'), 'utf-8');
    const meetingAssistant = fs.readFileSync(path.resolve(__dirname, '../pages/MeetingAssistant.tsx'), 'utf-8');
    const privacyCenter = fs.readFileSync(path.resolve(__dirname, '../pages/PrivacyCenter.tsx'), 'utf-8');
    const aiRouter = fs.readFileSync(path.resolve(__dirname, '../pages/AiRouter.tsx'), 'utf-8');

    expect(localModels).toContain('SETUP REQUIRED');
    expect(localModels).toContain('max="5000"');
    expect(meetingAssistant).toContain('isRecordingRef');
    expect(privacyCenter).toContain('useWorkspaceStore.getState().clearAllHistory()');
    expect(aiRouter).toContain('providerModels');
  });

  it('verifies fast startup optimizations, loadAll coalescing, and OS name auto-fixing', async () => {
    const fs = await import('fs');
    const path = await import('path');

    // 1. Concurrent loadAll calls should coalesce into a single promise and set hasLoaded
    const p1 = useWorkspaceStore.getState().loadAll();
    const p2 = useWorkspaceStore.getState().loadAll();
    expect(p1).toBe(p2);
    await p1;
    expect(useWorkspaceStore.getState().hasLoaded).toBe(true);

    // 2. Verify App lazy-loading & pill window load isolation
    const appContent = fs.readFileSync(path.resolve(__dirname, '../App.tsx'), 'utf-8');
    expect(appContent).toContain('detectPillWindow');
    expect(appContent).toContain('if (!isPillWindow)');
    expect(appContent).toContain('Suspense');
    expect(appContent).toContain('lazy(');

    // 3. Verify backend startup caching & OS name normalization rules exist in WritingStyles & Rust AI
    const wsContent = fs.readFileSync(path.resolve(__dirname, '../pages/WritingStyles.tsx'), 'utf-8');
    expect(wsContent).toContain('macOS');
    expect(wsContent).toContain('iOS');
    expect(wsContent).toContain('iPadOS');
    expect(wsContent).toContain('ChromeOS');
    expect(wsContent).toContain('Windows 11');
    expect(wsContent).toContain('Ubuntu');
    expect(wsContent).toContain('Android');

    const sttRs = fs.readFileSync(path.resolve(__dirname, '../../src-tauri/src/stt/mod.rs'), 'utf-8');
    expect(sttRs).toContain('RUNTIME_CACHE_TTL_SECS');
    expect(sttRs).toContain('resolve_in_path');

    const dbRs = fs.readFileSync(path.resolve(__dirname, '../../src-tauri/src/db/mod.rs'), 'utf-8');
    expect(dbRs).toContain('seed_version');
    expect(dbRs).toContain('conn.transaction()');
  });

  it('verifies macOS Info.plist permissions, extended error retention, and actionable status banners', async () => {
    const fs = await import('fs');
    const path = await import('path');

    const infoPlist = fs.readFileSync(path.resolve(__dirname, '../../src-tauri/Info.plist'), 'utf-8');
    expect(infoPlist).toContain('NSMicrophoneUsageDescription');
    expect(infoPlist).toContain('NSAppleEventsUsageDescription');

    const dictStore = fs.readFileSync(path.resolve(__dirname, '../stores/useDictationStore.ts'), 'utf-8');
    expect(dictStore).toContain('scheduleAutoReset(15000)');
    expect(dictStore).not.toContain('scheduleAutoReset(2500)');

    const dashboard = fs.readFileSync(path.resolve(__dirname, '../pages/Dashboard.tsx'), 'utf-8');
    expect(dashboard).toContain('Dictation Error');
    expect(dashboard).toContain('hotkeyWarning');

    const localModels = fs.readFileSync(path.resolve(__dirname, '../pages/LocalModels.tsx'), 'utf-8');
    expect(localModels).toContain('runtime_available');
    expect(localModels).toContain('model_downloaded');
    expect(localModels).toContain('Re-check Runtime');

    const settingsPage = fs.readFileSync(path.resolve(__dirname, '../pages/Settings.tsx'), 'utf-8');
    expect(settingsPage).toContain('amiyo-hotkey-error');
    expect(settingsPage).toContain('getOfflineSystemStatus');
  });

  it('verifies Windows focus restoration, UIPI SendInput check, tray restore, and Windows CLI lookup', async () => {
    const fs = await import('fs');
    const path = await import('path');

    const inputRs = fs.readFileSync(path.resolve(__dirname, '../../src-tauri/src/input/mod.rs'), 'utf-8');
    expect(inputRs).toContain('if !use_clipboard || is_console');
    expect(inputRs).not.toContain('text.len() <= 800');
    expect(inputRs).toContain('Target application window was closed');
    expect(inputRs).toContain('Windows blocked simulated keystrokes');

    const libRs = fs.readFileSync(path.resolve(__dirname, '../../src-tauri/src/lib.rs'), 'utf-8');
    expect(libRs).toContain('restore_and_focus_window');
    expect(libRs).toContain('is_minimized');

    const sttRs = fs.readFileSync(path.resolve(__dirname, '../../src-tauri/src/stt/mod.rs'), 'utf-8');
    expect(sttRs).toContain('WindowsApps');
    expect(sttRs).toContain('current_exe()');
  });

  it('never finishes a meeting as a dictation, and opens the Meetings page instead', async () => {
    useWorkspaceStore.setState({ isMeetingRecording: true, activePage: 'dashboard' });
    useDictationStore.setState({ state: 'recording' });
    await useDictationStore.getState().stopRecording();
    expect(useDictationStore.getState().state).toBe('recording');
    expect(useWorkspaceStore.getState().activePage).toBe('meeting-assistant');
    useWorkspaceStore.setState({ isMeetingRecording: false, activePage: 'dashboard' });
    useDictationStore.getState().reset();
  });

  it('improves text once a key is saved, and stops when the last key is removed', async () => {
    await api.setAiImprovement(false);
    const saved = await api.setCloudApiKey('nvidia', 'test');
    expect(saved).toMatchObject({ improve_text: true, mode: 'Local', default_cloud_provider: 'nvidia' });
    const removed = await api.deleteCloudApiKey('nvidia');
    expect(removed.improve_text).toBe(false);
  });
});
