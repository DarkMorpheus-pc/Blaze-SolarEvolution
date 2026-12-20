/**
 * @license
 * SPDX-License-Identifier: Apache-2.0
 */

import React, { useEffect, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Moon,
  PanelLeft,
  Sun,
  X,
} from 'lucide-react';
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

const SECTION_META: Record<SectionId, { title: string; helpText: string }> = {
  general: {
    title: 'Genel & Kurulum',
    helpText:
      'KVM + reims-vgpu (Vulkan) sanal makinesini başlatır, vCPU/RAM sınırlarını düzenler ve macOS Tahoe kurtarma imajını yönetir. Hızlı geçiş: Alt+1.',
  },
  apps: {
    title: 'Uygulamalar',
    helpText:
      'Misafir /Applications içindeki uygulamaları Wayland / Niri üzerinde ayrı pencereler halinde çalıştırır ve Linux .desktop kısayollarıyla eşitler. Hızlı geçiş: Alt+2.',
  },
  sharing: {
    title: 'Paylaşım & Disk',
    helpText:
      '127.0.0.1 üzerinden misafir http://10.0.2.2 adresine düşük gecikmeli WebDAV köprüsü kurar ve Btrfs alt birimlerinde sıfır kopyalı CoW anlık görüntü alır. Hızlı geçiş: Alt+3.',
  },
  doctor: {
    title: 'Doktor',
    helpText:
      '/dev/kvm, /dev/udmabuf, Vulkan 1.3+ sürücüleri ve vm.lru_gen.min_ttl_ms erken OOM koruma parametrelerini denetler. Hızlı geçiş: Alt+4.',
  },
  aur: {
    title: 'Paket Köprüsü',
    helpText:
      'bsm-toolchain, qemu-system-x86-core, solarui, niri ve spice-server bileşenlerinin kurulu sürümlerini ve bütünlüğünü denetler. Hızlı geçiş: Alt+5.',
  },
};

const NAV_TABS: { id: SectionId; label: string }[] = [
  { id: 'general', label: 'Genel & Kurulum' },
  { id: 'apps', label: 'Uygulamalar' },
  { id: 'sharing', label: 'Paylaşım & Disk' },
  { id: 'doctor', label: 'Doktor' },
  { id: 'aur', label: 'Paket Köprüsü' },
];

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
    lastActionNote: 'Yükleniyor…',
  },
  setup: {
    percent: 0,
    stageLabel: 'Durum okunuyor…',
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
  doctorOverall: 'Denetleniyor…',
  selinuxMode: 'enforcing',
  doctorChecks: [],
  aurPackages: [],
  statusMessage: 'Portadora macOS (BSM) arka ucuna bağlanılıyor…',
};

