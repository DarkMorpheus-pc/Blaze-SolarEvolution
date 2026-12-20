import React, { useState } from 'react';
import {
  AppWindow,
  Cpu,
  HardDrive,
  Package,
  Search,
  Stethoscope,
  X,
} from 'lucide-react';
import { SectionId, VmRuntimeState } from '../types/portadora';

interface SidebarProps {
  collapsed: boolean;
  activeSection: SectionId;
  onSelectSection: (section: SectionId) => void;
  vmName: string;
  vmState: VmRuntimeState;
  appCount: number;
  doctorWarnCount: number;
  aurUpdatesCount: number;
}

interface NavItemConfig {
  id: SectionId;
  label: string;
  keywords: string;
  icon: React.ComponentType<{ className?: string }>;
  tileColor: string;
  badgeText?: string;
}

export const Sidebar: React.FC<SidebarProps> = ({
  collapsed,
  activeSection,
  onSelectSection,
  vmName,
  vmState,
  appCount,
  doctorWarnCount,
  aurUpdatesCount,
}) => {
  const [sidebarQuery, setSidebarQuery] = useState('');

  if (collapsed) return null;

  const navItems: NavItemConfig[] = [
    {
      id: 'general',
      label: 'Genel & Kurulum',
      keywords: 'vm ram cpu gpu reims-vgpu qemu kurulum parola tahoe',
      icon: Cpu,
      tileColor: 'var(--sys-blue)',
    },
    {
      id: 'apps',
      label: 'Uygulamalar',
      keywords: 'finder safari xcode dmg pkg zip wayland desktop',
      icon: AppWindow,
      tileColor: 'var(--sys-indigo)',
      badgeText: String(appCount),
    },
    {
      id: 'sharing',
      label: 'Paylaşım & Disk',
      keywords: 'webdav btrfs snapshot cow klasör dizin',
      icon: HardDrive,
      tileColor: 'var(--sys-cyan)',
    },
    {
      id: 'doctor',
      label: 'Doktor',
      keywords: 'kvm vulkan udmabuf selinux çekirdek bellek oom lru_gen',
      icon: Stethoscope,
      tileColor: 'var(--sys-green-tile)',
      badgeText: doctorWarnCount > 0 ? String(doctorWarnCount) : undefined,
    },
    {
      id: 'aur',
      label: 'AUR Köprüsü',
      keywords: 'paru dkms linux paket derleme arch repo',
      icon: Package,
      tileColor: 'var(--sys-orange-tile)',
      badgeText: aurUpdatesCount > 0 ? String(aurUpdatesCount) : undefined,
    },
  ];

  const q = sidebarQuery.trim().toLowerCase();
  const visibleItems = q
    ? navItems.filter(
        (item) =>
          item.label.toLowerCase().includes(q) ||
          item.keywords.toLowerCase().includes(q)
      )
    : navItems;

  const vmStatusLabel =
    vmState === 'running'
      ? 'Çalışıyor'
      : vmState === 'paused'
      ? 'Duraklatıldı'
      : 'Durduruldu';

  return (
    <aside
      aria-label="Sistem Ayarları kenar çubuğu"
      className="macos-sidebar hidden w-[236px] shrink-0 flex-col select-none lg:flex"
    >
      {/* Top macOS Window Controls (Standard Traffic Lights Spacer / Visual Anchor) */}
      <div className="flex h-[52px] items-center gap-2 px-4">
        <span
          aria-hidden="true"
          className="h-3 w-3 rounded-full"
          style={{
            backgroundColor: '#ff5f57',
            boxShadow: 'inset 0 0 0 0.5px rgba(0,0,0,0.2)',
          }}
        />
        <span
          aria-hidden="true"
          className="h-3 w-3 rounded-full"
          style={{
            backgroundColor: '#febc2e',
            boxShadow: 'inset 0 0 0 0.5px rgba(0,0,0,0.2)',
          }}
        />
        <span
          aria-hidden="true"
          className="h-3 w-3 rounded-full"
          style={{
            backgroundColor: '#28c840',
            boxShadow: 'inset 0 0 0 0.5px rgba(0,0,0,0.2)',
          }}
        />
      </div>

      {/* macOS System Settings Sidebar Search Field */}
      <div className="px-3 pb-2.5">
        <div className="relative flex items-center">
          <Search
            className="pointer-events-none absolute left-2.5 h-3.5 w-3.5"
            style={{ color: 'var(--label-2)' }}
            aria-hidden="true"
          />
          <input
            type="search"
            aria-label="Ayarlarda ara"
            placeholder="Ara"
            value={sidebarQuery}
            onChange={(e) => setSidebarQuery(e.target.value)}
            className="h-[28px] w-full rounded-[7px] pr-7 pl-7 text-[13px] outline-none"
            style={{
              backgroundColor: 'var(--sidebar-search-bg)',
              color: 'var(--label)',
              border: '1px solid var(--separator)',
            }}
          />
          {sidebarQuery && (
            <button
              type="button"
              onClick={() => setSidebarQuery('')}
              aria-label="Aramayı temizle"
              className="absolute right-1.5 flex h-5 w-5 items-center justify-center rounded-full"
              style={{ color: 'var(--label-2)' }}
            >
              <X className="h-3 w-3" aria-hidden="true" />
            </button>
          )}
        </div>
      </div>

      {/* Top Identity Row (Mirrors the Apple Account / Mac Host Header at top of macOS System Settings) */}
      <div className="px-2.5 pb-3">
        <button
          type="button"
          onClick={() => onSelectSection('general')}
          className="flex w-full items-center gap-2.5 rounded-[8px] px-2 py-2 text-left transition-colors"
          style={{
            backgroundColor: 'transparent',
          }}
        >
          <div
            className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full text-xs font-bold text-white shadow-xs"
            style={{
              background: 'linear-gradient(145deg, #1d8eff 0%, #5856d6 100%)',
            }}
            aria-hidden="true"
          >
            BSM
          </div>
          <div className="min-w-0 flex-1">
            <div
              className="truncate text-[13px] font-semibold leading-tight"
              style={{ color: 'var(--label)' }}
            >
              Portadora macOS
            </div>
            <div
              className="font-mono-tabular mt-0.5 truncate text-[11px] leading-tight"
              style={{ color: 'var(--label-2)' }}
            >
              {vmName} · {vmStatusLabel}
            </div>
          </div>
        </button>
      </div>

      {/* Source List Navigation Items (macOS System Settings Icon Tile + Solid Blue Active Row) */}
      <nav aria-label="Ana bölümler" className="flex-1 space-y-0.5 overflow-y-auto px-2.5">
        {visibleItems.length === 0 ? (
          <p className="px-2.5 py-4 text-xs" style={{ color: 'var(--label-2)' }}>
            Sonuç bulunamadı
          </p>
        ) : (
          visibleItems.map((item) => {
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
                  backgroundColor: isSelected ? 'var(--sys-blue-solid)' : 'transparent',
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
          })
        )}
      </nav>

      {/* Non-critical subsystem caption (no critical actions at sidebar bottom per sidebars.md) */}
      <div
        className="border-t px-4 py-2.5 text-[11px] leading-snug"
        style={{ borderColor: 'var(--separator)', color: 'var(--label-2)' }}
      >
        BSM v0.1.0 · KVM · reims-vgpu (Vulkan)
      </div>
    </aside>
  );
};
