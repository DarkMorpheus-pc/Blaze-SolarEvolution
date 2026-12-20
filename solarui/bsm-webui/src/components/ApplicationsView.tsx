import React, { useEffect, useState } from 'react';
import {
  Activity,
  Calculator,
  Code2,
  Compass,
  Cpu,
  Eye,
  FileEdit,
  FileText,
  Folder,
  HardDrive,
  KeyRound,
  Layers,
  Package,
  ScrollText,
  Search,
  Sliders,
  Terminal,
} from 'lucide-react';
import { MacApplication } from '../types/portadora';
import { filterApplications } from '../state/portadoraLogic';

interface ApplicationsViewProps {
  apps: MacApplication[];
  vmRunning: boolean;
  desktopShortcutsSynced: number;
  onToggleLaunchApp: (appId: string) => void;
  onSyncShortcuts: () => void;
  onRefreshApps: () => void;
  onInstallPackage: (pkgName: string) => Promise<{ ok: boolean; error?: string }> | { ok: boolean; error?: string };
}

const APP_ICONS: Record<
  string,
  { icon: React.ComponentType<{ className?: string }>; bg: string }
> = {
  folder: { icon: Folder, bg: '#1988ff' },
  compass: { icon: Compass, bg: '#0071ec' },
  terminal: { icon: Terminal, bg: '#3a3a3f' },
  sliders: { icon: Sliders, bg: '#6e6e73' },
  activity: { icon: Activity, bg: '#28cd41' },
  scroll: { icon: ScrollText, bg: '#5856d6' },
  harddrive: { icon: HardDrive, bg: '#8e8e93' },
  calculator: { icon: Calculator, bg: '#ff9500' },
  code: { icon: Code2, bg: '#0a84ff' },
  eye: { icon: Eye, bg: '#32ade6' },
  filetext: { icon: FileText, bg: '#f5b400' },
  edit: { icon: FileEdit, bg: '#636366' },
  key: { icon: KeyRound, bg: '#5e5ce6' },
  cpu: { icon: Cpu, bg: '#0090d9' },
  layers: { icon: Layers, bg: '#e84855' },
  package: { icon: Package, bg: '#0071ec' },
};

type FilterTab = 'all' | 'running' | 'system' | 'developer';

