import React, { useState } from 'react';
import {
  AlertTriangle,
  CheckCircle2,
  Compass,
  ExternalLink,
  KeyRound,
  Loader2,
  Play,
  RefreshCw,
  RotateCcw,
  Shield,
  Terminal,
  Trash2,
  X,
} from 'lucide-react';
import type { InstalledCilPackage, SystemDoctorReport } from '../types/portadora.ts';
import { SmartAppIcon } from './SmartMedia.tsx';

interface InstalledPackagesViewProps {
  installed: InstalledCilPackage[];
  cilDirectory: string;
  loading: boolean;
  busyPkg: string | null;
  statusBanner: { kind: 'ok' | 'err'; text: string } | null;
  onDismissBanner: () => void;
  onRefresh: () => void;
  onGoDiscover: () => void;
  onRunPackage: (pkgName: string) => void;
  onRollbackPackage: (pkgName: string) => void;
  onUninstall: (pkgName: string, purgeData: boolean) => void;
  onInspectInstalled: (pkgName: string) => void;
  onShowPermissions: (pkgName: string) => Promise<Record<string, unknown> | null>;
}

export const InstalledPackagesView: React.FC<InstalledPackagesViewProps> = ({
  installed,
  cilDirectory,
  loading,
  busyPkg,
  statusBanner,
  onDismissBanner,
  onRefresh,
  onGoDiscover,
  onRunPackage,
  onRollbackPackage,
  onUninstall,
  onInspectInstalled,
  onShowPermissions,
}) => {
  const [purgeData, setPurgeData] = useState(false);
  const [permModal, setPermModal] = useState<{ pkg: string; manifest: Record<string, unknown> } | null>(null);

  const totalMiB = installed.reduce((acc, item) => acc + item.sizeMiB, 0);

  const openPerms = async (pkgName: string) => {
    const manifest = await onShowPermissions(pkgName);
    if (manifest) {
      setPermModal({ pkg: pkgName, manifest });
    }
  };

  return (
    <div className="space-y-6 animate-view-enter">
      <div className="flex flex-wrap items-end justify-between gap-4 pb-4 border-b border-[#E2DFD7] dark:border-[#262629]">
        <div>
          <h1 className="text-2xl font-bold tracking-tight text-[#1D1D1F] dark:text-[#F2F2F5]">
            {cilDirectory} Altında Kurulu İzole Paketler
          </h1>
          <p className="text-xs text-[#6E6D68] dark:text-[#8E8E93] mt-1">
            Ana Fedora 45 kök dizinine dokunmadan izole kullanıcı katmanında tutulan AUR paketleri ·{' '}
            <span className="font-mono tabular-nums">
              {installed.length} paket ({totalMiB} MiB)
            </span>
          </p>
        </div>

        <div className="flex items-center gap-2.5">
          <label className="inline-flex items-center gap-1.5 text-xs text-[#5C5B57] dark:text-[#AEAEB2] select-none cursor-pointer">
            <input
              type="checkbox"
              checked={purgeData}
              onChange={(e) => setPurgeData(e.target.checked)}
              className="w-3.5 h-3.5 accent-[#FF6961]"
            />
            <span>Kaldırırken kullanıcı verisini sil</span>
          </label>
          <button
            type="button"
            onClick={onRefresh}
            disabled={loading}
            className="px-3.5 py-2 rounded-lg text-xs font-semibold bg-[#E5E2DA] dark:bg-[#242427] text-[#3A3935] dark:text-[#D1D1D6] border border-[#D4D0C7] dark:border-[#323236] hover:bg-[#DBD7CD] dark:hover:bg-[#2E2E32] transition-colors inline-flex items-center gap-1.5"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
            <span>Yenile</span>
          </button>
          <button
            type="button"
            onClick={onGoDiscover}
            className="px-4 py-2 rounded-full text-xs font-semibold bg-[#E3E0D8] dark:bg-[#162334] text-[#0066CC] dark:text-[#2997FF] hover:bg-[#D6D2C8] dark:hover:bg-[#1D2F47] transition-colors inline-flex items-center gap-2 whitespace-nowrap"
          >
            <Compass className="w-3.5 h-3.5" />
            <span>Yeni Paket Keşfet</span>
          </button>
        </div>
      </div>

      {statusBanner && (
        <div
          className={`p-4 rounded-xl border text-xs flex items-center justify-between gap-4 ${
            statusBanner.kind === 'ok'
              ? 'bg-emerald-500/10 border-emerald-500/20 text-emerald-800 dark:text-[#5DD39E]'
              : 'bg-red-500/10 border-red-500/25 text-red-700 dark:text-[#FF6961]'
          }`}
        >
          <div className="font-mono whitespace-pre-wrap break-words">{statusBanner.text}</div>
          <button
            type="button"
            onClick={onDismissBanner}
            className="text-xs font-semibold underline shrink-0"
          >
            Gizle
          </button>
        </div>
      )}

      {installed.length === 0 ? (
        <div className="rounded-2xl border border-[#E2DFD7] dark:border-[#2A2A2E] bg-[#FAF8F4] dark:bg-[#1C1C1E] p-12 text-center space-y-4">
          <img
            src="/assets/portadora-logo.png"
            alt="Portadora Paket Logosu"
            className="w-16 h-16 object-contain mx-auto opacity-95"
          />
          <div className="space-y-1 max-w-md mx-auto">
            <h2 className="text-base font-semibold text-[#1D1D1F] dark:text-[#F2F2F5]">
              Henüz Portadora üzerinden kurulu paket yok
            </h2>
            <p className="text-xs text-[#6E6D68] dark:text-[#8E8E93] leading-relaxed">
              Mağaza vitrininden herhangi bir AUR paketini seçip deterministik güvenlik denetimini
              onaylayarak <span className="font-mono">{cilDirectory}</span> dizinine izole kurabilirsiniz.
            </p>
          </div>
          <button
            type="button"
            onClick={onGoDiscover}
            className="px-5 py-2.5 rounded-full text-xs font-semibold bg-[#E3E0D8] dark:bg-[#162334] text-[#0066CC] dark:text-[#2997FF] hover:bg-[#D6D2C8] dark:hover:bg-[#1D2F47] transition-colors"
          >
            AUR Mağazasını Keşfet
          </button>
        </div>
      ) : (
        <div className="divide-y divide-[#ECE9E1] dark:divide-[#262629] rounded-2xl border border-[#E2DFD7] dark:border-[#2A2A2E] bg-[#FAF8F4] dark:bg-[#1C1C1E] overflow-hidden">
          {installed.map((item) => {
            const isBusy = busyPkg === item.name;
            return (
              <div
                key={item.name}
                className="p-4 sm:p-5 flex flex-col sm:flex-row sm:items-center justify-between gap-4 hover:bg-[#F2EFE8] dark:hover:bg-[#232326] transition-colors"
              >
                <div className="flex items-center gap-4 min-w-0">
                  <SmartAppIcon
                    pkg={{
                      name: item.name,
                      displayName: item.displayName,
                      iconHighResUrl: item.iconHighResUrl,
                      iconFallbackUrl: item.iconFallbackUrl,
                      accentHex: item.accentHex,
                      category: 'productivity',
                    }}
                    size="md"
                  />
                  <div className="min-w-0 space-y-1">
                    <button
                      type="button"
                      onClick={() => onInspectInstalled(item.name)}
                      className="text-sm font-bold text-[#1D1D1F] dark:text-[#F2F2F5] hover:text-[#0066CC] dark:hover:text-[#409CFF] transition-colors text-left truncate block"
                    >
                      {item.displayName}
                    </button>
                    <div className="flex flex-wrap items-center gap-2 text-xs text-[#6E6D68] dark:text-[#8E8E93]">
                      <span className="font-mono">{item.version}</span>
                      <span aria-hidden="true">·</span>
                      <span className="font-mono">{item.strategy}</span>
                      <span aria-hidden="true">·</span>
                      <span className="font-mono">{item.profile}</span>
                      <span aria-hidden="true">·</span>
                      <span className="font-mono tabular-nums">{item.sizeMiB} MiB</span>
                      <span aria-hidden="true">·</span>
                      <span className="font-mono tabular-nums">Skor {item.portabilityScore}/100</span>
                    </div>
                    <div className="text-[11px] font-mono text-[#8C8A84] dark:text-[#6E6E73] truncate">
                      {item.cilPath} · İzinler: {item.sandboxPermissions.join(', ')}
                    </div>
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-2 shrink-0">
                  <button
                    type="button"
                    disabled={isBusy}
                    onClick={() => onRunPackage(item.name)}
                    className="px-3.5 py-2 rounded-lg text-xs font-semibold bg-[#E3E0D8] dark:bg-[#162334] text-[#0066CC] dark:text-[#2997FF] hover:bg-[#D6D2C8] dark:hover:bg-[#1D2F47] transition-colors inline-flex items-center gap-1.5 whitespace-nowrap disabled:opacity-50"
                  >
                    {isBusy ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Play className="w-3.5 h-3.5" />}
                    <span>Çalıştır</span>
                  </button>
                  <button
                    type="button"
                    disabled={isBusy}
                    onClick={() => openPerms(item.name)}
                    className="px-3 py-2 rounded-lg text-xs font-semibold bg-[#EAE7DF] dark:bg-[#252528] text-[#3A3935] dark:text-[#D1D1D6] hover:bg-[#DFDCD3] dark:hover:bg-[#2F2F33] transition-colors inline-flex items-center gap-1.5 whitespace-nowrap disabled:opacity-50"
                  >
                    <KeyRound className="w-3.5 h-3.5" />
                    <span>İzinler</span>
                  </button>
                  {item.previousVersion && (
                    <button
                      type="button"
                      disabled={isBusy}
                      onClick={() => onRollbackPackage(item.name)}
                      className="px-3 py-2 rounded-lg text-xs font-semibold bg-amber-500/12 text-amber-800 dark:text-[#FFD60A] hover:bg-amber-500/20 transition-colors inline-flex items-center gap-1.5 whitespace-nowrap disabled:opacity-50"
                    >
                      <RotateCcw className="w-3.5 h-3.5" />
                      <span>Geri Al ({item.previousVersion})</span>
                    </button>
                  )}
                  <button
                    type="button"
                    disabled={isBusy}
                    onClick={() => onInspectInstalled(item.name)}
                    className="px-3 py-2 rounded-lg text-xs font-semibold bg-[#EAE7DF] dark:bg-[#252528] text-[#3A3935] dark:text-[#D1D1D6] hover:bg-[#DFDCD3] dark:hover:bg-[#2F2F33] transition-colors whitespace-nowrap disabled:opacity-50"
                  >
                    Denetim
                  </button>
                  <button
                    type="button"
                    disabled={isBusy}
                    onClick={() => onUninstall(item.name, purgeData)}
                    aria-label={`${item.displayName} paketini kaldır`}
                    className="p-2 rounded-lg text-[#8E8E93] hover:text-[#FF6961] hover:bg-[#FF6961]/10 transition-colors disabled:opacity-50"
                  >
                    <Trash2 className="w-4 h-4" />
                  </button>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {permModal && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label={`${permModal.pkg} izin manifesti`}
          className="fixed inset-0 z-50 bg-black/80 backdrop-blur-xs flex items-center justify-center p-4"
        >
          <div className="w-full max-w-xl rounded-2xl bg-[#1C1C1E] border border-[#2E2E32] overflow-hidden flex flex-col max-h-[80vh]">
            <div className="px-5 py-3.5 border-b border-[#2E2E32] flex items-center justify-between">
              <div className="text-sm font-semibold text-[#F2F2F5] flex items-center gap-2">
                <KeyRound className="w-4 h-4 text-[#409CFF]" />
                <span>{permModal.pkg} · permissions.toml</span>
              </div>
              <button
                type="button"
                onClick={() => setPermModal(null)}
                aria-label="İzin penceresini kapat"
                className="p-1.5 rounded-lg text-[#8E8E93] hover:text-white hover:bg-white/10"
              >
                <X className="w-4 h-4" />
              </button>
            </div>
            <pre className="p-5 text-xs font-mono text-[#D1D1D6] overflow-auto leading-relaxed">
              {JSON.stringify(permModal.manifest, null, 2)}
            </pre>
          </div>
        </div>
      )}
    </div>
  );
};

interface SystemDoctorViewProps {
  report: SystemDoctorReport | null;
  loading: boolean;
  error: string | null;
  onRefresh: () => void;
}

export const SystemDoctorView: React.FC<SystemDoctorViewProps> = ({
  report,
  loading,
  error,
  onRefresh,
}) => {
  return (
    <div className="space-y-6 animate-view-enter">
      <div className="flex flex-wrap items-end justify-between gap-4 pb-4 border-b border-[#E2DFD7] dark:border-[#262629]">
        <div>
          <h1 className="text-2xl font-bold tracking-tight text-[#1D1D1F] dark:text-[#F2F2F5]">
            Portadora Sistem Doktoru (bwrap / podman / subuid / RAM)
          </h1>
          {report && (
            <p className="text-xs font-mono text-[#6E6D68] dark:text-[#8E8E93] mt-1">
              Dizin: {report.cilDirectory} · Live ISO: {String(report.liveIso)} · RAM:{' '}
              {report.availableRamMiB} MiB
              {report.podmanStorageBackend ? ` · Podman: ${report.podmanStorageBackend}` : ''}
            </p>
          )}
        </div>

        <button
          type="button"
          onClick={onRefresh}
          disabled={loading}
          className="px-4 py-2 rounded-lg text-xs font-semibold bg-[#E5E2DA] dark:bg-[#242427] text-[#3A3935] dark:text-[#D1D1D6] border border-[#D4D0C7] dark:border-[#323236] hover:bg-[#DBD7CD] dark:hover:bg-[#2E2E32] transition-colors inline-flex items-center gap-2 whitespace-nowrap"
        >
          <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          <span>Yeniden Denetle</span>
        </button>
      </div>

      {error && (
        <div className="p-4 rounded-xl bg-red-500/10 border border-red-500/25 text-xs text-red-700 dark:text-[#FF6961] flex items-center justify-between gap-4">
          <span className="font-mono break-words">{error}</span>
          <button
            type="button"
            onClick={onRefresh}
            className="px-3 py-1 rounded-lg font-semibold bg-red-500/15 hover:bg-red-500/25 shrink-0"
          >
            Tekrar Dene
          </button>
        </div>
      )}

      {!report && loading ? (
        <div className="space-y-2.5">
          {[1, 2, 3, 4, 5, 6].map((i) => (
            <div
              key={i}
              className="h-14 rounded-xl bg-[#E5E2DA] dark:bg-[#1E1E21] animate-pulse"
            />
          ))}
        </div>
      ) : !report ? (
        <div className="rounded-2xl border border-[#E2DFD7] dark:border-[#2A2A2E] bg-[#FAF8F4] dark:bg-[#1C1C1E] p-8 text-center text-xs text-[#6E6D68] dark:text-[#8E8E93]">
          Sistem doktoru verisi henüz alınamadı. Yeniden Denetle düğmesine basın.
        </div>
      ) : (
        <div className="rounded-2xl overflow-hidden border border-[#E2DFD7] dark:border-[#2A2A2E] bg-[#FAF8F4] dark:bg-[#1C1C1E] divide-y divide-[#ECE9E1] dark:divide-[#262629]">
          {report.checks.map((chk) => {
            const isOk = chk.status === 'OK';
            return (
              <div
                key={chk.id}
                className="px-5 py-3.5 grid grid-cols-1 md:grid-cols-12 items-center gap-3 hover:bg-[#F2EFE8] dark:hover:bg-[#232326] transition-colors"
              >
                <div className="md:col-span-4 flex items-center gap-3 min-w-0">
                  {isOk ? (
                    <CheckCircle2 className="w-4 h-4 text-emerald-700 dark:text-[#5DD39E] shrink-0" />
                  ) : (
                    <AlertTriangle className="w-4 h-4 text-amber-700 dark:text-[#FFD60A] shrink-0" />
                  )}
                  <span
                    className={`text-xs font-mono font-semibold shrink-0 ${
                      isOk
                        ? 'text-emerald-700 dark:text-[#5DD39E]'
                        : 'text-amber-700 dark:text-[#FFD60A]'
                    }`}
                  >
                    {chk.status}
                  </span>
                  <span className="text-sm font-mono font-semibold text-[#1D1D1F] dark:text-[#F2F2F5] truncate">
                    {chk.component}
                  </span>
                </div>
                <div className="md:col-span-8 text-xs font-mono text-[#4A4944] dark:text-[#D1D1D6] break-words">
                  {chk.detail}
                </div>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
};

interface MacosBsmBridgeViewProps {
  onLaunchBsm: () => void;
  launching: boolean;
  launchNotice: { kind: 'ok' | 'err'; text: string } | null;
}

export const MacosBsmBridgeView: React.FC<MacosBsmBridgeViewProps> = ({
  onLaunchBsm,
  launching,
  launchNotice,
}) => {
  const [selectedPreset, setSelectedPreset] = useState<'gui-wayland' | 'cli-airgap' | 'gpu-compute'>(
    'gui-wayland'
  );

  const presets = {
    'gui-wayland': {
      title: 'Masaüstü Uygulaması (Wayland / Darwin WindowServer)',
      linuxBwrap: `bwrap --unshare-all --share-net \\
  --clearenv --ro-bind /usr /usr \\
  --ro-bind /etc/resolv.conf /etc/resolv.conf \\
  --bind ~/.local/share/portadora/apps/app /app \\
  --ro-bind "$XDG_RUNTIME_DIR/wayland-0" /run/user/1000/wayland-0`,
      darwinSeatbelt: `(version 1)
(deny default)
(audit file-write* process-exec)
(allow file-read* (subpath "/opt/portadora/apps/app"))
(allow mach-lookup (global-name "com.apple.windowserver.active"))
(allow network-outbound (remote tcp "*:443"))`,
      bsmClasses: 'KVM + reims-vgpu (Vulkan) + PipeWire + Wayland/Niri (BSM Rootless)',
    },
    'cli-airgap': {
      title: 'Ağsız Katı CLI Aracı (Airgapped CLI / TUI)',
      linuxBwrap: `bwrap --unshare-all \\
  --clearenv --ro-bind /usr /usr \\
  --tmpfs /tmp \\
  --ro-bind ~/.local/share/portadora/apps/cli /app \\
  --die-with-parent`,
      darwinSeatbelt: `(version 1)
(deny default)
(deny network*)
(audit process-exec file-write*)
(allow file-read* process-exec (subpath "/opt/portadora/apps/cli"))`,
      bsmClasses: 'Sıfır ağ soketi erişimi · permissions.toml (cli-strict)',
    },
    'gpu-compute': {
      title: 'GPU / Vulkan / Metal Donanım Hızlandırma Profili',
      linuxBwrap: `bwrap --unshare-all \\
  --clearenv --ro-bind /usr /usr \\
  --dev-bind /dev/dri/renderD128 /dev/dri/renderD128 \\
  --bind ~/.local/share/portadora/apps/studio /app`,
      darwinSeatbelt: `(version 1)
(deny default)
(allow iokit-open (iokit-user-client-class "AGXDeviceUserClient"))
(allow file-read* process-exec (subpath "/opt/portadora/apps/studio"))`,
      bsmClasses: 'reims-vgpu Vulkan köprüsü · Btrfs CoW anlık görüntü korumalı',
    },
  };

  const active = presets[selectedPreset];

  return (
    <div className="space-y-6 animate-view-enter">
      <div className="flex flex-wrap items-end justify-between gap-4 pb-4 border-b border-[#E2DFD7] dark:border-[#262629]">
        <div>
          <h1 className="text-2xl font-bold tracking-tight text-[#1D1D1F] dark:text-[#F2F2F5]">
            Portadora macOS (BSM) Çapraz İzolasyon Köprüsü
          </h1>
          <p className="text-xs text-[#6E6D68] dark:text-[#8E8E93] mt-1">
            Blaze Subsystem for macOS (BSM) yöneticisini doğrudan açın veya Fedora 45 Bubblewrap
            politikalarının eşdeğerlerini inceleyin
          </p>
        </div>

        <button
          type="button"
          onClick={onLaunchBsm}
          disabled={launching}
          className="px-5 py-2.5 rounded-full text-xs font-semibold bg-[#0066CC] dark:bg-[#0A84FF] hover:bg-[#0055B3] dark:hover:bg-[#1E8FFF] text-white transition-colors inline-flex items-center gap-2 whitespace-nowrap disabled:opacity-50"
        >
          {launching ? (
            <Loader2 className="w-3.5 h-3.5 animate-spin" />
          ) : (
            <ExternalLink className="w-3.5 h-3.5" />
          )}
          <span>Portadora macOS (BSM) Yöneticisini Aç</span>
        </button>
      </div>

      {launchNotice && (
        <div
          className={`p-3.5 rounded-xl border text-xs font-mono ${
            launchNotice.kind === 'ok'
              ? 'bg-emerald-500/10 border-emerald-500/20 text-emerald-800 dark:text-[#5DD39E]'
              : 'bg-red-500/10 border-red-500/25 text-red-700 dark:text-[#FF6961]'
          }`}
        >
          {launchNotice.text}
        </div>
      )}

      <div className="inline-flex flex-wrap items-center gap-1 p-1 rounded-xl bg-[#E3E0D8] dark:bg-[#1E1E21] border border-[#D4D0C7] dark:border-[#2B2B2E]">
        {(
          [
            { id: 'gui-wayland', label: 'Masaüstü Pencereleme' },
            { id: 'cli-airgap', label: 'Ağsız CLI / TUI' },
            { id: 'gpu-compute', label: 'GPU Hızlandırma' },
          ] as const
        ).map((tab) => (
          <button
            key={tab.id}
            type="button"
            onClick={() => setSelectedPreset(tab.id)}
            className={`px-3.5 py-1.5 rounded-lg text-xs font-semibold transition-colors whitespace-nowrap ${
              selectedPreset === tab.id
                ? 'bg-[#FAF8F4] dark:bg-[#323236] text-[#1D1D1F] dark:text-[#F2F2F5]'
                : 'text-[#5C5B57] dark:text-[#98989E] hover:text-[#1D1D1F] dark:hover:text-[#F2F2F5]'
            }`}
          >
            {tab.label}
          </button>
        ))}
      </div>

      <div className="grid grid-cols-1 lg:grid-cols-2 gap-6">
        <div className="rounded-2xl bg-[#FAF8F4] dark:bg-[#1C1C1E] border border-[#E2DFD7] dark:border-[#2A2A2E] p-5 space-y-3">
          <div className="flex items-center gap-2 text-sm font-bold text-[#1D1D1F] dark:text-[#F2F2F5]">
            <Terminal className="w-4 h-4 text-[#0066CC] dark:text-[#409CFF]" />
            <span>Fedora 45 Rootless CIL (bwrap)</span>
          </div>
          <pre className="p-4 rounded-xl bg-[#19191B] text-[#D1D1D6] font-mono text-xs overflow-x-auto leading-relaxed">
            {active.linuxBwrap}
          </pre>
        </div>

        <div className="rounded-2xl bg-[#FAF8F4] dark:bg-[#1C1C1E] border border-[#E2DFD7] dark:border-[#2A2A2E] p-5 space-y-3">
          <div className="flex items-center gap-2 text-sm font-bold text-[#1D1D1F] dark:text-[#F2F2F5]">
            <Shield className="w-4 h-4 text-emerald-700 dark:text-[#5DD39E]" />
            <span>macOS BSM &amp; Seatbelt Eşdeğeri</span>
          </div>
          <pre className="p-4 rounded-xl bg-[#19191B] text-[#66D49E] font-mono text-xs overflow-x-auto leading-relaxed">
            {active.darwinSeatbelt}
          </pre>
          <div className="text-xs text-[#6E6D68] dark:text-[#8E8E93] font-mono">
            BSM Katmanı: {active.bsmClasses}
          </div>
        </div>
      </div>
    </div>
  );
};
