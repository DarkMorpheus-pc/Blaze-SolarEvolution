/**
 * @license
 * SPDX-License-Identifier: Apache-2.0
 */

import React, { useEffect, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Cpu,
  Moon,
  PanelLeft,
  Sun,
  X,
} from 'lucide-react';
import { Locale, TRANSLATIONS } from './i18n/translations';
import {
  bootstrapBsm,
  fetchBsmState,
  runBsmAction,
} from './api/bsmClient';
import {
  BtrfsSnapshot,
  PortadoraState,
  SectionId,
  VmResources,
} from './types/portadora';
import { Sidebar } from './components/Sidebar';
import { GeneralSetupView } from './components/GeneralSetupView';
import { ApplicationsView } from './components/ApplicationsView';
import { SharingDiskView } from './components/SharingDiskView';
import { DoctorView } from './components/DoctorView';
import { AurBridgeView } from './components/AurBridgeView';
import { ConfirmDialog } from './components/ConfirmDialog';

const SECTION_ORDER: SectionId[] = [
  'general',
  'apps',
  'sharing',
  'doctor',
  'aur',
];

function getInitialLocale(): Locale {
  try {
    const saved = window.localStorage.getItem('portadora_locale');
    if (saved === 'en' || saved === 'tr') return saved;
  } catch {
    // Ignore storage read errors in restricted frames
  }
  return 'tr';
}

const EMPTY_STATE: PortadoraState = {
  activeSection: 'general',
  vmName: 'macOS-Tahoe',
  vmState: 'stopped',
  displayMode: 'seamless',
  sshPort: 10022,
  vncPort: 5900,
  rssMib: 0,
  resources: {
    vcpu: 4,
    ramMib: 8192,
    resolution: '1920x1080',
    gpuBackend: 'reims-vgpu (Vulkan)',
  },
  toolchain: {
    version: 'bsm-toolchain',
    installed: false,
    verifiedSha256: false,
    scriptPrepared: false,
    lastActionNote: '…',
  },
  setup: {
    percent: 0,
    stageLabel: '…',
    localImagePath: null,
    storageDir: '~/.local/share/bsm',
    mediaMounted: false,
    adminPasswordUpdatedAt: null,
  },
  apps: [],
  desktopShortcutsSynced: 0,
  webdavEnabled: true,
  webdavGuestUrl: 'http://10.0.2.2:18080',
  webdavHostBind: '127.0.0.1:18080',
  webdavMappings: [],
  snapshots: [],
  doctorOverall: '…',
  selinuxMode: 'enforcing',
  doctorChecks: [],
  aurPackages: [],
  statusMessage: '',
};

