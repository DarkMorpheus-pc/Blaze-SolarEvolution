import React, { useState } from 'react';
import { Check, CheckCircle2, Copy } from 'lucide-react';
import { TranslationDictionary } from '../i18n/translations';
import { AurPackageItem } from '../types/portadora';

interface AurBridgeViewProps {
  packages: AurPackageItem[];
  t: TranslationDictionary;
  onSyncAllPackages: () => void;
  onSyncSinglePackage: (pkgId: string) => void;
}

export const AurBridgeView: React.FC<AurBridgeViewProps> = ({
  packages,
  t,
  onSyncAllPackages,
  onSyncSinglePackage,
}) => {
  const [copiedHelper, setCopiedHelper] = useState(false);

  const pendingCount = packages.filter((p) => !p.synced).length;
  const helperCmd = 'bsm toolchain install && bsm doctor';

  const handleCopyCommand = async () => {
    try {
      await navigator.clipboard.writeText(helperCmd);
      setCopiedHelper(true);
      setTimeout(() => setCopiedHelper(false), 2000);
    } catch {
      setCopiedHelper(true);
      setTimeout(() => setCopiedHelper(false), 2000);
    }
  };

  return (
    <div className="space-y-5">
      {/* Header & Primary Push Button */}
      <div className="flex flex-col justify-between gap-2.5 px-0.5 sm:flex-row sm:items-center">
        <div className="text-[12px]" style={{ color: 'var(--label-2)' }}>
          {t.aur.summaryPrefix} ·{' '}
          <span
            className="font-mono-tabular font-semibold"
            style={{ color: 'var(--label)' }}
          >
            {packages.length}
          </span>{' '}
          {t.aur.componentsLabel} ·{' '}
          {pendingCount > 0
            ? t.aur.updatesAvailable(pendingCount)
            : t.aur.allUpToDate}
        </div>

        <button
          type="button"
          onClick={onSyncAllPackages}
          className={
            pendingCount > 0 ? 'macos-push-btn-primary' : 'macos-push-btn'
          }
        >
          {pendingCount > 0
            ? t.aur.updateAllBtn(pendingCount)
            : t.aur.checkReposBtn}
        </button>
      </div>

      {/* Grouped Package Rows */}
      <div className="macos-group-box overflow-hidden">
        {packages.map((pkg) => {
          const localizedDesc = t.aur.packages[pkg.id] || pkg.description;
          return (
            <div
              key={pkg.id}
              className="macos-form-row flex flex-col justify-between gap-2.5 px-3.5 py-2.5 sm:flex-row sm:items-center"
            >
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <span
                    className="font-mono-tabular text-[13px] font-semibold"
                    style={{ color: 'var(--label)' }}
                  >
                    {pkg.pkgName}
                  </span>
                  <span
                    className="text-[11.5px]"
                    style={{ color: 'var(--label-2)' }}
                  >
                    · {pkg.repo}
                  </span>
                  {pkg.synced ? (
                    <span
                      className="inline-flex items-center gap-1 text-[11.5px] font-medium"
                      style={{ color: 'var(--sys-green)' }}
                    >
                      · <CheckCircle2 className="h-3 w-3" aria-hidden="true" />{' '}
                      {t.aur.upToDateBadge}
                    </span>
                  ) : (
                    <span
                      className="text-[11.5px] font-medium"
                      style={{ color: 'var(--sys-orange)' }}
                    >
                      · {t.aur.newVersionBadge(pkg.latestVersion)}
                    </span>
                  )}
                </div>
                <p
                  className="mt-0.5 text-[11.5px]"
                  style={{ color: 'var(--label-2)' }}
                >
                  {localizedDesc}
                </p>
                <div
                  className="font-mono-tabular mt-0.5 text-[11px]"
                  style={{ color: 'var(--label-2)' }}
                >
                  {t.aur.installedLabel}: {pkg.installedVersion} ·{' '}
                  {t.aur.latestLabel}: {pkg.latestVersion}
                </div>
              </div>

              <button
                type="button"
                onClick={() => onSyncSinglePackage(pkg.id)}
                className="macos-push-btn self-start sm:self-center"
              >
                {pkg.synced ? t.aur.rebuildBtn : t.aur.upgradeBtn}
              </button>
            </div>
          );
        })}
      </div>

      {/* CLI Command Box */}
      <section aria-labelledby="aur-cli-title">
        <div className="mb-1.5 px-1">
          <h2
            id="aur-cli-title"
            className="text-[12px] font-semibold"
            style={{ color: 'var(--label)' }}
          >
            {t.aur.cliHeading}
          </h2>
        </div>
        <div className="macos-group-box flex flex-col justify-between gap-2.5 px-3.5 py-2.5 sm:flex-row sm:items-center">
          <code
            className="font-mono-tabular overflow-x-auto text-[11.5px]"
            style={{ color: 'var(--label)' }}
          >
            {helperCmd}
          </code>
          <button
            type="button"
            onClick={handleCopyCommand}
            className="macos-push-btn self-start sm:self-center"
          >
            {copiedHelper ? (
              <>
                <Check
                  className="h-3.5 w-3.5"
                  style={{ color: 'var(--sys-green)' }}
                  aria-hidden="true"
                />
                <span>{t.aur.copiedBtn}</span>
              </>
            ) : (
              <>
                <Copy className="h-3.5 w-3.5" aria-hidden="true" />
                <span>{t.aur.copyCmdBtn}</span>
              </>
            )}
          </button>
        </div>
      </section>
    </div>
  );
};
