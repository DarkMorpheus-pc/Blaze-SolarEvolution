import React, { useEffect, useState } from 'react';
import {
  CheckCircle2,
  ChevronsUpDown,
  Cpu,
  Eye,
  EyeOff,
  PauseCircle,
  PowerOff,
  ShieldCheck,
} from 'lucide-react';
import { PortadoraState, VmResources } from '../types/portadora';
import {
  getMaxPerformanceResources,
  validateAdminPassword,
} from '../state/portadoraLogic';

interface GeneralSetupViewProps {
  state: PortadoraState;
  onVmAction: (action: 'start' | 'pause' | 'resume') => void;
  onRequestStopVm: () => void;
  onToggleDisplayMode: () => void;
  onRefreshRuntime: () => void;
  onInstallToolchain: () => void;
  onPrepareSourceScript: () => void;
  onSaveResources: (draft: VmResources) => Promise<{ ok: boolean; error?: string }> | { ok: boolean; error?: string };
  onSelectLocalImg: (fileName: string) => void;
  onSelectStorageDir: (dirPath: string) => void;
  onStartMacInstall: () => void;
  onEjectInstallMedia: () => void;
  onUpdateAdminPassword: (password: string) => void;
}

/**
 * Authentic macOS NSPopUpButton wrapper (pop-up-buttons.md)
 * Displays the signature macOS dual up/down chevron control on the trailing side of a form row.
 */
const MacPopUpSelect: React.FC<{
  id: string;
  value: string;
  onChange: (val: string) => void;
  options: { value: string; label: string }[];
  mono?: boolean;
}> = ({ id, value, onChange, options, mono }) => (
  <div className="relative inline-flex items-center">
    <select
      id={id}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      className={`macos-push-btn appearance-none pr-7 pl-2.5 text-right ${
        mono ? 'font-mono-tabular' : ''
      }`}
    >
      {options.map((opt) => (
        <option key={opt.value} value={opt.value}>
          {opt.label}
        </option>
      ))}
    </select>
    <span
      aria-hidden="true"
      className="pointer-events-none absolute right-1.5 flex h-4 w-4 items-center justify-center rounded-[4px] text-white"
      style={{ background: 'var(--sys-blue-gradient)' }}
    >
      <ChevronsUpDown className="h-3 w-3" />
    </span>
  </div>
);

