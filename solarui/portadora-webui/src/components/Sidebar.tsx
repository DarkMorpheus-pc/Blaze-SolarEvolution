import React from 'react';
import {
  Activity,
  AppWindow,
  Compass,
  Cpu,
  FolderArchive,
  Gamepad2,
  Moon,
  Search,
  Sun,
  Terminal,
  X,
} from 'lucide-react';
import type { NavigationTab, StoreCategory } from '../types/portadora.ts';
import { STORE_CATEGORIES } from '../data/curatedPackages.ts';

interface SidebarProps {
  activeTab: NavigationTab;
  activeCategory: StoreCategory;
  searchInput: string;
  installedCount: number;
  cilDirectory: string;
  isDark: boolean;
  mobileOpen: boolean;
  onCloseMobile: () => void;
  onSearchInputChange: (val: string) => void;
  onSearchSubmit: (e: React.FormEvent) => void;
  onClearSearch: () => void;
  onSelectTab: (tab: NavigationTab) => void;
  onSelectCategory: (cat: StoreCategory) => void;
  onToggleTheme: () => void;
}

export const Sidebar: React.FC<SidebarProps> = ({
  activeTab,
  activeCategory,
  searchInput,
  installedCount,
  cilDirectory,
  isDark,
  mobileOpen,
  onCloseMobile,
  onSearchInputChange,
  onSearchSubmit,
  onClearSearch,
  onSelectTab,
  onSelectCategory,
  onToggleTheme,
}) => {
  const storeNav: Array<{ id: NavigationTab; label: string; icon: React.ReactNode }> = [
    { id: 'discover', label: 'Keşfet', icon: <Compass className="w-4 h-4" /> },
    { id: 'apps', label: 'Uygulamalar', icon: <AppWindow className="w-4 h-4" /> },
    { id: 'cli', label: 'Geliştirici & CLI', icon: <Terminal className="w-4 h-4" /> },
    { id: 'gaming', label: 'Oyun ve Grafik', icon: <Gamepad2 className="w-4 h-4" /> },
  ];

  const systemNav: Array<{
    id: NavigationTab;
    label: string;
    icon: React.ReactNode;
    count?: number;
  }> = [
    {
      id: 'installed',
      label: 'Kurulu Paketler',
      icon: <FolderArchive className="w-4 h-4" />,
      count: installedCount,
    },
    { id: 'doctor', label: 'Sistem Doktoru', icon: <Activity className="w-4 h-4" /> },
    { id: 'macos-bsm', label: 'Portadora macOS (BSM)', icon: <Cpu className="w-4 h-4" /> },
  ];

  const sidebarContent = (
    <div className="flex flex-col h-full bg-[#E9E6DF] dark:bg-[#1B1B1D] border-r border-[#DAD6CC] dark:border-[#2B2B2E] select-none">
      {/* Brand Header with Custom Transparent Portadora Package Logo */}
      <div className="px-4 pt-5 pb-4 flex items-center justify-between">
        <button
          type="button"
          onClick={() => {
            onSelectTab('discover');
            onSelectCategory('all');
            onCloseMobile();
          }}
          className="flex items-center gap-3 text-left group focus:outline-none"
        >
          <img
            src="/assets/portadora-logo.svg"
            alt="Portadora AUR Bridge Logosu"
            className="w-10 h-10 object-contain shrink-0 transition-transform duration-150 group-hover:scale-105"
          />
          <div>
            <div className="text-[15px] font-bold tracking-tight text-[#1D1D1F] dark:text-[#F2F2F5] leading-none">
              Portadora
            </div>
            <div className="text-[11px] text-[#6E6D68] dark:text-[#8E8E93] mt-1 leading-none">
              AUR Köprüsü · Fedora 45
            </div>
          </div>
        </button>

        <button
          type="button"
          onClick={onCloseMobile}
          aria-label="Kenar çubuğunu kapat"
          className="lg:hidden p-1.5 rounded-lg text-[#6E6D68] hover:text-[#1D1D1F] dark:text-[#8E8E93] dark:hover:text-[#F2F2F5]"
        >
          <X className="w-4 h-4" />
        </button>
      </div>

      {/* macOS App Store Style Warm Matte Search Input */}
      <div className="px-3.5 pb-4">
        <form onSubmit={onSearchSubmit} className="relative">
          <label htmlFor="portadora-sidebar-search" className="sr-only">
            AUR paketi ara
          </label>
          <Search className="w-3.5 h-3.5 text-[#7C7B75] dark:text-[#8E8E93] absolute left-3 top-1/2 -translate-y-1/2 pointer-events-none" />
          <input
            id="portadora-sidebar-search"
            type="text"
            value={searchInput}
            onChange={(e) => onSearchInputChange(e.target.value)}
            placeholder="AUR paketi ara..."
            className="w-full pl-8 pr-7 py-1.5 text-[12.5px] font-mono rounded-lg bg-[#DFDCD4] dark:bg-[#252528] text-[#1D1D1F] dark:text-[#EBEBF0] placeholder:font-sans placeholder:text-[#7C7B75] dark:placeholder:text-[#8E8E93] border border-[#CFCBC2] dark:border-[#343438] focus:outline-none focus:border-[#0A84FF]/70 transition-colors"
          />
          {searchInput && (
            <button
              type="button"
              onClick={onClearSearch}
              aria-label="Aramayı temizle"
              className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[#7C7B75] dark:text-[#8E8E93] hover:text-[#1D1D1F] dark:hover:text-[#F2F2F5]"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          )}
        </form>
      </div>

      {/* Primary Navigation */}
      <nav aria-label="Mağaza ve Sistem Gezintisi" className="flex-1 overflow-y-auto px-3 space-y-5">
        <div className="space-y-0.5">
          {storeNav.map((item) => {
            const active = activeTab === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => {
                  onSelectTab(item.id);
                  onCloseMobile();
                }}
                className={`w-full flex items-center gap-3 px-3 py-2 rounded-lg text-[13px] font-medium transition-colors whitespace-nowrap ${
                  active
                    ? 'bg-[#D8D4CA] dark:bg-[#303033] text-[#1D1D1F] dark:text-[#F2F2F5] font-semibold'
                    : 'text-[#3A3935] dark:text-[#D1D1D6] hover:bg-[#DFDCD3] dark:hover:bg-[#242427]'
                }`}
              >
                <span className="text-[#0066CC] dark:text-[#1E88FF] shrink-0">{item.icon}</span>
                <span>{item.label}</span>
              </button>
            );
          })}
        </div>

        {/* Portadora Isolation Modules */}
        <div>
          <div className="px-3 pb-1.5 text-[11px] font-semibold text-[#7C7B75] dark:text-[#8E8E93]">
            İzolasyon &amp; Sistem
          </div>
          <div className="space-y-0.5">
            {systemNav.map((item) => {
              const active = activeTab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => {
                    onSelectTab(item.id);
                    onCloseMobile();
                  }}
                  className={`w-full flex items-center justify-between gap-2 px-3 py-2 rounded-lg text-[13px] font-medium transition-colors whitespace-nowrap ${
                    active
                      ? 'bg-[#D8D4CA] dark:bg-[#303033] text-[#1D1D1F] dark:text-[#F2F2F5] font-semibold'
                      : 'text-[#3A3935] dark:text-[#D1D1D6] hover:bg-[#DFDCD3] dark:hover:bg-[#242427]'
                  }`}
                >
                  <span className="flex items-center gap-3 truncate">
                    <span className="text-[#0066CC] dark:text-[#1E88FF] shrink-0">
                      {item.icon}
                    </span>
                    <span className="truncate">{item.label}</span>
                  </span>
                  {typeof item.count === 'number' && (
                    <span className="text-xs font-mono tabular-nums text-[#7C7B75] dark:text-[#8E8E93]">
                      {item.count}
                    </span>
                  )}
                </button>
              );
            })}
          </div>
        </div>

        {/* App Store Categories */}
        <div>
          <div className="px-3 pb-1.5 text-[11px] font-semibold text-[#7C7B75] dark:text-[#8E8E93]">
            Kategoriler
          </div>
          <div className="space-y-0.5">
            {STORE_CATEGORIES.filter((c) => c.id !== 'all').map((cat) => {
              const isCatActive =
                (activeTab === 'discover' || activeTab === 'apps') && activeCategory === cat.id;
              return (
                <button
                  key={cat.id}
                  type="button"
                  onClick={() => {
                    onSelectTab('discover');
                    onSelectCategory(cat.id as StoreCategory);
                    onCloseMobile();
                  }}
                  className={`w-full text-left px-3 py-1.5 rounded-lg text-[13px] transition-colors whitespace-nowrap ${
                    isCatActive
                      ? 'bg-[#D8D4CA] dark:bg-[#303033] text-[#1D1D1F] dark:text-[#F2F2F5] font-semibold'
                      : 'text-[#4A4944] dark:text-[#AEAEB2] hover:text-[#1D1D1F] dark:hover:text-[#F2F2F5] hover:bg-[#DFDCD3] dark:hover:bg-[#242427]'
                  }`}
                >
                  {cat.label}
                </button>
              );
            })}
          </div>
        </div>
      </nav>

      {/* Footer Theme Switch & CIL Root Path */}
      <div className="p-3 border-t border-[#DAD6CC] dark:border-[#2B2B2E] space-y-2">
        <button
          type="button"
          onClick={onToggleTheme}
          className="w-full flex items-center justify-between px-3 py-2 rounded-lg text-xs font-medium text-[#3A3935] dark:text-[#D1D1D6] bg-[#DFDCD4] dark:bg-[#242427] border border-[#CFCBC2] dark:border-[#323236] hover:bg-[#D8D4CA] dark:hover:bg-[#2C2C30] transition-colors"
        >
          <span className="flex items-center gap-2">
            {isDark ? (
              <Moon className="w-3.5 h-3.5 text-[#5AC8FA]" />
            ) : (
              <Sun className="w-3.5 h-3.5 text-[#C97A10]" />
            )}
            <span>{isDark ? 'Koyu Görünüm' : 'Sıcak Açık Görünüm'}</span>
          </span>
          <span className="text-[11px] text-[#7C7B75] dark:text-[#8E8E93]">Değiştir</span>
        </button>
        <div
          title={cilDirectory}
          className="px-2 text-[11px] font-mono text-[#6E6D68] dark:text-[#8E8E93] truncate"
        >
          {cilDirectory}
        </div>
      </div>
    </div>
  );

  return (
    <>
      <aside className="hidden lg:block w-64 shrink-0 h-screen sticky top-0">
        {sidebarContent}
      </aside>

      {mobileOpen && (
        <div className="fixed inset-0 z-50 lg:hidden flex">
          <div
            className="fixed inset-0 bg-black/60 backdrop-blur-xs"
            onClick={onCloseMobile}
            aria-hidden="true"
          />
          <aside className="relative w-72 max-w-[85vw] h-full z-10">{sidebarContent}</aside>
        </div>
      )}
    </>
  );
};
