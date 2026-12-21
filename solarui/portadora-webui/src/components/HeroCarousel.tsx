import React, { useEffect, useState } from 'react';
import { ChevronLeft, ChevronRight } from 'lucide-react';
import type { AurPackageItem } from '../types/portadora.ts';
import { SmartAppIcon, SmartScreenshot } from './SmartMedia.tsx';

interface HeroCarouselProps {
  featuredPackages: AurPackageItem[];
  installedNames: Set<string>;
  onOpenPackage: (pkg: AurPackageItem) => void;
}

export const HeroCarousel: React.FC<HeroCarouselProps> = ({
  featuredPackages,
  installedNames,
  onOpenPackage,
}) => {
  const [activeIndex, setActiveIndex] = useState(0);
  const [isPaused, setIsPaused] = useState(false);

  const count = featuredPackages.length;

  useEffect(() => {
    if (count <= 1 || isPaused) return;
    const timer = setInterval(() => {
      setActiveIndex((prev) => (prev + 1) % count);
    }, 6500);
    return () => clearInterval(timer);
  }, [count, isPaused]);

  if (count === 0) return null;

  const safeIndex = activeIndex % count;
  const current = featuredPackages[safeIndex];
  const heroShot = current.screenshots[0];
  const isInstalled = installedNames.has(current.name);

  return (
    <section
      aria-label="Öne Çıkan AUR Paketleri Vitrini"
      onMouseEnter={() => setIsPaused(true)}
      onMouseLeave={() => setIsPaused(false)}
      className="relative rounded-2xl overflow-hidden border border-[#DAD6CC] dark:border-[#2A2A2D] bg-[#1A1A1C]"
    >
      <div className="relative h-[390px] sm:h-[415px] lg:h-[435px] w-full">
        <SmartScreenshot
          key={current.name}
          pkg={current}
          screenshot={heroShot}
          preferHighRes={true}
          className="w-full h-full"
          imgClassName="object-cover object-top scale-[1.01]"
        />

        {/* Warm Charcoal App Store Scrims (Zero cold blue tint) */}
        <div
          className="absolute inset-0 bg-gradient-to-t from-[#141416] via-[#141416]/65 to-black/15"
          aria-hidden="true"
        />
        <div
          className="absolute inset-0 bg-gradient-to-r from-[#141416]/90 via-[#141416]/45 to-transparent"
          aria-hidden="true"
        />

        {count > 1 && (
          <div className="absolute top-3.5 right-3.5 sm:top-4 sm:right-4 flex items-center gap-2 z-10">
            <button
              type="button"
              onClick={() => setActiveIndex((prev) => (prev - 1 + count) % count)}
              aria-label="Önceki vitrin paketi"
              className="w-9 h-9 rounded-full bg-[#1C1C1E]/75 hover:bg-[#2C2C2E] text-[#EBEBF0] border border-white/12 flex items-center justify-center transition-colors backdrop-blur-md"
            >
              <ChevronLeft className="w-4 h-4" />
            </button>
            <button
              type="button"
              onClick={() => setActiveIndex((prev) => (prev + 1) % count)}
              aria-label="Sonraki vitrin paketi"
              className="w-9 h-9 rounded-full bg-[#1C1C1E]/75 hover:bg-[#2C2C2E] text-[#EBEBF0] border border-white/12 flex items-center justify-center transition-colors backdrop-blur-md"
            >
              <ChevronRight className="w-4 h-4" />
            </button>
          </div>
        )}

        <div className="absolute inset-x-0 bottom-0 pt-14 px-5 pb-5 sm:p-8 flex flex-col justify-end">
          <div className="max-w-2xl space-y-2 mb-5 sm:mb-6">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1 pr-20 sm:pr-0 text-[11px] font-semibold text-[#B8B8BF] tracking-wider">
              <span>{current.featuredKicker || 'ÖNE ÇIKAN PAKET'}</span>
              {heroShot && (
                <>
                  <span className="hidden sm:inline" aria-hidden="true">
                    ·
                  </span>
                  <span className="hidden sm:inline font-mono text-[#98989E]">
                    {heroShot.resolutionTier}
                  </span>
                </>
              )}
            </div>
            <h2
              className="text-2xl sm:text-4xl font-bold text-[#F2F2F5] tracking-tight leading-tight"
              style={{ textWrap: 'balance' }}
            >
              {current.featuredHeadline || current.displayName}
            </h2>
            <p
              className="text-xs sm:text-base text-[#C7C7CC] max-w-lg leading-relaxed"
              style={{ textWrap: 'balance' }}
            >
              {current.featuredSubtitle || current.description}
            </p>
          </div>

          {/* Warm Frosted App Store Bottom Dock (Smoky translucent CTA button like macOS App Store) */}
          <div className="pt-4 border-t border-white/10 flex flex-wrap items-center justify-between gap-4">
            <div className="flex items-center gap-3.5 min-w-0">
              <SmartAppIcon pkg={current} size="md" />
              <div className="min-w-0">
                <div className="text-[15px] font-semibold text-[#F2F2F5] truncate">
                  {current.displayName}
                </div>
                <div className="flex items-center gap-2 text-[11.5px] font-mono tabular-nums text-[#98989E] truncate">
                  <span>{current.name}</span>
                  <span aria-hidden="true">·</span>
                  <span>★ {current.votes}</span>
                  <span aria-hidden="true">·</span>
                  <span>Portability {current.portabilityPreviewScore}/100</span>
                </div>
              </div>
            </div>

            <div className="flex items-center gap-4 shrink-0">
              {count > 1 && (
                <div
                  className="hidden sm:flex items-center gap-1.5"
                  role="tablist"
                  aria-label="Vitrin slaytları"
                >
                  {featuredPackages.map((item, idx) => (
                    <button
                      key={item.name}
                      type="button"
                      role="tab"
                      aria-selected={idx === safeIndex}
                      aria-label={`${item.displayName} vitrin slaytı`}
                      onClick={() => setActiveIndex(idx)}
                      className={`h-1.5 rounded-full transition-all duration-200 ${
                        idx === safeIndex
                          ? 'w-5 bg-[#EBEBF0]'
                          : 'w-1.5 bg-white/30 hover:bg-white/55'
                      }`}
                    />
                  ))}
                </div>
              )}

              <button
                type="button"
                onClick={() => onOpenPackage(current)}
                className="px-5 py-2 rounded-full bg-white/16 hover:bg-white/24 text-[#F5F5F7] border border-white/12 backdrop-blur-md text-xs font-semibold transition-all active:scale-95 whitespace-nowrap shrink-0"
              >
                {isInstalled ? 'Kurulu · İncele' : 'Görüntüle'}
              </button>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
};