export const GeneralSetupView: React.FC<GeneralSetupViewProps> = ({
  state,
  onVmAction,
  onRequestStopVm,
  onToggleDisplayMode,
  onRefreshRuntime,
  onInstallToolchain,
  onPrepareSourceScript,
  onSaveResources,
  onSelectLocalImg,
  onSelectStorageDir,
  onStartMacInstall,
  onEjectInstallMedia,
  onUpdateAdminPassword,
}) => {
  const [draftResources, setDraftResources] = useState<VmResources>(
    state.resources
  );
  const [resourceError, setResourceError] = useState<string | null>(null);

  const [passwordInput, setPasswordInput] = useState('');
  const [showPassword, setShowPassword] = useState(false);
  const [passwordError, setPasswordError] = useState<string | null>(null);

  const [showPathPicker, setShowPathPicker] = useState(false);
  const [storageDraft, setStorageDraft] = useState(state.setup.storageDir);

  useEffect(() => {
    setDraftResources(state.resources);
  }, [state.resources]);

  useEffect(() => {
    setStorageDraft(state.setup.storageDir);
  }, [state.setup.storageDir]);

  const handleApplyMaxPerf = () => {
    const next = getMaxPerformanceResources(draftResources);
    setDraftResources(next);
    setResourceError(null);
  };

  const handleSaveResourcesSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const res = await onSaveResources(draftResources);
    if (!res.ok && res.error) {
      setResourceError(res.error);
    } else {
      setResourceError(null);
    }
  };

  const handlePasswordSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const validation = validateAdminPassword(passwordInput);
    if (!validation.ok) {
      setPasswordError(validation.error || 'Geçersiz parola.');
      return;
    }
    setPasswordError(null);
    onUpdateAdminPassword(passwordInput.trim());
    setPasswordInput('');
  };

  const isDirtyResources =
    draftResources.vcpu !== state.resources.vcpu ||
    draftResources.ramMib !== state.resources.ramMib ||
    draftResources.resolution !== state.resources.resolution ||
    draftResources.gpuBackend !== state.resources.gpuBackend;

  return (
    <div className="space-y-6">
      {/* 1. macOS Runtime Grouped Box (macOS System Settings Top Identity / Status Box) */}
      <section aria-labelledby="section-runtime">
        <div className="mb-1.5 flex items-baseline justify-between px-1">
          <h2
            id="section-runtime"
            className="text-[12px] font-semibold"
            style={{ color: 'var(--label)' }}
          >
            macOS Çalışma Zamanı
          </h2>
          <span className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
            Rootless · Apple İkili İçermez
          </span>
        </div>

        <div className="macos-group-box overflow-hidden">
          {/* Primary VM Status Row */}
          <div className="macos-form-row flex flex-col justify-between gap-3 px-3.5 py-3 sm:flex-row sm:items-center">
            <div className="flex min-w-0 items-center gap-3">
              <div
                className="flex h-9 w-9 shrink-0 items-center justify-center rounded-[8px] text-white"
                style={{
                  background: 'linear-gradient(155deg, #1d8eff 0%, #006ee6 100%)',
                  boxShadow: 'inset 0 0.5px 0 rgba(255,255,255,0.3)',
                }}
                aria-hidden="true"
              >
                <Cpu className="h-4 w-4" />
              </div>
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <span
                    className="text-[13.5px] font-semibold"
                    style={{ color: 'var(--label)' }}
                  >
                    {state.vmName}
                  </span>
                  <span aria-hidden="true" style={{ color: 'var(--label-3)' }}>
                    ·
                  </span>
                  {state.vmState === 'running' && (
                    <span
                      className="inline-flex items-center gap-1 text-[12px] font-medium"
                      style={{ color: 'var(--sys-green)' }}
                    >
                      <CheckCircle2 className="h-3.5 w-3.5" aria-hidden="true" />
                      <span>Çalışıyor</span>
                    </span>
                  )}
                  {state.vmState === 'paused' && (
                    <span
                      className="inline-flex items-center gap-1 text-[12px] font-medium"
                      style={{ color: 'var(--sys-orange)' }}
                    >
                      <PauseCircle className="h-3.5 w-3.5" aria-hidden="true" />
                      <span>Duraklatıldı</span>
                    </span>
                  )}
                  {state.vmState === 'stopped' && (
                    <span
                      className="inline-flex items-center gap-1 text-[12px] font-medium"
                      style={{ color: 'var(--label-2)' }}
                    >
                      <PowerOff className="h-3.5 w-3.5" aria-hidden="true" />
                      <span>Durduruldu</span>
                    </span>
                  )}
                </div>
                <p
                  className="font-mono-tabular mt-0.5 text-[11.5px] leading-snug"
                  style={{ color: 'var(--label-2)' }}
                >
                  {state.resources.gpuBackend.split(' ')[0]} ·{' '}
                  {state.resources.resolution} · {state.resources.vcpu} vCPU ·{' '}
                  {state.resources.ramMib} MiB RAM · SSH {state.sshPort} · VNC{' '}
                  {state.vncPort} · RSS {state.rssMib} MiB
                </p>
              </div>
            </div>

            {/* Trailing macOS Push Buttons (Trailing ellipsis '…' on Durdur… per buttons.md) */}
            <div className="flex flex-wrap items-center gap-2 shrink-0">
              {state.vmState === 'stopped' && (
                <button
                  type="button"
                  onClick={() => onVmAction('start')}
                  className="macos-push-btn-primary"
                >
                  Başlat
                </button>
              )}

              {state.vmState === 'paused' && (
                <button
                  type="button"
                  onClick={() => onVmAction('resume')}
                  className="macos-push-btn-primary"
                >
                  Devam
                </button>
              )}

              {state.vmState === 'running' && (
                <button
                  type="button"
                  onClick={() => onVmAction('pause')}
                  className="macos-push-btn"
                >
                  Duraklat
                </button>
              )}

              {state.vmState !== 'stopped' && (
                <button
                  type="button"
                  onClick={onRequestStopVm}
                  className="macos-push-btn-destructive"
                >
                  Durdur…
                </button>
              )}
            </div>
          </div>

          {/* Window / Display Integration Row */}
          <div className="macos-form-row flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5">
            <div>
              <div className="text-[13px]" style={{ color: 'var(--label)' }}>
                Görüntüleme Oturumu
              </div>
              <div className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
                {state.displayMode === 'seamless'
                  ? 'Wayland / Niri bütünleşik uygulama pencereleri'
                  : 'Tam masaüstü macOS oturumu'}
              </div>
            </div>

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={onToggleDisplayMode}
                disabled={state.vmState === 'stopped'}
                className="macos-push-btn"
              >
                {state.displayMode === 'full_macos'
                  ? 'Rootless Moda Dön'
                  : 'Tam macOS Modu'}
              </button>
              <button
                type="button"
                onClick={onRefreshRuntime}
                aria-label="Çalışma zamanı durumunu yenile"
                className="macos-push-btn"
              >
                Yenile
              </button>
            </div>
          </div>
        </div>
      </section>

      {/* 2. reims-vgpu & QEMU Toolchain Grouped Box */}
      <section aria-labelledby="section-toolchain">
        <div className="mb-1.5 flex items-baseline justify-between px-1">
          <h2
            id="section-toolchain"
            className="text-[12px] font-semibold"
            style={{ color: 'var(--label)' }}
          >
            reims-vgpu & QEMU Linux Araç Zinciri
          </h2>
          <span
            className="font-mono-tabular text-[11.5px]"
            style={{ color: 'var(--label-2)' }}
          >
            {state.toolchain.version}
          </span>
        </div>

        <div className="macos-group-box overflow-hidden">
          <div className="macos-form-row flex flex-col justify-between gap-2.5 px-3.5 py-2.5 sm:flex-row sm:items-center">
            <div className="min-w-0">
              <div className="flex items-center gap-1.5 text-[13px]" style={{ color: 'var(--label)' }}>
                <ShieldCheck
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: 'var(--sys-green)' }}
                  aria-hidden="true"
                />
                <span>Hazır İkili Araç Zinciri (SHA-256 Doğrulamalı)</span>
              </div>
              <p className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
                {state.toolchain.lastActionNote}
              </p>
            </div>
            <button
              type="button"
              onClick={onInstallToolchain}
              className="macos-push-btn self-start sm:self-center"
            >
              Hazır Toolchain Kur
            </button>
          </div>

          <div className="macos-form-row flex flex-col justify-between gap-2.5 px-3.5 py-2.5 sm:flex-row sm:items-center">
            <div className="min-w-0">
              <div className="text-[13px]" style={{ color: 'var(--label)' }}>
                Yamalı Kaynak Derleme Betiği
              </div>
              <p className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
                {state.toolchain.scriptPrepared
                  ? 'Betik hazır: ~/.local/share/bsm/build-toolchain.sh'
                  : 'QEMU + reims-vgpu yamalarını yerel çekirdek için kaynaktan derler'}
              </p>
            </div>
            <button
              type="button"
              onClick={onPrepareSourceScript}
              className="macos-push-btn self-start sm:self-center"
            >
              Derleme Betiği Hazırla
            </button>
          </div>
        </div>
      </section>

      {/* 3. macOS Tahoe Setup & Resource Form (Authentic Single-Column Stacked GroupedFormStyle) */}
      <section aria-labelledby="section-tahoe-resources">
        <div className="mb-1.5 flex items-baseline justify-between px-1">
          <h2
            id="section-tahoe-resources"
            className="text-[12px] font-semibold"
            style={{ color: 'var(--label)' }}
          >
            macOS Tahoe Kurulumu & Donanım Kaynakları
          </h2>
        </div>

        <div className="macos-group-box overflow-hidden">
          {/* Determinate Progress & Setup Execution Row */}
          <div className="macos-form-row px-3.5 py-3">
            <div className="flex items-center justify-between gap-3 text-[12px]">
              <span style={{ color: 'var(--label)' }}>
                {state.setup.stageLabel}
              </span>
              <span
                className="font-mono-tabular font-medium"
                style={{ color: 'var(--label-2)' }}
              >
                %{state.setup.percent}
              </span>
            </div>
            <div
              className="mt-2 h-[5px] w-full overflow-hidden rounded-full"
              style={{ backgroundColor: 'var(--switch-off)' }}
              role="progressbar"
              aria-valuenow={state.setup.percent}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-label="macOS Tahoe kurulum ilerlemesi"
            >
              <div
                className="h-full origin-left rounded-full transition-transform duration-200"
                style={{
                  backgroundColor: 'var(--sys-blue)',
                  transform: `scaleX(${state.setup.percent / 100})`,
                }}
              />
            </div>
            <div className="mt-2.5 flex flex-wrap items-center justify-between gap-2">
              <span className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
                {state.setup.mediaMounted
                  ? 'Kurulum diski bağlı (BaseSystem.dmg)'
                  : 'Kurulum medyası çıkarıldı'}
              </span>
              <div className="flex items-center gap-2">
                {state.setup.mediaMounted && (
                  <button
                    type="button"
                    onClick={onEjectInstallMedia}
                    className="macos-push-btn"
                  >
                    Kurulum İmajını Çıkar
                  </button>
                )}
                <button
                  type="button"
                  onClick={onStartMacInstall}
                  className={
                    state.vmState === 'running' && !isDirtyResources
                      ? 'macos-push-btn-primary'
                      : 'macos-push-btn'
                  }
                >
                  macOS Kurulumunu Başlat
                </button>
              </div>
            </div>
          </div>

          {/* Stacked Single-Column Form Rows: Label Leading, Control Trailing */}
          <form onSubmit={handleSaveResourcesSubmit} className="macos-form-row">
            <div className="macos-form-row flex min-h-[38px] items-center justify-between gap-4 px-3.5 py-2">
              <label
                htmlFor="vcpu-input"
                className="text-[13px]"
                style={{ color: 'var(--label)' }}
              >
                Sanal İşlemci (vCPU)
              </label>
              <input
                id="vcpu-input"
                type="number"
                min={2}
                max={64}
                step={2}
                value={draftResources.vcpu}
                onChange={(e) =>
                  setDraftResources((prev) => ({
                    ...prev,
                    vcpu: Number(e.target.value),
                  }))
                }
                className="macos-text-field font-mono-tabular w-24 text-right"
              />
            </div>

            <div className="macos-form-row flex min-h-[38px] items-center justify-between gap-4 px-3.5 py-2">
              <label
                htmlFor="ram-input"
                className="text-[13px]"
                style={{ color: 'var(--label)' }}
              >
                Bellek — RAM (MiB)
              </label>
              <input
                id="ram-input"
                type="number"
                min={4096}
                max={65536}
                step={1024}
                value={draftResources.ramMib}
                onChange={(e) =>
                  setDraftResources((prev) => ({
                    ...prev,
                    ramMib: Number(e.target.value),
                  }))
                }
                className="macos-text-field font-mono-tabular w-28 text-right"
              />
            </div>

            <div className="macos-form-row flex min-h-[38px] items-center justify-between gap-4 px-3.5 py-2">
              <label
                htmlFor="resolution-select"
                className="text-[13px]"
                style={{ color: 'var(--label)' }}
              >
                Ekran Çözünürlüğü
              </label>
              <MacPopUpSelect
                id="resolution-select"
                mono
                value={draftResources.resolution}
                onChange={(val) =>
                  setDraftResources((prev) => ({
                    ...prev,
                    resolution: val as VmResources['resolution'],
                  }))
                }
                options={[
                  { value: '1920x1080', label: '1920 × 1080' },
                  { value: '2560x1440', label: '2560 × 1440' },
                  { value: '2880x1800', label: '2880 × 1800 (Retina)' },
                  { value: '3840x2160', label: '3840 × 2160 (4K)' },
                ]}
              />
            </div>

            <div className="macos-form-row flex min-h-[38px] items-center justify-between gap-4 px-3.5 py-2">
              <label
                htmlFor="gpu-select"
                className="text-[13px]"
                style={{ color: 'var(--label)' }}
              >
                GPU Hızlandırma
              </label>
              <MacPopUpSelect
                id="gpu-select"
                value={draftResources.gpuBackend}
                onChange={(val) =>
                  setDraftResources((prev) => ({
                    ...prev,
                    gpuBackend: val as VmResources['gpuBackend'],
                  }))
                }
                options={[
                  {
                    value: 'reims-vgpu (Vulkan)',
                    label: 'reims-vgpu (Vulkan)',
                  },
                  { value: 'virtio-gpu (2D)', label: 'virtio-gpu (2D)' },
                ]}
              />
            </div>

            {/* Preset & Save Action Row */}
            <div className="macos-form-row flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5">
              <span
                className="text-[11.5px]"
                style={{
                  color: resourceError ? 'var(--sys-red)' : 'var(--label-2)',
                }}
              >
                {resourceError
                  ? resourceError
                  : isDirtyResources
                  ? 'Kaydedilmemiş donanım değişiklikleri var.'
                  : 'Donanım kaynakları güncel.'}
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleApplyMaxPerf}
                  className="macos-push-btn"
                >
                  Maksimum Performans
                </button>
                <button
                  type="submit"
                  className={
                    isDirtyResources ? 'macos-push-btn-primary' : 'macos-push-btn'
                  }
                >
                  Ayarları Kaydet
                </button>
              </div>
            </div>
          </form>

          {/* Media & Storage Rows (Trailing ellipsis '…' on file/folder dialog openers) */}
          <div className="macos-form-row flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5">
            <div className="min-w-0">
              <div className="text-[13px]" style={{ color: 'var(--label)' }}>
                Kurulum İmajı (.img)
              </div>
              <div
                className="font-mono-tabular truncate text-[11.5px]"
                style={{ color: 'var(--label-2)' }}
              >
                {state.setup.localImagePath || 'Otomatik Apple Kurtarma İmajı'}
              </div>
            </div>

            <button
              type="button"
              onClick={async () => {
                try {
                  const { runBsmAction } = await import('../api/bsmClient');
                  const res = await runBsmAction('pick_file', {
                    title: 'macOS Kurulum İmajı Seç (.img / .dmg / .iso)',
                  });
                  if (res.ok && res.path) {
                    onSelectLocalImg(res.path);
                    return;
                  }
                } catch {
                  // Fallback to inline path picker below
                }
                setShowPathPicker(true);
              }}
              className="macos-push-btn"
            >
              Yerel .img Seç…
            </button>
          </div>

          <div className="macos-form-row flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5">
            <div className="min-w-0">
              <div className="text-[13px]" style={{ color: 'var(--label)' }}>
                Depolama Klasörü
              </div>
              <div
                className="font-mono-tabular truncate text-[11.5px]"
                style={{ color: 'var(--label-2)' }}
              >
                {state.setup.storageDir}
              </div>
            </div>

            <button
              type="button"
              onClick={async () => {
                try {
                  const { runBsmAction } = await import('../api/bsmClient');
                  const res = await runBsmAction('pick_dir', {
                    title: 'BSM Depolama Klasörü Seç',
                  });
                  if (res.ok && res.path) {
                    onSelectStorageDir(res.path);
                    return;
                  }
                } catch {
                  // Fallback to inline path editor
                }
                setShowPathPicker((v) => !v);
              }}
              className="macos-push-btn"
            >
              Depolama Klasörü…
            </button>
          </div>

          {showPathPicker && (
            <div className="macos-form-row flex flex-wrap items-center gap-2 px-3.5 py-2.5">
              <label htmlFor="storage-dir-input" className="sr-only">
                Depolama Klasörü Yolu
              </label>
              <input
                id="storage-dir-input"
                type="text"
                value={storageDraft}
                onChange={(e) => setStorageDraft(e.target.value)}
                className="macos-text-field font-mono-tabular min-w-[220px] flex-1 text-xs"
              />
              <button
                type="button"
                onClick={() => setShowPathPicker(false)}
                className="macos-push-btn"
              >
                Vazgeç
              </button>
              <button
                type="button"
                onClick={() => {
                  if (storageDraft.trim()) {
                    onSelectStorageDir(storageDraft.trim());
                    setShowPathPicker(false);
                  }
                }}
                className="macos-push-btn-primary"
              >
                Seç
              </button>
            </div>
          )}

          {/* Admin Password Row */}
          <form
            onSubmit={handlePasswordSubmit}
            className="macos-form-row px-3.5 py-2.5"
          >
            <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
              <label
                htmlFor="macos-admin-password"
                className="text-[13px] shrink-0"
                style={{ color: 'var(--label)' }}
              >
                macOS Yönetici Parolası
              </label>

              <div className="flex flex-wrap items-center justify-end gap-2">
                <div className="relative flex items-center">
                  <input
                    id="macos-admin-password"
                    type={showPassword ? 'text' : 'password'}
                    autoComplete="new-password"
                    placeholder="Yönetici parolası…"
                    value={passwordInput}
                    onChange={(e) => {
                      setPasswordInput(e.target.value);
                      if (passwordError) setPasswordError(null);
                    }}
                    className="macos-text-field w-48 pr-7"
                  />
                  <button
                    type="button"
                    onClick={() => setShowPassword((s) => !s)}
                    aria-label={
                      showPassword ? 'Parolayı gizle' : 'Parolayı göster'
                    }
                    className="absolute right-1.5 flex h-5 w-5 items-center justify-center rounded-sm"
                    style={{ color: 'var(--label-2)' }}
                  >
                    {showPassword ? (
                      <EyeOff className="h-3.5 w-3.5" aria-hidden="true" />
                    ) : (
                      <Eye className="h-3.5 w-3.5" aria-hidden="true" />
                    )}
                  </button>
                </div>

                <button type="submit" className="macos-push-btn">
                  Parolayı Güncelle
                </button>
              </div>
            </div>

            {passwordError && (
              <p
                className="mt-1.5 text-[11.5px]"
                role="alert"
                style={{ color: 'var(--sys-red)' }}
              >
                {passwordError}
              </p>
            )}
          </form>
        </div>
      </section>
    </div>
  );
};