export const ApplicationsView: React.FC<ApplicationsViewProps> = ({
  apps,
  vmRunning,
  desktopShortcutsSynced,
  onToggleLaunchApp,
  onSyncShortcuts,
  onRefreshApps,
  onInstallPackage,
}) => {
  const [query, setQuery] = useState('');
  const [filter, setFilter] = useState<FilterTab>('all');
  const [installSheetOpen, setInstallSheetOpen] = useState(false);
  const [packageDraft, setPackageDraft] = useState('');
  const [installError, setInstallError] = useState<string | null>(null);

  useEffect(() => {
    if (!installSheetOpen) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setInstallSheetOpen(false);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [installSheetOpen]);

  const filteredApps = filterApplications(apps, query, filter);
  const runningCount = apps.filter((a) => a.isRunning).length;

  const handleInstallSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const res = await onInstallPackage(packageDraft);
    if (!res.ok) {
      setInstallError(res.error || 'Paket kurulamadı.');
      return;
    }
    setPackageDraft('');
    setInstallError(null);
    setInstallSheetOpen(false);
  };

  return (
    <div className="space-y-3.5">
      {/* Top Action Strip: Summary on Leading Side, macOS Push Buttons on Trailing Side */}
      <div className="flex flex-col justify-between gap-2.5 px-0.5 sm:flex-row sm:items-center">
        <div className="text-[12px] whitespace-nowrap" style={{ color: 'var(--label-2)' }}>
          <span
            className="font-mono-tabular font-semibold"
            style={{ color: 'var(--label)' }}
          >
            {apps.length}
          </span>{' '}
          uygulama · <span className="font-mono-tabular">{runningCount}</span> açık ·{' '}
          <span className="font-mono-tabular">{desktopShortcutsSynced}</span>{' '}
          .desktop kısayolu
        </div>

        <div className="flex flex-wrap items-center gap-1.5 sm:flex-nowrap">
          <button
            type="button"
            onClick={onSyncShortcuts}
            className="macos-push-btn"
          >
            Kısayolları Eşitle
          </button>
          <button
            type="button"
            onClick={onRefreshApps}
            aria-label="Uygulama listesini yenile"
            className="macos-push-btn"
          >
            Yenile
          </button>
          {/* Trailing ellipsis '…' per Apple HIG buttons.md because it opens a sheet */}
          <button
            type="button"
            onClick={() => {
              setInstallError(null);
              setInstallSheetOpen(true);
            }}
            className="macos-push-btn-primary"
          >
            .dmg / .pkg Kur…
          </button>
        </div>
      </div>

      {/* macOS Search Field + NSSegmentedControl */}
      <div className="flex flex-col justify-between gap-2.5 sm:flex-row sm:items-center">
        <div className="relative flex-1 sm:max-w-[240px]">
          <Search
            className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2"
            style={{ color: 'var(--label-2)' }}
            aria-hidden="true"
          />
          <input
            type="search"
            aria-label="Uygulama veya Bundle ID ara"
            placeholder="Uygulama ara"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            className="macos-text-field w-full pl-7"
          />
        </div>

        {/* Authentic macOS NSSegmentedControl (6px outer track, 5px raised thumb) */}
        <div
          role="group"
          aria-label="Uygulama kategorisi filtresi"
          className="inline-flex items-center gap-0.5 rounded-[6px] p-[2px] self-start sm:self-auto"
          style={{ backgroundColor: 'var(--segment-track)' }}
        >
          {(
            [
              { id: 'all', label: 'Tümü' },
              { id: 'running', label: 'Açık' },
              { id: 'system', label: 'Sistem' },
              { id: 'developer', label: 'Geliştirici' },
            ] as const
          ).map((tab) => {
            const active = filter === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                onClick={() => setFilter(tab.id)}
                aria-pressed={active}
                className="min-h-[23px] rounded-[5px] px-2.5 py-0.5 text-[12px] font-medium whitespace-nowrap shrink-0 transition-all duration-100"
                style={{
                  backgroundColor: active ? 'var(--segment-thumb)' : 'transparent',
                  boxShadow: active ? 'var(--segment-thumb-shadow)' : 'none',
                  color: 'var(--label)',
                }}
              >
                {tab.label}
              </button>
            );
          })}
        </div>
      </div>

      {/* Grouped macOS Application Rows */}
      <div className="macos-group-box overflow-hidden">
        {filteredApps.length === 0 ? (
          <div className="px-6 py-10 text-center">
            <p className="text-[13px] font-medium" style={{ color: 'var(--label)' }}>
              Eşleşen macOS uygulaması bulunamadı
            </p>
            <p className="mt-1 text-[11.5px]" style={{ color: 'var(--label-2)' }}>
              Aramayı sıfırlayın veya yeni bir .dmg / .pkg paketi kurun.
            </p>
            {(query || filter !== 'all') && (
              <button
                type="button"
                onClick={() => {
                  setQuery('');
                  setFilter('all');
                }}
                className="macos-push-btn mt-3"
              >
                Filtreyi Sıfırla
              </button>
            )}
          </div>
        ) : (
          filteredApps.map((app) => {
            const iconSpec = APP_ICONS[app.iconKey] || APP_ICONS.package;
            const Icon = iconSpec.icon;
            return (
              <div
                key={app.id}
                className="macos-form-row flex items-center justify-between gap-3 px-3.5 py-2 transition-colors hover:bg-[var(--group-row-hover)]"
              >
                <div className="flex min-w-0 items-center gap-3">
                  {/* macOS 30x30 Rounded-Square App Icon Tile */}
                  <div
                    className="flex h-[30px] w-[30px] shrink-0 items-center justify-center rounded-[7px] text-white"
                    style={{
                      backgroundColor: iconSpec.bg,
                      boxShadow: 'inset 0 0.5px 0 rgba(255,255,255,0.28)',
                    }}
                    aria-hidden="true"
                  >
                    <Icon className="h-4 w-4" />
                  </div>
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span
                        className="truncate text-[13px] font-medium"
                        style={{ color: 'var(--label)' }}
                      >
                        {app.name}
                      </span>
                      {app.isRunning && (
                        <span
                          className="text-[11px] font-medium whitespace-nowrap"
                          style={{ color: 'var(--sys-green)' }}
                        >
                          · Açık
                        </span>
                      )}
                    </div>
                    <div
                      className="font-mono-tabular truncate text-[11.5px]"
                      style={{ color: 'var(--label-2)' }}
                    >
                      {app.bundleId} · {app.version}
                    </div>
                  </div>
                </div>

                <button
                  type="button"
                  disabled={!vmRunning}
                  onClick={() => onToggleLaunchApp(app.id)}
                  aria-label={`${app.name} uygulamasını ${
                    app.isRunning ? 'kapat' : 'başlat'
                  }`}
                  className="macos-push-btn"
                >
                  {app.isRunning ? 'Kapat' : 'Başlat'}
                </button>
              </div>
            );
          })
        )}
      </div>

      {/* Authentic macOS Sheet for .dmg / .pkg / .zip Package Installation */}
      {installSheetOpen && (
        <div
          className="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4"
          role="dialog"
          aria-modal="true"
          aria-labelledby="install-pkg-title"
          onClick={() => setInstallSheetOpen(false)}
        >
          <div
            className="macos-group-box w-full max-w-[400px] p-5 shadow-2xl"
            onClick={(e) => e.stopPropagation()}
          >
            <h2
              id="install-pkg-title"
              className="text-[14px] font-bold tracking-tight"
              style={{ color: 'var(--label)' }}
            >
              macOS Paketi Kur
            </h2>
            <p className="mt-1 text-[12px]" style={{ color: 'var(--label-2)' }}>
              Seçilen .dmg, .pkg veya .zip arşivi `/Applications` dizinine kurulur ve Wayland başlatıcısına eklenir.
            </p>

            <form onSubmit={handleInstallSubmit} className="mt-4 space-y-3">
              <div>
                <label
                  htmlFor="pkg-filename-input"
                  className="mb-1 block text-[12px] font-medium"
                  style={{ color: 'var(--label)' }}
                >
                  Paket Dosyası
                </label>
                <div className="flex gap-2">
                  <input
                    id="pkg-filename-input"
                    type="text"
                    placeholder="Örn: Blender.dmg veya iTerm2.zip"
                    value={packageDraft}
                    onChange={(e) => {
                      setPackageDraft(e.target.value);
                      if (installError) setInstallError(null);
                    }}
                    className="macos-text-field font-mono-tabular flex-1"
                  />
                  <button
                    type="button"
                    onClick={async () => {
                      try {
                        const { runBsmAction } = await import('../api/bsmClient');
                        const res = await runBsmAction('pick_file', {
                          title: 'macOS Paketi Seç (.dmg / .pkg / .zip)',
                        });
                        if (res.ok && res.path) {
                          setPackageDraft(res.path);
                          setInstallError(null);
                        }
                      } catch {
                        // Headless mode: user types path directly
                      }
                    }}
                    className="macos-push-btn"
                  >
                    Gözat…
                  </button>
                </div>
                {installError && (
                  <p
                    className="mt-1.5 text-[11.5px]"
                    role="alert"
                    style={{ color: 'var(--sys-red)' }}
                  >
                    {installError}
                  </p>
                )}
              </div>

              <div className="flex flex-wrap gap-1.5">
                {['Blender.dmg', 'Raycast.dmg', 'Cyberduck.zip'].map(
                  (preset) => (
                    <button
                      key={preset}
                      type="button"
                      onClick={() => {
                        setPackageDraft(preset);
                        setInstallError(null);
                      }}
                      className="macos-push-btn font-mono-tabular !min-h-[24px] !px-2 !text-[11px]"
                    >
                      {preset}
                    </button>
                  )
                )}
              </div>

              {/* macOS Sheet Footer: Cancel on left of Primary Default Action at bottom-right */}
              <div
                className="flex justify-end gap-2 border-t pt-3.5"
                style={{ borderColor: 'var(--separator)' }}
              >
                <button
                  type="button"
                  onClick={() => setInstallSheetOpen(false)}
                  className="macos-push-btn"
                >
                  Vazgeç
                </button>
                <button type="submit" className="macos-push-btn-primary">
                  Paketi Kur
                </button>
              </div>
            </form>
          </div>
        </div>
      )}
    </div>
  );
};
