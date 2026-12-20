import React, { useState } from 'react';
import {
  AppWindow,
  Cpu,
  HardDrive,
  Package,
  Stethoscope,
} from 'lucide-react';
import { TranslationDictionary } from '../i18n/translations';
import { SectionId } from '../types/portadora';

interface SidebarProps {
  collapsed: boolean;
  activeSection: SectionId;
  onSelectSection: (section: SectionId) => void;
  appCount: number;
  doctorWarnCount: number;
  aurUpdatesCount: number;
  t: TranslationDictionary;
}

interface NavItemConfig {
  id: SectionId;
  label: string;
  icon: React.ComponentType<{ className?: string }>;
  tileColor: string;
  badgeText?: string;
}

export const Sidebar: React.FC<SidebarProps> = ({
  collapsed,
  activeSection,
  onSelectSection,
  appCount,
  doctorWarnCount,
  aurUpdatesCount,
  t,
}) => {
  const [logoFailed, setLogoFailed] = useState(false);

  if (collapsed) return null;

  const navItems: NavItemConfig[] = [
    {
      id: 'general',
      label: t.sections.general.navLabel,
      icon: Cpu,
      tileColor: 'var(--sys-blue)',
    },
    {
      id: 'apps',
      label: t.sections.apps.navLabel,
      icon: AppWindow,
      tileColor: 'var(--sys-indigo)',
      badgeText: String(appCount),
    },
    {
      id: 'sharing',
      label: t.sections.sharing.navLabel,
      icon: HardDrive,
      tileColor: 'var(--sys-cyan)',
    },
    {
      id: 'doctor',
      label: t.sections.doctor.navLabel,
      icon: Stethoscope,
      tileColor: 'var(--sys-green-tile)',
      badgeText: doctorWarnCount > 0 ? String(doctorWarnCount) : undefined,
    },
    {
      id: 'aur',
      label: t.sections.aur.navLabel,
      icon: Package,
      tileColor: 'var(--sys-orange-tile)',
      badgeText: aurUpdatesCount > 0 ? String(aurUpdatesCount) : undefined,
    },
  ];

  return (
    <aside
      aria-label={t.toolbar.sidebarAria}
      className="macos-sidebar hidden w-[236px] shrink-0 flex-col select-none lg:flex"
    >
      {/* Clean Top-Left Brand Header aligned with 52px macOS Unified Toolbar */}
      <div className="flex h-[52px] items-center gap-2.5 px-3.5">
        {!logoFailed ? (
          <img
            src="/assets/portadora-logo.png"
            alt={t.brandTitle}
            referrerPolicy="no-referrer"
            onError={() => setLogoFailed(true)}
            className="h-7 w-7 shrink-0 object-contain drop-shadow-xs"
          />
        ) : (
          <span
            aria-hidden="true"
            className="flex h-7 w-7 shrink-0 items-center justify-center rounded-[7px] text-white"
            style={{
              background: 'linear-gradient(145deg, #6d28d9 0%, #312e81 100%)',
            }}
          >
            <Cpu className="h-3.5 w-3.5" />
          </span>
        )}
        <span
          className="truncate text-[13.5px] font-semibold tracking-tight whitespace-nowrap"
          style={{ color: 'var(--label)' }}
        >
          {t.brandTitle}
        </span>
      </div>

      {/* Source List Navigation Items (macOS System Settings Icon Tile + Solid Blue Active Row) */}
      <nav
        aria-label={t.toolbar.mainSectionsAria}
        className="flex-1 space-y-0.5 overflow-y-auto px-2.5 pt-1.5"
      >
        {navItems.map((item) => {
          const Icon = item.icon;
          const isSelected = activeSection === item.id;
          return (
            <button
              key={item.id}
              type="button"
              onClick={() => onSelectSection(item.id)}
              aria-current={isSelected ? 'page' : undefined}
              className="flex min-h-[30px] w-full items-center justify-between gap-2.5 rounded-[7px] px-2 py-1 text-left text-[13px] transition-colors duration-100"
              style={{
                backgroundColor: isSelected
                  ? 'var(--sys-blue-solid)'
                  : 'transparent',
                color: isSelected ? '#ffffff' : 'var(--label)',
                fontWeight: isSelected ? 500 : 400,
              }}
            >
              <span className="flex min-w-0 items-center gap-2.5">
                {/* Authentic macOS 20x20 Rounded-Square Colorful Setting Icon Tile */}
                <span
                  className="flex h-[20px] w-[20px] shrink-0 items-center justify-center rounded-[5px] text-white"
                  style={{
                    backgroundColor: isSelected
                      ? 'rgba(255, 255, 255, 0.22)'
                      : item.tileColor,
                    boxShadow: isSelected
                      ? 'none'
                      : 'inset 0 0.5px 0 rgba(255,255,255,0.28)',
                  }}
                  aria-hidden="true"
                >
                  <Icon className="h-3 w-3" />
                </span>
                <span className="truncate whitespace-nowrap">{item.label}</span>
              </span>

              {item.badgeText && (
                <span
                  className="font-mono-tabular shrink-0 text-[11px] whitespace-nowrap"
                  style={{
                    color: isSelected
                      ? 'rgba(255, 255, 255, 0.88)'
                      : item.id === 'doctor' && doctorWarnCount > 0
                      ? 'var(--sys-orange)'
                      : 'var(--label-2)',
                  }}
                >
                  {item.badgeText}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {/* Non-critical subsystem caption (no critical actions at sidebar bottom per sidebars.md) */}
      <div
        className="border-t px-4 py-2.5 text-[11px] leading-snug"
        style={{ borderColor: 'var(--separator)', color: 'var(--label-2)' }}
      >
        {t.sidebarFooter}
      </div>
    </aside>
  );
};
