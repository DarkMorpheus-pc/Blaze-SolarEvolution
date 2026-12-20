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
import { Locale, TranslationDictionary } from '../i18n/translations';
import { PortadoraState, VmResources } from '../types/portadora';
import {
  getMaxPerformanceResources,
  validateAdminPassword,
} from '../state/portadoraLogic';

interface GeneralSetupViewProps {
  state: PortadoraState;
  locale: Locale;
  t: TranslationDictionary;
  onVmAction: (action: 'start' | 'pause' | 'resume') => void;
  onRequestStopVm: () => void;
  onToggleDisplayMode: () => void;
  onRefreshRuntime: () => void;
  onInstallToolchain: () => void;
  onPrepareSourceScript: () => void;
  onSaveResources: (
    draft: VmResources
  ) => Promise<{ ok: boolean; error?: string }> | { ok: boolean; error?: string };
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
  locale,
  t,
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

  // Clear stale localized validation banners if the user switches language
  useEffect(() => {
    setResourceError(null);
    setPasswordError(null);
  }, [locale]);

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
    const validation = validateAdminPassword(passwordInput, locale);
    if (!validation.ok) {
      setPasswordError(validation.error || t.errors.passwordShort);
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

  const localizedToolchainNote = state.toolchain.scriptPrepared
    ? t.messages.scriptPreparedNote
    : state.toolchain.lastActionNote.includes('yeniden') ||
      state.toolchain.lastActionNote.includes('re-verified')
    ? t.messages.toolchainVerifiedNote
    : t.messages.toolchainInitialNote;

  const localizedStageLabel =
    state.setup.percent >= 100
      ? t.messages.stageComplete
      : state.setup.percent === 55
      ? t.messages.stageWaiting
      : t.messages.stageInstalling(state.setup.percent);

  const formattedPercent =
    locale === 'en' ? `${state.setup.percent}%` : `%${state.setup.percent}`;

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
            {t.general.runtimeHeading}
          </h2>
          <span className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
            {t.general.rootlessNote}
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
                      <span>{t.vmStatus.running}</span>
                    </span>
                  )}
                  {state.vmState === 'paused' && (
                    <span
                      className="inline-flex items-center gap-1 text-[12px] font-medium"
                      style={{ color: 'var(--sys-orange)' }}
                    >
                      <PauseCircle className="h-3.5 w-3.5" aria-hidden="true" />
                      <span>{t.vmStatus.paused}</span>
                    </span>
                  )}
                  {state.vmState === 'stopped' && (
                    <span
                      className="inline-flex items-center gap-1 text-[12px] font-medium"
                      style={{ color: 'var(--label-2)' }}
                    >
                      <PowerOff className="h-3.5 w-3.5" aria-hidden="true" />
                      <span>{t.vmStatus.stopped}</span>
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

            {/* Trailing macOS Push Buttons (Trailing ellipsis '…' on Stop… per buttons.md) */}
            <div className="flex flex-wrap items-center gap-2 shrink-0">
              {state.vmState === 'stopped' && (
                <button
                  type="button"
                  onClick={() => onVmAction('start')}
                  className="macos-push-btn-primary"
                >
                  {t.general.startBtn}
                </button>
              )}

              {state.vmState === 'paused' && (
                <button
                  type="button"
                  onClick={() => onVmAction('resume')}
                  className="macos-push-btn-primary"
                >
                  {t.general.resumeBtn}
                </button>
              )}

              {state.vmState === 'running' && (
                <button
                  type="button"
                  onClick={() => onVmAction('pause')}
                  className="macos-push-btn"
                >
                  {t.general.pauseBtn}
                </button>
              )}

              {state.vmState !== 'stopped' && (
                <button
                  type="button"
                  onClick={onRequestStopVm}
                  className="macos-push-btn-destructive"
                >
                  {t.general.stopBtnEllipsis}
                </button>
              )}
            </div>
          </div>

          {/* Window / Display Integration Row */}
          <div className="macos-form-row flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5">
            <div>
              <div className="text-[13px]" style={{ color: 'var(--label)' }}>
                {t.general.displaySessionTitle}
              </div>
              <div className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
                {state.displayMode === 'seamless'
                  ? t.general.displaySeamlessDesc
                  : t.general.displayFullDesc}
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
                  ? t.general.returnRootlessBtn
                  : t.general.fullMacModeBtn}
              </button>
              <button
                type="button"
                onClick={onRefreshRuntime}
                aria-label={t.general.refreshAria}
                className="macos-push-btn"
              >
                {t.general.refreshBtn}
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
            {t.general.toolchainHeading}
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
              <div
                className="flex items-center gap-1.5 text-[13px]"
                style={{ color: 'var(--label)' }}
              >
                <ShieldCheck
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: 'var(--sys-green)' }}
                  aria-hidden="true"
                />
                <span>{t.general.prebuiltTitle}</span>
              </div>
              <p className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
                {localizedToolchainNote}
              </p>
            </div>
            <button
              type="button"
              onClick={onInstallToolchain}
              className="macos-push-btn self-start sm:self-center"
            >
              {t.general.installToolchainBtn}
            </button>
          </div>

          <div className="macos-form-row flex flex-col justify-between gap-2.5 px-3.5 py-2.5 sm:flex-row sm:items-center">
            <div className="min-w-0">
              <div className="text-[13px]" style={{ color: 'var(--label)' }}>
                {t.general.patchedScriptTitle}
              </div>
              <p className="text-[11.5px]" style={{ color: 'var(--label-2)' }}>
                {state.toolchain.scriptPrepared
                  ? t.general.scriptReadyDesc
                  : t.general.scriptIdleDesc}
              </p>
            </div>
            <button
              type="button"
              onClick={onPrepareSourceScript}
              className="macos-push-btn self-start sm:self-center"
            >
              {t.general.prepareScriptBtn}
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
            {t.general.tahoeHeading}
          </h2>
        </div>

        <div className="macos-group-box overflow-hidden">
          {/* Determinate Progress & Setup Execution Row */}
          <div className="macos-form-row px-3.5 py-3">
            <div className="flex items-center justify-between gap-3 text-[12px]">
              <span style={{ color: 'var(--label)' }}>
                {localizedStageLabel}
              </span>
              <span
                className="font-mono-tabular font-medium"
                style={{ color: 'var(--label-2)' }}
              >
                {formattedPercent}
              </span>
            </div>
            <div
              className="mt-2 h-[5px] w-full overflow-hidden rounded-full"
              style={{ backgroundColor: 'var(--switch-off)' }}
              role="progressbar"
              aria-valuenow={state.setup.percent}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-label={t.general.progressAria}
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
                  ? t.general.mediaMountedText
                  : t.general.mediaEjectedText}
              </span>
              <div className="flex items-center gap-2">
                {state.setup.mediaMounted && (
                  <button
                    type="button"
                    onClick={onEjectInstallMedia}
                    className="macos-push-btn"
                  >
                    {t.general.ejectMediaBtn}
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
                  {t.general.startInstallBtn}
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
                {t.general.vcpuLabel}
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
                {t.general.ramLabel}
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
                {t.general.resolutionLabel}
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
                {t.general.gpuLabel}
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
                  ? t.general.dirtyResourcesNote
                  : t.general.cleanResourcesNote}
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleApplyMaxPerf}
                  className="macos-push-btn"
                >
                  {t.general.maxPerfBtn}
                </button>
                <button
                  type="submit"
                  className={
                    isDirtyResources ? 'macos-push-btn-primary' : 'macos-push-btn'
                  }
                >
                  {t.general.saveSettingsBtn}
                </button>
              </div>
            </div>
          </form>

          {/* Media & Storage Rows (Trailing ellipsis '…' on file/folder dialog openers) */}
          <div className="macos-form-row flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5">
            <div className="min-w-0">
              <div className="text-[13px]" style={{ color: 'var(--label)' }}>
                {t.general.installImgLabel}
              </div>
              <div
                className="font-mono-tabular truncate text-[11.5px]"
                style={{ color: 'var(--label-2)' }}
              >
                {state.setup.localImagePath || t.general.autoRecoveryImg}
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
                  // Fallback to inline path picker
                }
                setShowPathPicker(true);
              }}
              className="macos-push-btn"
            >
              {t.general.selectLocalImgBtn}
            </button>
          </div>

          <div className="macos-form-row flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5">
            <div className="min-w-0">
              <div className="text-[13px]" style={{ color: 'var(--label)' }}>
                {t.general.storageDirLabel}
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
              {t.general.storageDirBtn}
            </button>
          </div>

          {showPathPicker && (
            <div className="macos-form-row flex flex-wrap items-center gap-2 px-3.5 py-2.5">
              <label htmlFor="storage-dir-input" className="sr-only">
                {t.general.storageDirInputAria}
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
                {t.general.cancelBtn}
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
                {t.general.chooseBtn}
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
                {t.general.adminPasswordLabel}
              </label>

              <div className="flex flex-wrap items-center justify-end gap-2">
                <div className="relative flex items-center">
                  <input
                    id="macos-admin-password"
                    type={showPassword ? 'text' : 'password'}
                    autoComplete="new-password"
                    placeholder={t.general.adminPasswordPlaceholder}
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
                      showPassword
                        ? t.general.hidePasswordAria
                        : t.general.showPasswordAria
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
                  {t.general.updatePasswordBtn}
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