export default function App() {
  const [state, setState] = useState<PortadoraState>(EMPTY_STATE);
  const [theme, setTheme] = useState<'dark' | 'light'>('dark');
  const [sidebarCollapsed, setSidebarCollapsed] = useState(false);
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
          err instanceof Error ? err.message : 'BSM arka ucuna bağlanılamadı.'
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
        const msg = res.error || 'İşlem başarısız oldu.';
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
      const msg = err instanceof Error ? err.message : 'Bağlantı hatası.';
      setActionError(msg);
      return { ok: false, error: msg };
    } finally {
      setBusy(false);
    }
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
        if (idx >= 0 && idx < NAV_TABS.length) {
          e.preventDefault();
          navigateToSection(NAV_TABS[idx].id);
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
  const currentMeta = SECTION_META[state.activeSection];

  return (
    <div
      className="flex min-h-screen w-full"
      style={{ backgroundColor: 'var(--window-bg)', color: 'var(--label)' }}
    >
      <Sidebar
        collapsed={sidebarCollapsed}
        activeSection={state.activeSection}
        onSelectSection={navigateToSection}
        vmName={state.vmName}
        vmState={state.vmState}
        appCount={state.apps.length}
        doctorWarnCount={doctorWarnCount}
        aurUpdatesCount={aurUpdatesCount}
      />

      <div className="flex min-w-0 flex-1 flex-col">
        <header className="macos-toolbar sticky top-0 z-10 flex flex-col">
          <div className="flex h-[52px] items-center justify-between gap-3 px-3 sm:px-5">
            <div className="flex min-w-0 items-center gap-1">
              <button
                type="button"
                onClick={() => setSidebarCollapsed((c) => !c)}
                title={
                  sidebarCollapsed
                    ? 'Kenar çubuğunu göster'
                    : 'Kenar çubuğunu gizle'
                }
                aria-label="Kenar çubuğunu aç/kapat"
                className="macos-toolbar-item"
              >
                <PanelLeft className="h-4 w-4" aria-hidden="true" />
              </button>

              <button
                type="button"
                onClick={handleGoBack}
                disabled={historyIndex <= 0}
                title="Geri"
                aria-label="Önceki bölüme dön"
                className="macos-toolbar-item"
              >
                <ChevronLeft className="h-4 w-4" aria-hidden="true" />
              </button>

              <button
                type="button"
                onClick={handleGoForward}
                disabled={historyIndex >= history.length - 1}
                title="İleri"
                aria-label="Sonraki bölüme git"
                className="macos-toolbar-item"
              >
                <ChevronRight className="h-4 w-4" aria-hidden="true" />
              </button>

              <h1
                className="ml-1.5 truncate text-[15px] font-semibold tracking-tight"
                style={{ color: 'var(--label)' }}
              >
                {currentMeta.title}
              </h1>
            </div>

            <div className="flex items-center gap-2">
              <span
                className="hidden max-w-[260px] truncate text-[11.5px] md:inline"
                style={{
                  color: actionError ? 'var(--sys-red)' : 'var(--label-2)',
                }}
                title={actionError || state.statusMessage}
              >
                {busy
                  ? 'İşlem yürütülüyor…'
                  : actionError || state.statusMessage}
              </span>

              <button
                type="button"
                onClick={() => {
                  const next = theme === 'dark' ? 'light' : 'dark';
                  setTheme(next);
                  void runBsmAction('set_theme', { theme: next });
                }}
                aria-label={
                  theme === 'dark' ? 'Açık temaya geç' : 'Koyu temaya geç'
                }
                title={theme === 'dark' ? 'Açık Görünüm' : 'Koyu Görünüm'}
                className="macos-toolbar-item"
              >
                {theme === 'dark' ? (
                  <Sun className="h-4 w-4" aria-hidden="true" />
                ) : (
                  <Moon className="h-4 w-4" aria-hidden="true" />
                )}
              </button>
            </div>
          </div>

          <nav
            aria-label="Bölüm geçiş çubuğu"
            className="flex gap-1 overflow-x-auto px-3 pb-2.5 lg:hidden"
          >
            {NAV_TABS.map((tab) => {
              const active = tab.id === state.activeSection;
              return (
                <button
                  key={tab.id}
                  type="button"
                  onClick={() => navigateToSection(tab.id)}
                  className="shrink-0 rounded-md px-2.5 py-1 text-[12px] font-medium"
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
                  {tab.label}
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
                    return {
                      ok: false,
                      error: 'vCPU sayısı 1 ile 64 arasında olmalıdır.',
                    };
                  }
                  if (draft.ramMib < 2048) {
                    return {
                      ok: false,
                      error: 'RAM miktarı en az 2048 MiB olmalıdır.',
                    };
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
                onToggleLaunchApp={(appId) =>
                  void dispatchAction('apps_launch', { appId })
                }
                onSyncShortcuts={() => void dispatchAction('apps_sync')}
                onRefreshApps={() => void dispatchAction('refresh')}
                onInstallPackage={async (pkgPath) =>
                  await dispatchAction('apps_install', { path: pkgPath })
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
                onToggleWebdav={() => void dispatchAction('toggle_webdav')}
                onToggleMapping={(mappingId) =>
                  void dispatchAction('toggle_mapping', { mappingId })
                }
                onAddMapping={async (guestPath, hostPath) =>
                  await dispatchAction('add_mapping', { guestPath, hostPath })
                }
                onCreateSnapshot={async (label) =>
                  await dispatchAction('create_snapshot', { label })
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
                onRescan={() => void dispatchAction('doctor_rescan')}
                onRemediate={(checkId) =>
                  void dispatchAction('doctor_remediate', { checkId })
                }
              />
            )}

            {state.activeSection === 'aur' && (
              <AurBridgeView
                packages={state.aurPackages}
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
                  aria-label={`${currentMeta.title} yardımı`}
                  className="macos-group-box absolute right-0 bottom-8 z-20 w-72 p-3.5 shadow-xl"
                >
                  <div className="flex items-start justify-between gap-2">
                    <span
                      className="text-[12px] font-semibold"
                      style={{ color: 'var(--label)' }}
                    >
                      {currentMeta.title} Hakkında
                    </span>
                    <button
                      type="button"
                      onClick={() => setHelpOpen(false)}
                      aria-label="Yardım balonunu kapat"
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
                aria-label="Yardım"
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
        title="macOS Sanal Makinesi Durdurulsun mu?"
        description={`${state.vmName} üzerindeki açık Wayland uygulama pencereleri kapatılacak ve oturum sonlandırılacak.`}
        confirmLabel="Durdur"
        cancelLabel="Vazgeç"
        destructive
        onCancel={() => setConfirmStopVmOpen(false)}
        onConfirm={() => {
          setConfirmStopVmOpen(false);
          void dispatchAction('vm_stop', { force: false });
        }}
      />

      <ConfirmDialog
        open={Boolean(snapshotToDelete)}
        title="Anlık Görüntü Silinsin mi?"
        description={
          snapshotToDelete
            ? `"${snapshotToDelete.label}" adlı Btrfs CoW anlık görüntüsü kalıcı olarak kaldırılacak. Bu işlem geri alınamaz.`
            : ''
        }
        confirmLabel="Sil"
        cancelLabel="Vazgeç"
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
