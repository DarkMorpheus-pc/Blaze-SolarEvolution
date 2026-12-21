import React, { useEffect, useState } from 'react';
import {
  AlertTriangle,
  ArrowLeft,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Copy,
  ExternalLink,
  FileCode2,
  Loader2,
  Maximize2,
  Package,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react';
import type {
  AurPackageItem,
  DeterministicAuditReport,
  IsolationProfile,
  IsolationStrategy,
  RpmVerificationInfo,
} from '../types/portadora.ts';
import { SmartAppIcon, SmartScreenshot } from './SmartMedia.tsx';

interface PackageDetailViewProps {
  pkg: AurPackageItem;
  audit: DeterministicAuditReport | null;
  auditLoading: boolean;
  auditError: string | null;
  isInstalled: boolean;
  busyAction: string | null;
  actionNotice: { kind: 'ok' | 'err'; text: string } | null;
  strategy: IsolationStrategy;
  profile: IsolationProfile;
  onBack: () => void;
  onReaudit: () => void;
  onInstall: (pkg: AurPackageItem, audit: DeterministicAuditReport, allowNeedsReview: boolean) => void;
  onUninstall: (pkgName: string) => void;
  onEmitSpec: (pkgName: string, allowUntrustedDraft: boolean) => Promise<{ spec: string; stage?: string } | null>;
  onBuildRpm: (pkgName: string, audit: DeterministicAuditReport, allowNeedsReview: boolean) => Promise<RpmVerificationInfo | null>;
}

export const PackageDetailView: React.FC<PackageDetailViewProps> = ({
  pkg,
  audit,
  auditLoading,
  auditError,
  isInstalled,
  busyAction,
  actionNotice,
  onBack,
  onReaudit,
  onInstall,
  onUninstall,
  onEmitSpec,
  onBuildRpm,
}) => {
  const [lightboxIndex, setLightboxIndex] = useState<number | null>(null);
  const [allowNeedsReview, setAllowNeedsReview] = useState<boolean>(false);
  const [specModal, setSpecModal] = useState<{ spec: string; stage?: string } | null>(null);
  const [specCopied, setSpecCopied] = useState<boolean>(false);
  const [rpmResult, setRpmResult] = useState<RpmVerificationInfo | null>(null);

  useEffect(() => {
    setAllowNeedsReview(false);
    setSpecModal(null);
    setRpmResult(null);
  }, [pkg.name, audit?.auditFingerprint]);

  const score = audit?.portabilityScore ?? pkg.portabilityPreviewScore;
  const isRejected = audit?.verdict === 'rejected';
  const isNeedsReview = audit?.verdict === 'needs_review';
  const maxShot = pkg.screenshots[0];
  const safeUpstreamUrl = /^https?:\/\//i.test(pkg.url || '') ? pkg.url : null;

  const verdictLabel = isRejected
    ? 'Engellendi (Güvenlik Vetosu)'
    : isNeedsReview
      ? 'İnceleme Gerekli (Onaylı)'
      : 'Taşınabilir (Rootless CIL)';

  const canBuildOrInstall =
    Boolean(audit) &&
    !auditLoading &&
    !busyAction &&
    !isRejected &&
    (!isNeedsReview || allowNeedsReview);

  const handleOpenSpec = async (allowUntrustedDraft = false) => {
    const res = await onEmitSpec(pkg.name, allowUntrustedDraft);
    if (res) {
      setSpecModal(res);
      setSpecCopied(false);
    }
  };

  const handleBuildRpmClick = async () => {
    if (!audit) return;
    const res = await onBuildRpm(pkg.name, audit, allowNeedsReview);
    if (res) {
      setRpmResult(res);
    }
  };

  const handleCopySpec = async () => {
    if (!specModal?.spec) return;
    try {
      await navigator.clipboard.writeText(specModal.spec);
      setSpecCopied(true);
      setTimeout(() => setSpecCopied(false), 1800);
    } catch {
      // Clipboard API unavailable in headless context
    }
  };

  return (
    <div className="space-y-8 animate-view-enter">
      {/* Top Breadcrumb & Asset Resolution Bar */}
      <div className="flex flex-wrap items-center justify-between gap-4 pb-4 border-b border-[#E2DFD7] dark:border-[#262629]">
        <button
          type="button"
          onClick={onBack}
          className="inline-flex items-center gap-2 text-sm font-medium text-[#0066CC] dark:text-[#2997FF] hover:underline"
        >
          <ArrowLeft className="w-4 h-4" />
          <span>Mağazaya Dön</span>
        </button>

        <div className="flex items-center gap-2 text-xs text-[#6E6D68] dark:text-[#8E8E93]">
          <span>İkon: {pkg.iconResolutionLabel || '256×256 Retina'}</span>
          <span aria-hidden="true">·</span>
          <span>
            Görsel:{' '}
            {maxShot ? `${maxShot.resolutionTier} (${pkg.screenshots.length} kare)` : 'CIL Önizleme'}
          </span>
          {safeUpstreamUrl && (
            <>
              <span aria-hidden="true">·</span>
              <a
                href={safeUpstreamUrl}
                target="_blank"
                rel="noreferrer"
                className="inline-flex items-center gap-1 text-[#0066CC] dark:text-[#2997FF] hover:underline"
              >
                <span>Upstream</span>
                <ExternalLink className="w-3 h-3" />
              </a>
            </>
          )}
        </div>
      </div>

      {/* Live Action / Audit Feedback Banner */}
      {auditError && (
        <div className="p-4 rounded-xl bg-red-500/10 border border-red-500/25 text-xs text-red-700 dark:text-[#FF6961] flex items-start gap-2.5">
          <ShieldAlert className="w-4 h-4 shrink-0 mt-0.5" />
          <div className="font-mono whitespace-pre-wrap break-all">{auditError}</div>
        </div>
      )}

      {actionNotice && (
        <div
          className={`p-4 rounded-xl text-xs flex items-start gap-2.5 border ${
            actionNotice.kind === 'ok'
              ? 'bg-emerald-500/10 border-emerald-500/25 text-emerald-800 dark:text-[#5DD39E]'
              : 'bg-red-500/10 border-red-500/25 text-red-700 dark:text-[#FF6961]'
          }`}
        >
          {actionNotice.kind === 'ok' ? (
            <CheckCircle2 className="w-4 h-4 shrink-0 mt-0.5" />
          ) : (
            <ShieldAlert className="w-4 h-4 shrink-0 mt-0.5" />
          )}
          <div className="font-mono whitespace-pre-wrap break-words">{actionNotice.text}</div>
        </div>
      )}

      {/* App Store Header Module */}
      <div className="flex flex-col md:flex-row md:items-center justify-between gap-6">
        <div className="flex items-start sm:items-center gap-5">
          <SmartAppIcon pkg={pkg} size="xl" />
          <div className="space-y-1.5">
            <h1 className="text-2xl sm:text-3xl font-bold tracking-tight text-[#1D1D1F] dark:text-[#F2F2F5]">
              {pkg.displayName}
            </h1>
            <p className="text-sm text-[#5C5B57] dark:text-[#AEAEB2] max-w-2xl leading-relaxed">
              {pkg.description}
            </p>
            <div className="flex flex-wrap items-center gap-2 text-xs text-[#6E6D68] dark:text-[#8E8E93]">
              <span className="font-mono">{pkg.name}</span>
              <span aria-hidden="true">·</span>
              <span>Geliştirici: {pkg.developerName || pkg.maintainer}</span>
              <span aria-hidden="true">·</span>
              <span>Bakımcı: {pkg.maintainer}</span>
            </div>
          </div>
        </div>

        {/* Contiguous Primary Actions */}
        <div className="flex flex-wrap items-center gap-2.5 shrink-0">
          <button
            type="button"
            onClick={onReaudit}
            disabled={auditLoading || Boolean(busyAction)}
            className="px-3.5 py-2.5 rounded-xl text-xs font-semibold bg-[#E5E2DA] dark:bg-[#242427] text-[#3A3935] dark:text-[#D1D1D6] border border-[#D4D0C7] dark:border-[#323236] hover:bg-[#DBD7CD] dark:hover:bg-[#2E2E32] transition-colors inline-flex items-center gap-2 whitespace-nowrap disabled:opacity-50"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${auditLoading ? 'animate-spin' : ''}`} />
            <span>Yeniden Denetle</span>
          </button>

          {isRejected ? (
            <button
              type="button"
              onClick={() => handleOpenSpec(true)}
              disabled={auditLoading || Boolean(busyAction) || !audit}
              className="px-3.5 py-2.5 rounded-xl text-xs font-semibold bg-amber-500/12 text-amber-800 dark:text-[#FFD60A] border border-amber-500/25 hover:bg-amber-500/20 transition-colors inline-flex items-center gap-2 whitespace-nowrap disabled:opacity-50"
            >
              <FileCode2 className="w-3.5 h-3.5" />
              <span>{busyAction === 'emit_spec' ? 'Üretiliyor...' : 'Güvensiz Taslak .spec'}</span>
            </button>
          ) : (
            <button
              type="button"
              onClick={() => handleOpenSpec(false)}
              disabled={auditLoading || Boolean(busyAction) || !audit}
              className="px-3.5 py-2.5 rounded-xl text-xs font-semibold bg-[#E5E2DA] dark:bg-[#242427] text-[#3A3935] dark:text-[#D1D1D6] border border-[#D4D0C7] dark:border-[#323236] hover:bg-[#DBD7CD] dark:hover:bg-[#2E2E32] transition-colors inline-flex items-center gap-2 whitespace-nowrap disabled:opacity-50"
            >
              <FileCode2 className="w-3.5 h-3.5" />
              <span>{busyAction === 'emit_spec' ? 'Üretiliyor...' : 'RPM .spec'}</span>
            </button>
          )}

          <button
            type="button"
            onClick={handleBuildRpmClick}
            disabled={!canBuildOrInstall}
            className="px-3.5 py-2.5 rounded-xl text-xs font-semibold bg-[#E5E2DA] dark:bg-[#242427] text-[#3A3935] dark:text-[#D1D1D6] border border-[#D4D0C7] dark:border-[#323236] hover:bg-[#DBD7CD] dark:hover:bg-[#2E2E32] transition-colors inline-flex items-center gap-2 whitespace-nowrap disabled:opacity-50"
          >
            {busyAction === 'build_rpm' ? (
              <Loader2 className="w-3.5 h-3.5 animate-spin" />
            ) : (
              <Package className="w-3.5 h-3.5" />
            )}
            <span>{busyAction === 'build_rpm' ? 'Derleniyor...' : 'RPM Derle'}</span>
          </button>

          {isInstalled ? (
            <button
              type="button"
              disabled={Boolean(busyAction)}
              onClick={() => onUninstall(pkg.name)}
              className="px-5 py-2.5 rounded-full text-xs font-semibold bg-[#3A1D1F] hover:bg-[#4D2427] text-[#FF6961] border border-[#FF6961]/25 transition-colors inline-flex items-center gap-2 whitespace-nowrap disabled:opacity-50"
            >
              {busyAction === 'remove' ? (
                <Loader2 className="w-3.5 h-3.5 animate-spin" />
              ) : (
                <Trash2 className="w-3.5 h-3.5" />
              )}
              <span>{busyAction === 'remove' ? 'Kaldırılıyor...' : 'İzole Paketi Kaldır'}</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={!canBuildOrInstall}
              onClick={() => audit && onInstall(pkg, audit, allowNeedsReview)}
              className={`px-6 py-2.5 rounded-full text-xs font-semibold transition-transform active:scale-95 whitespace-nowrap inline-flex items-center gap-2 ${
                isRejected
                  ? 'bg-red-500/15 text-red-700 dark:text-[#FF6961] border border-red-500/25 cursor-not-allowed'
                  : 'bg-[#0066CC] dark:bg-[#0A84FF] hover:bg-[#0055B3] dark:hover:bg-[#1E8FFF] text-white disabled:opacity-50'
              }`}
            >
              {busyAction === 'install' && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
              <span>
                {isRejected
                  ? 'Güvenlik Kapısı Engelledi'
                  : busyAction === 'install'
                    ? 'İzole Kuruluyor...'
                    : auditLoading
                      ? 'Denetleniyor...'
                      : 'İzole Kur (CIL)'}
              </span>
            </button>
          )}
        </div>
      </div>

      {/* Explicit NeedsReview Fingerprint Consent Gate (applies to both Install and RPM Build) */}
      {isNeedsReview && audit && (
        <div className="p-4 rounded-xl bg-amber-500/10 border border-amber-500/25 flex flex-col sm:flex-row sm:items-center justify-between gap-3">
          <div className="space-y-1 text-xs">
            <div className="font-semibold text-amber-800 dark:text-[#FFD60A] flex items-center gap-2">
              <AlertTriangle className="w-4 h-4 shrink-0" />
              <span>İnsan İncelemesi Gerekiyor (Audit-to-Install Kilitli)</span>
            </div>
            <p className="text-[#5C5B57] dark:text-[#C7C7CC]">
              Aşağıdaki bulguları inceledikten sonra onay verdiğinizde kurulum yalnızca bu kriptografik
              audit parmak izi (<span className="font-mono">{audit.auditFingerprint.slice(0, 16)}…</span>)
              değişmediği sürece izinli olur.
            </p>
          </div>
          <label className="inline-flex items-center gap-2 text-xs font-semibold text-[#1D1D1F] dark:text-[#F2F2F5] shrink-0 cursor-pointer select-none">
            <input
              type="checkbox"
              checked={allowNeedsReview}
              onChange={(e) => setAllowNeedsReview(e.target.checked)}
              className="w-4 h-4 rounded accent-[#0A84FF]"
            />
            <span>Bulguları onaylıyorum</span>
          </label>
        </div>
      )}

      {/* Built RPM Verification Card */}
      {rpmResult && (
        <div className="p-4 rounded-xl bg-[#FAF8F4] dark:bg-[#1C1C1E] border border-emerald-500/30 space-y-1.5 text-xs">
          <div className="font-semibold text-emerald-700 dark:text-[#5DD39E] flex items-center gap-2">
            <Package className="w-4 h-4" />
            <span>Fedora 45 RPM Derleme Doğrulaması ({rpmResult.stage || 'built'})</span>
          </div>
          <div className="font-mono text-[#4A4944] dark:text-[#D1D1D6] break-all">
            Dosya: {rpmResult.rpm_path || rpmResult.rpm_name || '-'}
          </div>
          {rpmResult.rpm_sha256 && (
            <div className="font-mono text-[#6E6D68] dark:text-[#8E8E93] break-all">
              SHA-256: {rpmResult.rpm_sha256}
            </div>
          )}
        </div>
      )}

      {/* App Store Metric Strip */}
      <div className="grid grid-cols-2 lg:grid-cols-4 border-y border-[#E2DFD7] dark:border-[#262629] py-4 gap-4">
        <div className="px-2">
          <div className="text-[11px] font-semibold text-[#7C7B75] dark:text-[#8E8E93]">
            AUR OYLARI &amp; POPÜLERLİK
          </div>
          <div className="text-xl font-bold tabular-nums text-[#1D1D1F] dark:text-[#F2F2F5] mt-1">
            ★ {pkg.votes}
          </div>
          <div className="text-xs text-[#6E6D68] dark:text-[#8E8E93] tabular-nums">
            Popülerlik endeksi {pkg.popularity}
          </div>
        </div>

        <div className="px-2 lg:border-l border-[#E2DFD7] dark:border-[#262629]">
          <div className="text-[11px] font-semibold text-[#7C7B75] dark:text-[#8E8E93]">
            PORTABILITY SCORE
          </div>
          <div
            className={`text-xl font-bold font-mono tabular-nums mt-1 ${
              !isRejected && score >= 80
                ? 'text-emerald-700 dark:text-[#5DD39E]'
                : !isRejected && score >= 55
                  ? 'text-amber-700 dark:text-[#FFD60A]'
                  : 'text-red-700 dark:text-[#FF6961]'
            }`}
          >
            {score} / 100
          </div>
          <div className="text-xs text-[#6E6D68] dark:text-[#8E8E93]">{verdictLabel}</div>
        </div>

        <div className="px-2 lg:border-l border-[#E2DFD7] dark:border-[#262629]">
          <div className="text-[11px] font-semibold text-[#7C7B75] dark:text-[#8E8E93]">
            İZOLASYON STRATEJİSİ
          </div>
          <div className="text-base font-bold text-[#1D1D1F] dark:text-[#F2F2F5] mt-1 truncate">
            {audit ? audit.appliedStrategy : 'Otomatik'}
          </div>
          <div className="text-xs text-[#6E6D68] dark:text-[#8E8E93] truncate">
            {audit ? audit.appliedProfile : 'Fedora 45 Rootless CIL'}
          </div>
        </div>

        <div className="px-2 lg:border-l border-[#E2DFD7] dark:border-[#262629]">
          <div className="text-[11px] font-semibold text-[#7C7B75] dark:text-[#8E8E93]">
            SÜRÜM &amp; LİSANS
          </div>
          <div className="text-base font-bold font-mono tabular-nums text-[#1D1D1F] dark:text-[#F2F2F5] mt-1 truncate">
            {pkg.version}
          </div>
          <div className="text-xs text-[#6E6D68] dark:text-[#8E8E93] truncate">{pkg.license}</div>
        </div>
      </div>

      {/* 5-Stage Rust Deterministic Breakdown Strip */}
      {audit && audit.breakdown && Object.keys(audit.breakdown).length > 0 && (
        <div className="flex flex-wrap items-center gap-2">
          {(
            [
              ['metadata', 'Metadata'],
              ['dependencies', 'Bağımlılıklar'],
              ['build_instructions', 'Derleme Tarifi'],
              ['security_audit', 'Güvenlik Kapısı'],
              ['elf_abi', 'ELF / ABI'],
            ] as const
          ).map(([key, label]) => {
            const st = (audit.breakdown[key] || 'skipped').toLowerCase();
            const tone =
              st === 'passed'
                ? 'bg-emerald-500/12 text-emerald-700 dark:text-[#5DD39E] border-emerald-500/25'
                : st === 'partial'
                  ? 'bg-amber-500/12 text-amber-800 dark:text-[#FFD60A] border-amber-500/25'
                  : st === 'failed'
                    ? 'bg-red-500/12 text-red-700 dark:text-[#FF6961] border-red-500/25'
                    : 'bg-[#E5E2DA] dark:bg-[#222226] text-[#6E6D68] dark:text-[#8E8E93] border-[#D4D0C7] dark:border-[#323236]';
            const badge =
              st === 'passed'
                ? 'GEÇTİ'
                : st === 'partial'
                  ? 'KISMİ'
                  : st === 'failed'
                    ? 'KALDI'
                    : 'ATLANDI';
            return (
              <span
                key={key}
                className={`inline-flex items-center gap-1.5 px-2.5 py-1 rounded-lg text-[11px] font-medium border ${tone}`}
              >
                <span>{label}</span>
                <span className="font-mono font-semibold">{badge}</span>
              </span>
            );
          })}
        </div>
      )}

      {/* High-Resolution Web Screenshot Gallery */}
      <section className="space-y-3">
        <div className="flex items-center justify-between">
          <h2 className="text-lg font-bold text-[#1D1D1F] dark:text-[#F2F2F5]">Önizleme</h2>
          {pkg.screenshots.length > 0 && (
            <span className="text-xs text-[#6E6D68] dark:text-[#8E8E93]">
              Tam çözünürlükte büyütmek için görsele tıklayın
            </span>
          )}
        </div>

        {pkg.screenshots.length > 0 ? (
          <div
            className={
              pkg.screenshots.length === 1
                ? 'grid grid-cols-1 max-w-4xl'
                : 'grid grid-cols-1 md:grid-cols-2 gap-5'
            }
          >
            {pkg.screenshots.slice(0, 4).map((shot, index) => (
              <button
                key={shot.id}
                type="button"
                onClick={() => setLightboxIndex(index)}
                aria-label={`${pkg.displayName} ekran görüntüsü ${index + 1} tam ekran aç (${shot.resolutionTier})`}
                className="group relative aspect-16/10 rounded-2xl overflow-hidden border border-[#E2DFD7] dark:border-[#2A2A2E] bg-[#1A1A1C] text-left focus:outline-none focus:ring-2 focus:ring-[#2997FF]"
              >
                <SmartScreenshot
                  pkg={pkg}
                  screenshot={shot}
                  preferHighRes={true}
                  className="w-full h-full"
                  imgClassName="group-hover:scale-[1.015] transition-transform duration-200"
                />
                <div className="absolute inset-x-0 bottom-0 p-3 bg-gradient-to-t from-black/80 via-black/35 to-transparent opacity-0 group-hover:opacity-100 transition-opacity duration-150 flex items-center justify-between text-xs text-[#F2F2F5]">
                  <span className="truncate">{shot.caption || `Ekran Görüntüsü ${index + 1}`}</span>
                  <span className="inline-flex items-center gap-1.5 font-mono shrink-0">
                    <span>{shot.resolutionTier}</span>
                    <Maximize2 className="w-3.5 h-3.5" />
                  </span>
                </div>
              </button>
            ))}
          </div>
        ) : (
          <div className="rounded-2xl overflow-hidden border border-[#E2DFD7] dark:border-[#2A2A2E] h-56">
            <SmartScreenshot pkg={pkg} preferHighRes={true} className="w-full h-full" />
          </div>
        )}

        {pkg.longDescription && (
          <p className="text-sm text-[#5C5B57] dark:text-[#AEAEB2] leading-relaxed pt-2 max-w-4xl">
            {pkg.longDescription}
          </p>
        )}
      </section>

      {/* Deterministic Security Audit & Fedora 45 Dependency Mapping */}
      <section className="grid grid-cols-1 lg:grid-cols-12 gap-8 pt-2">
        <div className="lg:col-span-6 space-y-5">
          <div>
            <h2 className="text-lg font-bold text-[#1D1D1F] dark:text-[#F2F2F5]">
              Deterministik Güvenlik Kapısı
            </h2>
            <p className="text-xs text-[#6E6D68] dark:text-[#8E8E93] mt-0.5">
              Gerçek Rust <span className="font-mono">portadora audit</span> motoru · Statik PKGBUILD
              analizi, .SRCINFO doğrulaması ve Audit-to-Install parmak izi
            </p>
          </div>

          {auditLoading || !audit ? (
            <div className="space-y-3">
              {[1, 2, 3].map((n) => (
                <div
                  key={n}
                  className="h-20 rounded-xl bg-[#E5E2DA] dark:bg-[#1E1E21] animate-pulse"
                />
              ))}
            </div>
          ) : (
            <div className="space-y-3">
              {audit.findings.map((f) => (
                <div
                  key={f.id}
                  className="p-4 rounded-xl bg-[#FAF8F4] dark:bg-[#1C1C1E] border border-[#E2DFD7] dark:border-[#2A2A2E] flex items-start gap-3.5"
                >
                  {f.severity === 'pass' && (
                    <CheckCircle2 className="w-5 h-5 text-emerald-700 dark:text-[#5DD39E] shrink-0 mt-0.5" />
                  )}
                  {f.severity === 'warn' && (
                    <AlertTriangle className="w-5 h-5 text-amber-700 dark:text-[#FFD60A] shrink-0 mt-0.5" />
                  )}
                  {f.severity === 'block' && (
                    <ShieldAlert className="w-5 h-5 text-red-700 dark:text-[#FF6961] shrink-0 mt-0.5" />
                  )}
                  <div className="space-y-1 min-w-0">
                    <div className="flex items-center gap-2 text-xs font-mono font-semibold text-[#1D1D1F] dark:text-[#EBEBF0]">
                      <span className="break-all">{f.rule}</span>
                      <span aria-hidden="true">·</span>
                      <span
                        className={
                          f.severity === 'pass'
                            ? 'text-emerald-700 dark:text-[#5DD39E]'
                            : f.severity === 'warn'
                              ? 'text-amber-700 dark:text-[#FFD60A]'
                              : 'text-red-700 dark:text-[#FF6961]'
                        }
                      >
                        {f.severity === 'pass'
                          ? 'GEÇTİ'
                          : f.severity === 'warn'
                            ? 'UYARI'
                            : 'ENGEL'}
                      </span>
                    </div>
                    <p className="text-xs text-[#5C5B57] dark:text-[#98989E] leading-relaxed break-words">
                      {f.detail}
                    </p>
                  </div>
                </div>
              ))}

              {audit.aiNote && (
                <div className="p-4 rounded-xl bg-[#FAF8F4] dark:bg-[#1C1C1E] border border-[#0A84FF]/30 space-y-1.5 text-xs">
                  <div className="font-semibold text-[#0066CC] dark:text-[#409CFF] flex items-center gap-2">
                    <Sparkles className="w-4 h-4" />
                    <span>Blaze AI Motion Danışmanı ({audit.aiNote.mode})</span>
                  </div>
                  {audit.aiNote.summary && (
                    <p className="text-[#4A4944] dark:text-[#D1D1D6] leading-relaxed">
                      {audit.aiNote.summary}
                    </p>
                  )}
                  {audit.aiNote.authority_disclaimer && (
                    <p className="text-[11px] text-[#7C7B75] dark:text-[#8E8E93]">
                      {audit.aiNote.authority_disclaimer}
                    </p>
                  )}
                </div>
              )}

              <div className="rounded-xl bg-[#19191B] border border-[#2A2A2E] p-4 space-y-2">
                <div className="flex items-center justify-between gap-2 text-[11px] font-mono text-[#8E8E93] border-b border-white/8 pb-2">
                  <span>PKGBUILD / Gerçek IR Önizlemesi</span>
                  <span className="truncate">{audit.cilTargetDir}</span>
                </div>
                <pre className="text-xs font-mono text-[#D1D1D6] overflow-x-auto leading-relaxed max-h-56">
                  {audit.pkgbuildSnippet}
                </pre>
              </div>
            </div>
          )}
        </div>

        <div className="lg:col-span-6 space-y-5">
          <div>
            <h2 className="text-lg font-bold text-[#1D1D1F] dark:text-[#F2F2F5]">
              Fedora 45 (dnf5) Bağımlılık Eşlemesi
            </h2>
            <p className="text-xs text-[#6E6D68] dark:text-[#8E8E93] mt-0.5">
              Arch pacman bağımlılıklarının gerçek Fedora 45 <span className="font-mono">dnf5</span>{' '}
              ve CIL katmanı karşılıkları
            </p>
          </div>

          <div className="rounded-xl overflow-hidden bg-[#FAF8F4] dark:bg-[#1C1C1E] border border-[#E2DFD7] dark:border-[#2A2A2E]">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-[#E2DFD7] dark:border-[#2A2A2E] text-[11px] font-semibold text-[#7C7B75] dark:text-[#8E8E93]">
                  <th className="py-3 px-4">Arch (AUR)</th>
                  <th className="py-3 px-4">Fedora 45 (dnf5)</th>
                  <th className="py-3 px-4">İzolasyon Durumu</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[#ECE9E1] dark:divide-[#262629] text-xs">
                {(audit?.dependencies || []).map((dep, i) => (
                  <tr
                    key={`${dep.archDep}-${i}`}
                    className="hover:bg-[#F2EFE8] dark:hover:bg-[#232326] transition-colors"
                  >
                    <td className="py-3 px-4 font-mono text-[#1D1D1F] dark:text-[#EBEBF0]">
                      {dep.archDep}
                    </td>
                    <td className="py-3 px-4 font-mono text-[#0066CC] dark:text-[#409CFF]">
                      {dep.fedora45Pkg}
                    </td>
                    <td className="py-3 px-4 text-[#5C5B57] dark:text-[#98989E]">
                      <div className="flex items-center gap-1.5 font-medium text-[#1D1D1F] dark:text-[#EBEBF0]">
                        {dep.status === 'host-kernel' ? (
                          <ShieldAlert className="w-3.5 h-3.5 text-[#FF6961] shrink-0" />
                        ) : (
                          <ShieldCheck className="w-3.5 h-3.5 text-[#5DD39E] shrink-0" />
                        )}
                        <span>
                          {dep.status === 'mapped'
                            ? 'Sistem Eşleşti'
                            : dep.status === 'cil-bundled'
                              ? 'CIL / Arch OCI'
                              : 'Çekirdek Sınırı'}
                        </span>
                      </div>
                      <div className="text-[11px] text-[#6E6D68] dark:text-[#8E8E93] mt-0.5">
                        {dep.note}
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          {audit && (
            <div className="p-4 rounded-xl bg-[#FAF8F4] dark:bg-[#1C1C1E] border border-[#E2DFD7] dark:border-[#2A2A2E] space-y-1.5 text-xs">
              <div className="font-semibold text-[#1D1D1F] dark:text-[#F2F2F5]">
                ELF İkili, ABI &amp; Audit Parmak İzi
              </div>
              <div className="font-mono text-[#5C5B57] dark:text-[#AEAEB2] break-all">
                {audit.elfAbiCompatibility}
              </div>
              {audit.auditFingerprint && (
                <div className="font-mono text-[11px] text-[#7C7B75] dark:text-[#8E8E93] break-all">
                  Audit SHA-256: {audit.auditFingerprint}
                </div>
              )}
            </div>
          )}
        </div>
      </section>

      {/* RPM .spec Modal */}
      {specModal && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label={`${pkg.name} Fedora 45 RPM .spec dosyası`}
          className="fixed inset-0 z-50 bg-black/80 backdrop-blur-xs flex items-center justify-center p-4"
        >
          <div className="w-full max-w-3xl rounded-2xl bg-[#1C1C1E] border border-[#2E2E32] overflow-hidden flex flex-col max-h-[82vh]">
            <div className="px-5 py-3.5 border-b border-[#2E2E32] flex items-center justify-between gap-3">
              <div className="text-sm font-semibold text-[#F2F2F5] flex items-center gap-2">
                <FileCode2 className="w-4 h-4 text-[#409CFF]" />
                <span>{pkg.name}.spec</span>
                {specModal.stage && (
                  <span className="text-xs font-mono text-[#8E8E93]">· {specModal.stage}</span>
                )}
              </div>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={handleCopySpec}
                  className="px-3 py-1.5 rounded-lg text-xs font-semibold bg-[#2A2A2E] hover:bg-[#36363B] text-[#F2F2F5] inline-flex items-center gap-1.5"
                >
                  <Copy className="w-3.5 h-3.5" />
                  <span>{specCopied ? 'Kopyalandı' : 'Kopyala'}</span>
                </button>
                <button
                  type="button"
                  onClick={() => setSpecModal(null)}
                  aria-label="Spec penceresini kapat"
                  className="p-1.5 rounded-lg text-[#8E8E93] hover:text-white hover:bg-white/10"
                >
                  <X className="w-4 h-4" />
                </button>
              </div>
            </div>
            <pre className="p-5 text-xs font-mono text-[#D1D1D6] overflow-auto leading-relaxed flex-1">
              {specModal.spec}
            </pre>
          </div>
        </div>
      )}

      {/* Lightbox Dialog */}
      {lightboxIndex !== null && pkg.screenshots[lightboxIndex] && (
        <div
          role="dialog"
          aria-modal="true"
          aria-label={`${pkg.displayName} tam çözünürlüklü ekran görüntüsü`}
          className="fixed inset-0 z-50 bg-black/90 backdrop-blur-xs flex flex-col items-center justify-center p-4 sm:p-8"
        >
          <div className="w-full max-w-6xl flex items-center justify-between text-[#F2F2F5] pb-4">
            <div className="text-sm font-medium truncate">
              <span>{pkg.displayName}</span>
              <span className="mx-2 text-[#8E8E93]">·</span>
              <span className="font-mono text-xs text-[#64B5F6]">
                {pkg.screenshots[lightboxIndex].resolutionTier}
              </span>
            </div>
            <button
              type="button"
              onClick={() => setLightboxIndex(null)}
              aria-label="Tam ekran önizlemeyi kapat"
              className="p-2 rounded-full bg-white/10 hover:bg-white/20 text-[#F2F2F5] transition-colors"
            >
              <X className="w-5 h-5" />
            </button>
          </div>

          <div className="relative w-full max-w-6xl flex items-center justify-center">
            {pkg.screenshots.length > 1 && (
              <button
                type="button"
                onClick={() =>
                  setLightboxIndex(
                    (lightboxIndex - 1 + pkg.screenshots.length) % pkg.screenshots.length
                  )
                }
                aria-label="Önceki görsel"
                className="absolute left-3 z-10 p-2.5 rounded-full bg-[#1C1C1E]/80 hover:bg-[#2C2C2E] text-[#F2F2F5] border border-white/15"
              >
                <ChevronLeft className="w-5 h-5" />
              </button>
            )}

            <img
              src={pkg.screenshots[lightboxIndex].highResUrl}
              alt={
                pkg.screenshots[lightboxIndex].caption ||
                `${pkg.displayName} tam çözünürlüklü ekran görüntüsü`
              }
              referrerPolicy="no-referrer"
              className="max-h-[78vh] w-auto max-w-full rounded-xl object-contain shadow-2xl border border-white/10"
            />

            {pkg.screenshots.length > 1 && (
              <button
                type="button"
                onClick={() => setLightboxIndex((lightboxIndex + 1) % pkg.screenshots.length)}
                aria-label="Sonraki görsel"
                className="absolute right-3 z-10 p-2.5 rounded-full bg-[#1C1C1E]/80 hover:bg-[#2C2C2E] text-[#F2F2F5] border border-white/15"
              >
                <ChevronRight className="w-5 h-5" />
              </button>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
