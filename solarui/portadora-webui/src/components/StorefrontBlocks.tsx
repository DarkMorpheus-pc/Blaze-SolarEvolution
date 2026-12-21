import React from 'react';
import { ChevronRight } from 'lucide-react';
import type { AurPackageItem } from '../types/portadora.ts';
import { SmartAppIcon, SmartScreenshot } from './SmartMedia.tsx';

interface CompactAppListSectionProps {
  title: string;
  subtitle?: string;
  packages: AurPackageItem[];
  installedNames: Set<string>;
  onOpenPackage: (pkg: AurPackageItem) => void;
  onSeeAll?: () => void;
}

export const CompactAppListSection: React.FC<CompactAppListSectionProps> = ({
  title,
  subtitle,
  packages,
  installedNames,
  onOpenPackage,
  onSeeAll,
}) => {
  if (packages.length === 0) return null;

  return (
    <section className="space-y-4">
      <div className="flex items-end justify-between gap-4">
        <div>
          <h3 className="text-lg sm:text-xl font-bold tracking-tight text-[#1D1D1F] dark:text-[#F2F2F5] flex items-center gap-1">
            <span>{title}</span>
            {onSeeAll && (
              <button
                type="button"
                onClick={onSeeAll}
                aria-label={`${title} tümünü gör`}
                className="inline-flex items-center text-[#8E8E93] hover:text-[#2997FF] transition-colors"
              >
                <ChevronRight className="w-5 h-5" />
              </button>
            )}
          </h3>
          {subtitle && (
            <p className="text-[13px] text-[#6E6D68] dark:text-[#8E8E93] mt-0.5">{subtitle}</p>
          )}
        </div>
      </div>

      <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-x-8 gap-y-1">
        {packages.map((pkg) => {
          const isInstalled = installedNames.has(pkg.name);
          return (
            <div
              key={pkg.name}
              className="group flex items-center justify-between gap-3.5 py-3.5 border-b border-[#E2DFD7] dark:border-[#242427] transition-transform duration-150 hover:-translate-y-[1px]"
            >
              <button
                type="button"
                onClick={() => onOpenPackage(pkg)}
                className="flex items-center gap-3.5 min-w-0 flex-1 text-left focus:outline-none"
              >
                <SmartAppIcon pkg={pkg} size="md" />
                <div className="min-w-0 flex-1">
                  <div className="text-[14px] font-semibold text-[#1D1D1F] dark:text-[#F2F2F5] truncate group-hover:text-[#0066CC] dark:group-hover:text-[#409CFF] transition-colors">
                    {pkg.displayName}
                  </div>
                  <div className="text-xs text-[#6E6D68] dark:text-[#8E8E93] truncate mt-0.5">
                    {pkg.description}
                  </div>
                  <div className="flex items-center gap-1.5 text-[11px] font-mono tabular-nums text-[#8C8A84] dark:text-[#7C7C82] mt-1 truncate">
                    <span className="truncate">{pkg.name}</span>
                    <span aria-hidden="true">·</span>
                    <span className="shrink-0">★ {pkg.votes}</span>
                    <span aria-hidden="true">·</span>
                    <span className="shrink-0">Skor {pkg.portabilityPreviewScore}</span>
                  </div>
                </div>
              </button>

              {/* Authentic macOS App Store muted midnight-blue Görüntüle capsule */}
              <button
                type="button"
                onClick={() => onOpenPackage(pkg)}
                aria-label={`${pkg.displayName} paketini görüntüle ve denetle`}
                className={`px-4 py-1.5 rounded-full text-xs font-semibold transition-colors whitespace-nowrap shrink-0 ${
                  isInstalled
                    ? 'bg-emerald-500/15 text-emerald-700 dark:text-[#5DD39E] hover:bg-emerald-500/25'
                    : 'bg-[#E3E0D8] dark:bg-[#162334] text-[#0066CC] dark:text-[#2997FF] hover:bg-[#D6D2C8] dark:hover:bg-[#1D2F47]'
                }`}
              >
                {isInstalled ? 'Kurulu' : 'Görüntüle'}
              </button>
            </div>
          );
        })}
      </div>
    </section>
  );
};

interface VisualShowcaseGridProps {
  title: string;
  subtitle?: string;
  packages: AurPackageItem[];
  installedNames: Set<string>;
  onOpenPackage: (pkg: AurPackageItem) => void;
}