export default function App() {
  const [locale, setLocale] = useState<Locale>(getInitialLocale);
  const t = TRANSLATIONS[locale];

  const [state, setState] = useState<PortadoraState>(() => ({
    ...EMPTY_STATE,
    statusMessage: TRANSLATIONS[getInitialLocale()].messages.initialReady,
  }));
  const [theme, setTheme] = useState<'dark' | 'light'>('dark');
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
  const [mobileLogoFailed, setMobileLogoFailed] = useState(false);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);

  const [history, setHistory] = useState<SectionId[]>(['general']);
  const [historyIndex, setHistoryIndex] = useState(0);

  const [helpOpen, setHelpOpen] = useState(false);
  const [confirmStopVmOpen, setConfirmStopVmOpen] = useState(false);
  const [snapshotToDelete, setSnapshotToDelete] =
    useState<BtrfsSnapshot | null>(null);

  useEffect(() => {
    const root = document.documentElement;
    if (theme === 'dark') {
      root.classList.add('dark');
    } else {
      root.classList.remove('dark');
    }
  }, [theme]);

  useEffect(() => {
    document.documentElement.lang = locale;
    try {
      window.localStorage.setItem('portadora_locale', locale);
    } catch {
      // Ignore storage write errors in restricted frames
    }
  }, [locale]);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const boot = await bootstrapBsm();
        if (!active) return;
        setTheme(boot.theme);
        const initialState = await fetchBsmState();
        if (!active) return;
        const startSec = boot.initialSection || 'general';
        setState({ ...initialState, activeSection: startSec });
        setHistory([startSec]);
        setHistoryIndex(0);
        setActionError(null);
      } catch (err) {
        if (!active) return;
        setActionError(
          err instanceof Error ? err.message : 'BSM backend unavailable.'
        );
      }
    })();
    return () => {
      active = false;
    };
  }, []);

  const dispatchAction = async (
    action: string,
    payload: Record<string, unknown> = {}
  ): Promise<{ ok: boolean; error?: string }> => {
    setBusy(true);
    setActionError(null);
    try {
      const res = await runBsmAction(action, payload);
      if (!res.ok) {
        const msg = res.error || 'Action failed.';
        setActionError(msg);
        return { ok: false, error: msg };
      }
      if (res.state) {
        const nextState = res.state;
        setState((prev) => ({
          ...nextState,
          activeSection: prev.activeSection,
        }));
      }
      return { ok: true };
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Connection error.';
      setActionError(msg);
      return { ok: false, error: msg };
    } finally {
      setBusy(false);
    }
  };

  const handleSelectLocale = (nextLocale: Locale) => {
    if (nextLocale === locale) return;
    setLocale(nextLocale);
    setState((prev) => ({
      ...prev,
      statusMessage: TRANSLATIONS[nextLocale].messages.initialReady,
    }));
  };

  const navigateToSection = (nextSection: SectionId) => {
    setHelpOpen(false);
    setState((prev) => {
      if (prev.activeSection === nextSection) return prev;
      return { ...prev, activeSection: nextSection };
    });
    setHistory((prevHist) => {
      if (prevHist[historyIndex] === nextSection) return prevHist;
      const sliced = prevHist.slice(0, historyIndex + 1);
      const updated = [...sliced, nextSection];
      setHistoryIndex(updated.length - 1);
      return updated;
    });
  };

  const handleGoBack = () => {
    if (historyIndex <= 0) return;
    const prevIdx = historyIndex - 1;
    setHistoryIndex(prevIdx);
    setHelpOpen(false);
    setState((prev) => ({ ...prev, activeSection: history[prevIdx] }));
  };

  const handleGoForward = () => {
    if (historyIndex >= history.length - 1) return;
    const nextIdx = historyIndex + 1;
    setHistoryIndex(nextIdx);
    setHelpOpen(false);
    setState((prev) => ({ ...prev, activeSection: history[nextIdx] }));
  };

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && helpOpen) {
        setHelpOpen(false);
      }
      if (e.altKey && !e.ctrlKey && !e.metaKey) {
        const idx = Number(e.key) - 1;
        if (idx >= 0 && idx < SECTION_ORDER.length) {
          e.preventDefault();
          navigateToSection(SECTION_ORDER[idx]);
        }
      }
    };
    window.addEventListener('keydown', handleKeyDown);
    return () => window.removeEventListener('keydown', handleKeyDown);
  });

  const doctorWarnCount = state.doctorChecks.filter(
    (c) => c.severity !== 'pass'
  ).length;
  const aurUpdatesCount = state.aurPackages.filter((p) => !p.synced).length;
  const currentMeta = t.sections[state.activeSection];

  return (
    <div
      className="flex min-h-screen w-full"
      style={{ backgroundColor: 'var(--window-bg)', color: 'var(--label)' }}
    >
      <Sidebar
        collapsed={sidebarCollapsed}
        activeSection={state.activeSection}
        onSelectSection={navigateToSection}
        appCount={state.apps.length}
        doctorWarnCount={doctorWarnCount}
        aurUpdatesCount={aurUpdatesCount}
        t={t}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="macos-toolbar sticky top-0 z-30 px-3.5 sm:px-5">
          <div className="flex min-h-[52px] items-center justify-between gap-3">
            <div className="flex min-w-0 items-center gap-1.5">
              <button
                type="button"
                onClick={() => setSidebarCollapsed((c) => !c)}
                aria-label={
                  sidebarCollapsed
                    ? t.toolbar.showSidebar
                    : t.toolbar.hideSidebar
                }
                className="macos-toolbar-item hidden lg:inline-flex"
              >
                <PanelLeft className="h-4 w-4" aria-hidden="true" />
              </button>

              <div
                className={`flex items-center gap-2 pr-1 ${
                  sidebarCollapsed ? 'flex' : 'lg:hidden'
                }`}
              >
                {!mobileLogoFailed ? (
                  <img
                    src="/assets/portadora-logo.png"
                    alt={t.brandTitle}
                    referrerPolicy="no-referrer"
                    onError={() => setMobileLogoFailed(true)}
                    className="h-6 w-6 shrink-0 object-contain"
                  />
                ) : (
                  <span
                    aria-hidden="true"
                    className="flex h-6 w-6 shrink-0 items-center justify-center rounded-[6px] text-white"
                    style={{
                      background:
                        'linear-gradient(145deg, #6d28d9 0%, #312e81 100%)',
                    }}
                  >
                    <Cpu className="h-3 w-3" />
                  </span>
                )}
                <span
                  className="hidden text-[13px] font-semibold tracking-tight whitespace-nowrap sm:inline"
                  style={{ color: 'var(--label)' }}
                >
                  {t.brandTitle}
                </span>
                <span
                  aria-hidden="true"
                  className="hidden text-[13px] sm:inline"
                  style={{ color: 'var(--label-3)' }}
                >
                  ·
                </span>
              </div>

              <div className="hidden items-center sm:flex">
                <button
                  type="button"
                  onClick={handleGoBack}
                  disabled={historyIndex <= 0}
                  aria-label={t.toolbar.backPane}
                  className="macos-toolbar-item"
                >
                  <ChevronLeft className="h-4 w-4" aria-hidden="true" />
                </button>
                <button
                  type="button"
                  onClick={handleGoForward}
                  disabled={historyIndex >= history.length - 1}
                  aria-label={t.toolbar.forwardPane}
                  className="macos-toolbar-item"
                >
                  <ChevronRight className="h-4 w-4" aria-hidden="true" />
                </button>
              </div>

              <h1
                className="ml-1 truncate text-[15px] font-semibold tracking-tight"
                style={{ color: 'var(--label)' }}
              >
                {currentMeta.title}
              </h1>
            </div>

            <div className="flex shrink-0 items-center gap-2">
              <span
                role="status"
                aria-live="polite"
                className="hidden max-w-[260px] truncate text-[12px] md:inline-block"
                style={{
                  color: actionError ? 'var(--sys-red)' : 'var(--label-2)',
                }}
                title={actionError || state.statusMessage}
              >
                {busy ? '…' : actionError || state.statusMessage}
              </span>

              <div
                role="group"
                aria-label={t.toolbar.languageSwitchAria}
                className="inline-flex items-center gap-0.5 rounded-[6px] p-[2px]"
                style={{ backgroundColor: 'var(--segment-track)' }}
              >
                {(['tr', 'en'] as const).map((langCode) => {
                  const active = locale === langCode;
                  return (
                    <button
                      key={langCode}
                      type="button"
                      onClick={() => handleSelectLocale(langCode)}
                      aria-pressed={active}
                      className="min-h-[22px] rounded-[4.5px] px-2 py-0.5 text-[11.5px] font-semibold uppercase whitespace-nowrap transition-all duration-100"
                      style={{
                        backgroundColor: active
                          ? 'var(--segment-thumb)'
                          : 'transparent',
                        boxShadow: active
                          ? 'var(--segment-thumb-shadow)'
                          : 'none',
                        color: 'var(--label)',
                      }}
                    >
                      {langCode.toUpperCase()}
                    </button>
                  );
                })}
              </div>

              <button
                type="button"
                onClick={() => {
                  const next = theme === 'dark' ? 'light' : 'dark';
                  setTheme(next);
                  void runBsmAction('set_theme', { theme: next });
                }}
                aria-label={
                  theme === 'dark'
                    ? t.toolbar.switchToLight
                    : t.toolbar.switchToDark
                }
                className="macos-toolbar-item gap-1.5 text-[12px] font-medium"
              >
                {theme === 'dark' ? (
                  <>
                    <Sun className="h-3.5 w-3.5" aria-hidden="true" />
                    <span className="hidden sm:inline">
                      {t.toolbar.lightLabel}
                    </span>
                  </>
                ) : (
                  <>
                    <Moon className="h-3.5 w-3.5" aria-hidden="true" />
                    <span className="hidden sm:inline">
                      {t.toolbar.darkLabel}
                    </span>
                  </>
                )}
              </button>
            </div>
          </div>

          <nav
            aria-label={t.toolbar.mobileNavAria}
            className="flex items-center gap-1 overflow-x-auto pb-2 lg:hidden"
          >
            {SECTION_ORDER.map((sectionId) => {
              const active = state.activeSection === sectionId;
              return (
                <button
                  key={sectionId}
                  type="button"
                  onClick={() => navigateToSection(sectionId)}
                  className="shrink-0 rounded-md px-2.5 py-1 text-[12px] font-medium whitespace-nowrap transition-colors"
                  style={
                    active
                      ? {
                          backgroundColor: 'var(--sys-blue-solid)',
                          color: '#ffffff',
                        }
                      : {
                          color: 'var(--label-2)',
                        }
                  }
                >
                  {t.sections[sectionId].title}
                </button>
              );
            })}
          </nav>
        </header>

        <main className="flex-1 px-4 py-5 sm:px-7 sm:py-6">
          <div className="mx-auto max-w-[680px]">
            {state.activeSection === 'general' && (
              <GeneralSetupView
                state={state}
                locale={locale}
                t={t}
                onVmAction={(action) => {
                  const actMap = {
                    start: 'vm_start',
                    pause: 'vm_pause',
                    resume: 'vm_resume',
                  };
                  void dispatchAction(actMap[action]);
                }}
                onRequestStopVm={() => setConfirmStopVmOpen(true)}
                onToggleDisplayMode={() =>
                  void dispatchAction('toggle_display_mode')
                }
                onRefreshRuntime={() => void dispatchAction('refresh')}
                onInstallToolchain={() =>
                  void dispatchAction('toolchain_install')
                }
                onPrepareSourceScript={() =>
                  void dispatchAction('toolchain_script')
                }
                onSaveResources={async (draft: VmResources) => {
                  if (draft.vcpu < 1 || draft.vcpu > 64) {
                    return { ok: false, error: t.errors.vcpuRange };
                  }
                  if (draft.ramMib < 2048) {
                    return { ok: false, error: t.errors.ramRange };
                  }
                  return await dispatchAction('save_resources', {
                    vcpu: draft.vcpu,
                    ramMib: draft.ramMib,
                    resolution: draft.resolution,
                    gpuBackend: draft.gpuBackend,
                  });
                }}
                onSelectLocalImg={(filePath) =>
                  void dispatchAction('setup_start', {
                    installerImg: filePath,
                    storageDir: state.setup.storageDir,
                  })
                }
                onSelectStorageDir={(dirPath) =>
                  void dispatchAction('select_storage_dir', {
                    storageDir: dirPath,
                  })
                }
                onStartMacInstall={() =>
                  void dispatchAction('setup_start', {
                    installerImg: state.setup.localImagePath || '',
                    storageDir: state.setup.storageDir,
                  })
                }
                onEjectInstallMedia={() => void dispatchAction('eject_media')}
                onUpdateAdminPassword={(pw) =>
                  void dispatchAction('set_password', { password: pw })
                }
              />
            )}

            {state.activeSection === 'apps' && (
              <ApplicationsView
                apps={state.apps}
                vmRunning={state.vmState === 'running'}
                desktopShortcutsSynced={state.desktopShortcutsSynced}
                t={t}
                onToggleLaunchApp={(appId) =>
                  void dispatchAction('apps_launch', { appId })
                }
                onSyncShortcuts={() => void dispatchAction('apps_sync')}
                onRefreshApps={() => void dispatchAction('refresh')}
                onInstallPackage={(pkgPath) =>
                  dispatchAction('apps_install', { path: pkgPath })
                }
              />
            )}

            {state.activeSection === 'sharing' && (
              <SharingDiskView
                webdavEnabled={state.webdavEnabled}
                webdavHostBind={state.webdavHostBind}
                webdavGuestUrl={state.webdavGuestUrl}
                mappings={state.webdavMappings}
                snapshots={state.snapshots}
                t={t}
                onToggleWebdav={() => void dispatchAction('toggle_webdav')}
                onToggleMapping={(mappingId) =>
                  void dispatchAction('toggle_mapping', { mappingId })
                }
                onAddMapping={(guestPath, hostPath) =>
                  dispatchAction('add_mapping', { guestPath, hostPath })
                }
                onCreateSnapshot={(label) =>
                  dispatchAction('create_snapshot', { label })
                }
                onRestoreSnapshot={(snapId) =>
                  void dispatchAction('restore_snapshot', { snapshotId: snapId })
                }
                onRequestDeleteSnapshot={(snap) => setSnapshotToDelete(snap)}
              />
            )}

            {state.activeSection === 'doctor' && (
              <DoctorView
                overallStatus={state.doctorOverall}
                selinuxMode={state.selinuxMode}
                checks={state.doctorChecks}
                t={t}
                onRescan={() => void dispatchAction('doctor_rescan')}
                onRemediate={(checkId) =>
                  void dispatchAction('doctor_remediate', { checkId })
                }
              />
            )}

            {state.activeSection === 'aur' && (
              <AurBridgeView
                packages={state.aurPackages}
                t={t}
                onSyncAllPackages={() =>
                  void dispatchAction('aur_sync', { pkgId: 'all' })
                }
                onSyncSinglePackage={(pkgId) =>
                  void dispatchAction('aur_sync', { pkgId })
                }
              />
            )}

            <div className="relative mt-6 flex items-center justify-end">
              {helpOpen && (
                <div
                  role="dialog"
                  aria-label={`${currentMeta.title} ${t.toolbar.aboutSuffix}`}
                  className="macos-group-box absolute right-0 bottom-8 z-20 w-72 p-3.5 shadow-xl"
                >
                  <div className="flex items-start justify-between gap-2">
                    <span
                      className="text-[12px] font-semibold"
                      style={{ color: 'var(--label)' }}
                    >
                      {currentMeta.title} — {t.toolbar.aboutSuffix}
                    </span>
                    <button
                      type="button"
                      onClick={() => setHelpOpen(false)}
                      aria-label={t.toolbar.closeHelpAria}
                      className="rounded-sm p-0.5"
                      style={{ color: 'var(--label-2)' }}
                    >
                      <X className="h-3 w-3" aria-hidden="true" />
                    </button>
                  </div>
                  <p
                    className="mt-1 text-[11.5px] leading-relaxed"
                    style={{ color: 'var(--label-2)' }}
                  >
                    {currentMeta.helpText}
                  </p>
                </div>
              )}

              <button
                type="button"
                onClick={() => setHelpOpen((o) => !o)}
                aria-label={t.toolbar.helpButtonAria}
                aria-expanded={helpOpen}
                className="macos-help-btn"
              >
                ?
              </button>
            </div>
          </div>
        </main>
      </div>

      <ConfirmDialog
        open={confirmStopVmOpen}
        title={t.alerts.stopVmTitle}
        description={t.alerts.stopVmDesc(state.vmName)}
        confirmLabel={t.alerts.stopVmConfirm}
        cancelLabel={t.alerts.cancel}
        destructive
        onCancel={() => setConfirmStopVmOpen(false)}
        onConfirm={() => {
          setConfirmStopVmOpen(false);
          void dispatchAction('vm_stop', { force: false });
        }}
      />

      <ConfirmDialog
        open={Boolean(snapshotToDelete)}
        title={t.alerts.deleteSnapTitle}
        description={
          snapshotToDelete ? t.alerts.deleteSnapDesc(snapshotToDelete.label) : ''
        }
        confirmLabel={t.alerts.deleteSnapConfirm}
        cancelLabel={t.alerts.cancel}
        destructive
        onCancel={() => setSnapshotToDelete(null)}
        onConfirm={() => {
          if (!snapshotToDelete) return;
          const id = snapshotToDelete.id;
          setSnapshotToDelete(null);
          void dispatchAction('delete_snapshot', { snapshotId: id });
        }}
      />
    </div>
  );
}
