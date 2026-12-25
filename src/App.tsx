import React, { Suspense, lazy, useEffect, useState } from 'react';
import { TitleBar } from './components/layout/TitleBar';
import { Sidebar } from './components/layout/Sidebar';
import { PillWidget } from './components/layout/PillWidget';
import { Dashboard } from './pages/Dashboard';
import { useWorkspaceStore } from './stores/useWorkspaceStore';
import { useSettingsStore } from './stores/useSettingsStore';
import { useDictationStore } from './stores/useDictationStore';
import { isTauri, onNavigate, onDictationEvent } from './lib/tauri';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';

const LiveDictation = lazy(() => import('./pages/LiveDictation').then((m) => ({ default: m.LiveDictation })));
const History = lazy(() => import('./pages/History').then((m) => ({ default: m.History })));
const Dictionary = lazy(() => import('./pages/Dictionary').then((m) => ({ default: m.Dictionary })));
const Snippets = lazy(() => import('./pages/Snippets').then((m) => ({ default: m.Snippets })));
const WritingStyles = lazy(() => import('./pages/WritingStyles').then((m) => ({ default: m.WritingStyles })));
const MeetingAssistant = lazy(() => import('./pages/MeetingAssistant').then((m) => ({ default: m.MeetingAssistant })));
const LocalModels = lazy(() => import('./pages/LocalModels').then((m) => ({ default: m.LocalModels })));
const CloudProviders = lazy(() => import('./pages/CloudProviders').then((m) => ({ default: m.CloudProviders })));
const AiRouter = lazy(() => import('./pages/AiRouter').then((m) => ({ default: m.AiRouter })));
const PrivacyCenter = lazy(() => import('./pages/PrivacyCenter').then((m) => ({ default: m.PrivacyCenter })));
const Analytics = lazy(() => import('./pages/Analytics').then((m) => ({ default: m.Analytics })));
const Settings = lazy(() => import('./pages/Settings').then((m) => ({ default: m.Settings })));

const detectPillWindow = (): boolean => {
  if (typeof window !== 'undefined' && window.location.search.includes('window=pill')) {
    return true;
  }
  if (isTauri()) {
    try {
      return getCurrentWebviewWindow().label === 'pill';
    } catch {
      return false;
    }
  }
  return false;
};

// The page background would show as a dark box behind the pill's rounded corners
if (detectPillWindow()) {
  document.documentElement.style.background = 'transparent';
  document.body.style.background = 'transparent';
}

const PageLoader: React.FC = () => (
  <div className="h-full w-full flex items-center justify-center text-xs text-slate-400">
    Loading view...
  </div>
);

export const App: React.FC = () => {
  const [isPillWindow] = useState<boolean>(() => detectPillWindow());
  const { activePage, setActivePage, loadAll, isMeetingRecording } = useWorkspaceStore();
  const { loadSettings } = useSettingsStore();

  useEffect(() => {
    // Pill window only needs dictation events & settings — avoid loading history/analytics/meetings redundantly
    loadSettings();
    if (!isPillWindow) {
      loadAll();
    }
    const unlistenDictation = useDictationStore.getState().initListeners();

    // Listen for tray navigation
    const unlistenNav = onNavigate((page) => {
      setActivePage(page as any);
    });

    // Listen for autonomous voice style changes
    const unlistenStyle = onDictationEvent<string>('amiyo-style-changed', (newStyle) => {
      useSettingsStore.setState((state) => ({
        settings: { ...state.settings, style: newStyle },
      }));
    });

    return () => {
      unlistenNav();
      unlistenStyle();
      unlistenDictation();
    };
  }, [isPillWindow, loadSettings, loadAll, setActivePage]);

  // If floating pill window, render pill widget directly
  if (isPillWindow) {
    return (
      <div className="w-screen h-screen p-1 bg-transparent overflow-hidden">
        <PillWidget />
      </div>
    );
  }

  // Otherwise render full desktop workspace
  return (
    <div className="w-screen h-screen flex flex-col bg-[#080C14] text-slate-100 overflow-hidden font-sans">
      {/* Native Drag Titlebar */}
      <TitleBar />

      {/* Main Workspace Frame */}
      <div className="flex-1 flex overflow-hidden">
        {/* Sidebar */}
        <Sidebar />

        {/* Dynamic Page Router */}
        <main className="flex-1 overflow-hidden bg-[#0A0E17]/60">
          <Suspense fallback={<PageLoader />}>
            {activePage === 'dashboard' && <Dashboard />}
            {activePage === 'live-dictation' && <LiveDictation />}
            {activePage === 'history' && <History />}
            {activePage === 'dictionary' && <Dictionary />}
            {activePage === 'snippets' && <Snippets />}
            {activePage === 'writing-styles' && <WritingStyles />}
            {/* Stays mounted while recording: unmounting it would discard the meeting */}
            {(activePage === 'meeting-assistant' || isMeetingRecording) && (
              <div className={activePage === 'meeting-assistant' ? 'h-full' : 'hidden'}>
                <MeetingAssistant />
              </div>
            )}
            {activePage === 'local-models' && <LocalModels />}
            {activePage === 'cloud-providers' && <CloudProviders />}
            {activePage === 'ai-router' && <AiRouter />}
            {activePage === 'privacy-center' && <PrivacyCenter />}
            {activePage === 'analytics' && <Analytics />}
            {activePage === 'settings' && <Settings />}
          </Suspense>
        </main>
      </div>
    </div>
  );
};

export default App;