export const VisualShowcaseGrid: React.FC<VisualShowcaseGridProps> = ({
  title,
  subtitle,
  packages,
  installedNames,
  onOpenPackage,
}) => {
  if (packages.length === 0) return null;

  return (
    <section className="space-y-4">
      <div>
        <h3 className="text-lg sm:text-xl font-bold tracking-tight text-[#1D1D1F] dark:text-[#F2F2F5]">
          {title}
        </h3>
        {subtitle && (
          <p className="text-[13px] text-[#6E6D68] dark:text-[#8E8E93] mt-0.5">{subtitle}</p>
        )}
      </div>

      <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-6">
        {packages.map((pkg) => {
          const primaryShot = pkg.screenshots[0];
          const isInstalled = installedNames.has(pkg.name);

          return (
            <article
              key={pkg.name}
              className="group rounded-2xl overflow-hidden bg-[#FAF8F4] dark:bg-[#1C1C1E] border border-[#E2DFD7] dark:border-[#2A2A2E] transition-all duration-200 hover:-translate-y-0.5 hover:border-[#CFCBC2] dark:hover:border-[#38383D] flex flex-col"
            >
              <button
                type="button"
                onClick={() => onOpenPackage(pkg)}
                className="text-left block w-full focus:outline-none"
              >
                <div className="aspect-16/10 w-full overflow-hidden border-b border-[#E8E5DD] dark:border-[#262629]">
                  <SmartScreenshot
                    pkg={pkg}
                    screenshot={primaryShot}
                    preferHighRes={false}
                    className="w-full h-full"
                    imgClassName="group-hover:scale-[1.02] transition-transform duration-200"
                  />
                </div>
              </button>

              <div className="p-4 flex-1 flex flex-col justify-between gap-3">
                <div className="flex items-start justify-between gap-3">
                  <button
                    type="button"
                    onClick={() => onOpenPackage(pkg)}
                    className="flex items-center gap-3 min-w-0 text-left focus:outline-none"
                  >
                    <SmartAppIcon pkg={pkg} size="sm" />
                    <div className="min-w-0">
                      <h4 className="text-sm font-semibold text-[#1D1D1F] dark:text-[#F2F2F5] truncate group-hover:text-[#0066CC] dark:group-hover:text-[#409CFF] transition-colors">
                        {pkg.displayName}
                      </h4>
                      <div className="flex items-center gap-1.5 text-[11px] font-mono tabular-nums text-[#6E6D68] dark:text-[#8E8E93] truncate mt-0.5">
                        <span className="truncate">{pkg.version}</span>
                        <span aria-hidden="true">·</span>
                        <span>
                          {primaryShot ? primaryShot.resolutionTier : 'CIL Terminal'}
                        </span>
                      </div>
                    </div>
                  </button>

                  <button
                    type="button"
                    onClick={() => onOpenPackage(pkg)}
                    aria-label={`${pkg.displayName} denetle`}
                    className={`px-3.5 py-1.5 rounded-full text-xs font-semibold transition-colors whitespace-nowrap shrink-0 ${
                      isInstalled
                        ? 'bg-emerald-500/15 text-emerald-700 dark:text-[#5DD39E]'
                        : 'bg-[#E3E0D8] dark:bg-[#162334] text-[#0066CC] dark:text-[#2997FF] hover:bg-[#D6D2C8] dark:hover:bg-[#1D2F47]'
                    }`}
                  >
                    {isInstalled ? 'Kurulu' : 'Görüntüle'}
                  </button>
                </div>

                <p className="text-xs text-[#5C5B57] dark:text-[#98989E] line-clamp-2 leading-relaxed">
                  {pkg.description}
                </p>

                <div className="pt-2.5 border-t border-[#ECE9E1] dark:border-[#262629] flex items-center justify-between text-[11px] text-[#8C8A84] dark:text-[#7C7C80]">
                  <span className="truncate">
                    {pkg.developerName || pkg.maintainer} ·{' '}
                    <span className="font-mono tabular-nums">★ {pkg.votes}</span>
                  </span>
                  <span className="font-mono tabular-nums text-[#5C5B57] dark:text-[#AEAEB2]">
                    Skor {pkg.portabilityPreviewScore}/100
                  </span>
                </div>
              </div>
            </article>
          );
        })}
      </div>
    </section>
  );
};
