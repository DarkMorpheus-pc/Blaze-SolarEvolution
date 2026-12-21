import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { Menu, Search } from 'lucide-react';
import type {
  AiAdvisorMode,
  AurPackageItem,
  DeterministicAuditReport,
  InstalledCilPackage,
  IsolationProfile,
  IsolationStrategy,
  NavigationTab,
  RpmVerificationInfo,
  StoreCategory,
  SystemDoctorReport,
} from './types/portadora.ts';
import { CURATED_AUR_PACKAGES, STORE_CATEGORIES } from './data/curatedPackages.ts';
import {
  bootstrapPortadora,
  fetchDoctorReportApi,
  fetchInstalledPackages,
  fetchStorefront,
  inspectAurPackage,
  runPortadoraAction,
  searchAurPackages,
} from './api/portadoraClient.ts';
import { Sidebar } from './components/Sidebar.tsx';
import { HeroCarousel } from './components/HeroCarousel.tsx';
import { CompactAppListSection, VisualShowcaseGrid } from './components/StorefrontBlocks.tsx';
import { PackageDetailView } from './components/PackageDetailView.tsx';
import {
  InstalledPackagesView,
  MacosBsmBridgeView,
  SystemDoctorView,
} from './components/SystemViews.tsx';

export default function App() {
  const [isDark, setIsDark] = useState<boolean>(true);
  const [cilDirectory, setCilDirectory] = useState<string>('~/.local/share/portadora');
  const [bootReady, setBootReady] = useState<boolean>(false);

  const [activeTab, setActiveTab] = useState<NavigationTab>('discover');
  const [activeCategory, setActiveCategory] = useState<StoreCategory>('all');
  const [mobileSidebarOpen, setMobileSidebarOpen] = useState(false);

  const [strategy, setStrategy] = useState<IsolationStrategy>('auto');
  const [profile, setProfile] = useState<IsolationProfile>('auto');
  const [aiMode, setAiMode] = useState<AiAdvisorMode>('off');

  const [catalog, setCatalog] = useState<AurPackageItem[]>(CURATED_AUR_PACKAGES);
  const [catalogLoading, setCatalogLoading] = useState<boolean>(true);

  const [searchInput, setSearchInput] = useState('');
  const [activeQuery, setActiveQuery] = useState('');
  const [searchResults, setSearchResults] = useState<AurPackageItem[] | null>(null);
  const [searchTotalCount, setSearchTotalCount] = useState<number>(0);
  const [searchWarning, setSearchWarning] = useState<string | null>(null);
  const [searchLoading, setSearchLoading] = useState<boolean>(false);
  const [directInspectName, setDirectInspectName] = useState('');

  const [selectedPkg, setSelectedPkg] = useState<AurPackageItem | null>(null);
  const [selectedAudit, setSelectedAudit] = useState<DeterministicAuditReport | null>(null);
  const [auditLoading, setAuditLoading] = useState<boolean>(false);
  const [auditError, setAuditError] = useState<string | null>(null);

  const [detailBusyAction, setDetailBusyAction] = useState<string | null>(null);
  const [detailNotice, setDetailNotice] = useState<{ kind: 'ok' | 'err'; text: string } | null>(null);

  const [installedPackages, setInstalledPackages] = useState<InstalledCilPackage[]>([]);
  const [installedLoading, setInstalledLoading] = useState<boolean>(false);
  const [installedBusyPkg, setInstalledBusyPkg] = useState<string | null>(null);
  const [installedBanner, setInstalledBanner] = useState<{ kind: 'ok' | 'err'; text: string } | null>(null);

  const [doctorReport, setDoctorReport] = useState<SystemDoctorReport | null>(null);
  const [doctorLoading, setDoctorLoading] = useState<boolean>(false);
  const [doctorError, setDoctorError] = useState<string | null>(null);

  const [bsmLaunching, setBsmLaunching] = useState<boolean>(false);
  const [bsmNotice, setBsmNotice] = useState<{ kind: 'ok' | 'err'; text: string } | null>(null);
  const inspectSeqRef = useRef<number>(0);

  useEffect(() => {
    const root = document.documentElement;
    if (isDark) {
      root.classList.add('dark');
    } else {
      root.classList.remove('dark');
    }
  }, [isDark]);

  const refreshInstalled = useCallback(async () => {
    setInstalledLoading(true);
    try {
      const items = await fetchInstalledPackages();
      setInstalledPackages(items);
    } catch {
      // Keep previous list on transient error
    } finally {
      setInstalledLoading(false);
    }
  }, []);

  // Bootstrap token, persisted theme, initial tab, real installed list, and high-res storefront
  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const boot = await bootstrapPortadora();
        if (cancelled) return;
        setIsDark(boot.theme === 'dark');
        setActiveTab(boot.initialTab);
        setCilDirectory(boot.cilDirectory);
        setBootReady(true);

        const [sfRes, instRes] = await Promise.allSettled([
          fetchStorefront(),
          fetchInstalledPackages(),
        ]);
        if (cancelled) return;
        if (sfRes.status === 'fulfilled' && sfRes.value.items.length > 0) {
          setCatalog(sfRes.value.items);
        }
        if (instRes.status === 'fulfilled') {
          setInstalledPackages(instRes.value);
        }
      } catch {
        // Offline / preview fallback
      } finally {
        if (!cancelled) setCatalogLoading(false);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, []);

  const handleToggleTheme = async () => {
    const next = !isDark;
    setIsDark(next);
    if (bootReady) {
      try {
        await runPortadoraAction('set_theme', { theme: next ? 'dark' : 'light' });
      } catch {
        // Non-fatal preference sync error
      }
    }
  };

  const fetchDoctorReport = useCallback(async () => {
    setDoctorLoading(true);
    setDoctorError(null);
    try {
      const data = await fetchDoctorReportApi();
      setDoctorReport(data);
    } catch (err) {
      setDoctorError(err instanceof Error ? err.message : 'Sistem doktoru çalıştırılamadı.');
    } finally {
      setDoctorLoading(false);
    }
  }, []);

  useEffect(() => {
    if (bootReady && activeTab === 'doctor' && !doctorReport && !doctorLoading && !doctorError) {
      fetchDoctorReport();
    }
  }, [bootReady, activeTab, doctorReport, doctorLoading, doctorError, fetchDoctorReport]);

  const runLivePackageInspection = useCallback(
    async (
      pkgOrName: AurPackageItem | string,
      strat = strategy,
      prof = profile,
      ai = aiMode
    ) => {
      const pkgName = typeof pkgOrName === 'string' ? pkgOrName.trim() : pkgOrName.name;
      if (!pkgName) return;

      const reqSeq = ++inspectSeqRef.current;
      setDetailNotice(null);
      setAuditError(null);
      if (typeof pkgOrName !== 'string') {
        setSelectedPkg(pkgOrName);
      } else {
        setSelectedPkg({
          name: pkgName,
          packageBase: pkgName,
          displayName: pkgName,
          version: '...',
          description: `${pkgName} için gerçek portadora deterministik denetimi çalıştırılıyor...`,
          url: `https://aur.archlinux.org/packages/${pkgName}`,
          votes: 0,
          popularity: 0,
          maintainer: 'aur',
          license: 'AUR',
          lastModified: Math.floor(Date.now() / 1000),
          outOfDate: null,
          category: 'productivity',
          accentHex: '#1C4E80',
          screenshots: [],
          depends: [],
          portabilityPreviewScore: 0,
        });
      }
      setSelectedAudit(null);
      setAuditLoading(true);

      try {
        const data = await inspectAurPackage(pkgName, strat, prof, ai);
        if (inspectSeqRef.current !== reqSeq) return;
        setSelectedPkg(data.package);
        setSelectedAudit(data.audit);
      } catch (err) {
        if (inspectSeqRef.current !== reqSeq) return;
        const msg = err instanceof Error ? err.message : 'Paket denetimi başarısız oldu';
        setAuditError(msg);
      } finally {
        if (inspectSeqRef.current === reqSeq) {
          setAuditLoading(false);
        }
      }
    },
    [strategy, profile, aiMode]
  );

  const executeSearch = async (queryText: string) => {
    const trimmed = queryText.trim();
    if (!trimmed) {
      setSearchResults(null);
      setActiveQuery('');
      setSearchWarning(null);
      return;
    }

    inspectSeqRef.current += 1;
    setSelectedPkg(null);
    setActiveTab('discover');
    setActiveQuery(trimmed);
    setSearchWarning(null);
    setSearchLoading(true);

    try {
      const data = await searchAurPackages(trimmed);
      setSearchResults(data.results);
      setSearchTotalCount(data.count);
      if (data.warning) setSearchWarning(data.warning);
    } catch (err) {
      const localFiltered = catalog.filter(
        (item) =>
          item.name.toLowerCase().includes(trimmed.toLowerCase()) ||
          item.displayName.toLowerCase().includes(trimmed.toLowerCase()) ||
          item.description.toLowerCase().includes(trimmed.toLowerCase())
      );
      setSearchResults(localFiltered);
      setSearchTotalCount(localFiltered.length);
      setSearchWarning(err instanceof Error ? err.message : 'Yerel vitrin sonuçları gösteriliyor');
    } finally {
      setSearchLoading(false);
    }
  };

  const handleInstallIsolated = async (
    pkg: AurPackageItem,
    audit: DeterministicAuditReport,
    allowNeedsReview: boolean
  ) => {
    if (audit.verdict === 'rejected') return;
    setDetailBusyAction('install');
    setDetailNotice(null);
    try {
      const res = await runPortadoraAction('install', {
        package: pkg.name,
        strategy,
        profile,
        ai: aiMode,
        allowNeedsReview,
        auditFingerprint: audit.auditFingerprint,
      });
      if (res.ok) {
        if (Array.isArray(res.installed)) {
          setInstalledPackages(res.installed);
        } else {
          await refreshInstalled();
        }
        setDetailNotice({
          kind: 'ok',
          text: res.message || `'${pkg.name}' rootless CIL katmanına kuruldu.`,
        });
      } else {
        setDetailNotice({
          kind: 'err',
          text: res.error || `'${pkg.name}' kurulumu başarısız oldu.`,
        });
      }
    } catch (err) {
      setDetailNotice({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Kurulum sırasında hata oluştu.',
      });
    } finally {
      setDetailBusyAction(null);
    }
  };

  const handleUninstallFromDetail = async (pkgName: string) => {
    setDetailBusyAction('remove');
    setDetailNotice(null);
    try {
      const res = await runPortadoraAction('remove', { package: pkgName, purgeData: false });
      if (res.ok) {
        if (Array.isArray(res.installed)) {
          setInstalledPackages(res.installed);
        } else {
          await refreshInstalled();
        }
        setDetailNotice({
          kind: 'ok',
          text: res.message || `'${pkgName}' kaldırıldı.`,
        });
      } else {
        setDetailNotice({
          kind: 'err',
          text: res.error || `'${pkgName}' kaldırılamadı.`,
        });
      }
    } catch (err) {
      setDetailNotice({
        kind: 'err',
        text: err instanceof Error ? err.message : `'${pkgName}' kaldırılamadı.`,
      });
    } finally {
      setDetailBusyAction(null);
    }
  };

  const handleEmitSpec = async (
    pkgName: string,
    allowUntrustedDraft: boolean
  ): Promise<{ spec: string; stage?: string } | null> => {
    setDetailBusyAction('emit_spec');
    setDetailNotice(null);
    try {
      const res = await runPortadoraAction('emit_spec', {
        package: pkgName,
        allowUntrustedDraft,
      });
      if (res.ok && res.spec) {
        return { spec: res.spec, stage: res.verification?.stage };
      }
      setDetailNotice({
        kind: 'err',
        text: res.error || 'RPM .spec üretilemedi.',
      });
      return null;
    } catch (err) {
      setDetailNotice({
        kind: 'err',
        text: err instanceof Error ? err.message : 'RPM .spec üretilemedi.',
      });
      return null;
    } finally {
      setDetailBusyAction(null);
    }
  };

  const handleBuildRpm = async (
    pkgName: string,
    audit: DeterministicAuditReport,
    allowNeedsReview: boolean
  ): Promise<RpmVerificationInfo | null> => {
    setDetailBusyAction('build_rpm');
    setDetailNotice(null);
    try {
      const res = await runPortadoraAction('build_rpm', {
        package: pkgName,
        profile,
        allowNeedsReview,
        auditFingerprint: audit.auditFingerprint,
      });
      if (res.ok && res.verification) {
        setDetailNotice({
          kind: 'ok',
          text: res.message || 'Fedora 45 RPM derlendi.',
        });
        return res.verification;
      }
      setDetailNotice({
        kind: 'err',
        text: res.error || 'Fedora 45 RPM derlenemedi.',
      });
      return null;
    } catch (err) {
      setDetailNotice({
        kind: 'err',
        text: err instanceof Error ? err.message : 'Fedora 45 RPM derlenemedi.',
      });
      return null;
    } finally {
      setDetailBusyAction(null);
    }
  };

  const handleRunInstalled = async (pkgName: string) => {
    setInstalledBusyPkg(pkgName);
    setInstalledBanner(null);
    try {
      const res = await runPortadoraAction('run', { package: pkgName });
      setInstalledBanner({
        kind: res.ok ? 'ok' : 'err',
        text: res.ok
          ? res.message || `'${pkgName}' başlatıldı.`
          : res.error || `'${pkgName}' çalıştırılamadı.`,
      });
    } catch (err) {
      setInstalledBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : `'${pkgName}' çalıştırılamadı.`,
      });
    } finally {
      setInstalledBusyPkg(null);
    }
  };

  const handleRollbackInstalled = async (pkgName: string) => {
    setInstalledBusyPkg(pkgName);
    setInstalledBanner(null);
    try {
      const res = await runPortadoraAction('rollback', { package: pkgName });
      if (res.ok && Array.isArray(res.installed)) {
        setInstalledPackages(res.installed);
      }
      setInstalledBanner({
        kind: res.ok ? 'ok' : 'err',
        text: res.ok
          ? res.message || `'${pkgName}' geri alındı.`
          : res.error || `'${pkgName}' geri alınamadı.`,
      });
    } catch (err) {
      setInstalledBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : `'${pkgName}' geri alınamadı.`,
      });
    } finally {
      setInstalledBusyPkg(null);
    }
  };

  const handleUninstallInstalled = async (pkgName: string, purgeData: boolean) => {
    setInstalledBusyPkg(pkgName);
    setInstalledBanner(null);
    try {
      const res = await runPortadoraAction('remove', { package: pkgName, purgeData });
      if (res.ok && Array.isArray(res.installed)) {
        setInstalledPackages(res.installed);
      } else if (res.ok) {
        await refreshInstalled();
      }
      setInstalledBanner({
        kind: res.ok ? 'ok' : 'err',
        text: res.ok
          ? res.message || `'${pkgName}' kaldırıldı.`
          : res.error || `'${pkgName}' kaldırılamadı.`,
      });
    } catch (err) {
      setInstalledBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : `'${pkgName}' kaldırılamadı.`,
      });
    } finally {
      setInstalledBusyPkg(null);
    }
  };

  const handleShowPermissions = async (
    pkgName: string
  ): Promise<Record<string, unknown> | null> => {
    setInstalledBusyPkg(pkgName);
    try {
      const res = await runPortadoraAction('permissions', { package: pkgName });
      if (res.ok && res.manifest) {
        return res.manifest;
      }
      setInstalledBanner({
        kind: 'err',
        text: res.error || 'İzin manifesti okunamadı.',
      });
      return null;
    } catch (err) {
      setInstalledBanner({
        kind: 'err',
        text: err instanceof Error ? err.message : 'İzin manifesti okunamadı.',
      });
      return null;
    } finally {
      setInstalledBusyPkg(null);
    }
  };

  const handleLaunchBsm = async () => {
    setBsmLaunching(true);
    setBsmNotice(null);
    try {
      const res = await runPortadoraAction('launch_bsm', {});
      setBsmNotice({
        kind: res.ok ? 'ok' : 'err',
        text: res.ok
          ? res.message || 'Portadora macOS (BSM) başlatıldı.'
          : res.error || 'BSM başlatılamadı.',
      });
    } catch (err) {
      setBsmNotice({
        kind: 'err',
        text: err instanceof Error ? err.message : 'BSM başlatılamadı.',
      });
    } finally {
      setBsmLaunching(false);
    }
  };

  const installedNames = useMemo(
    () => new Set(installedPackages.map((i) => i.name)),
    [installedPackages]
  );

  const featuredHeroPackages = useMemo(
    () => catalog.filter((p) => Boolean(p.featuredHeadline)),
    [catalog]
  );

  const filteredCatalog = useMemo(() => {
    let list = catalog;
    if (activeTab === 'apps') {
      list = catalog.filter((p) => !p.isCli && p.category !== 'system');
    } else if (activeTab === 'cli') {
      list = catalog.filter((p) => p.isCli || p.category === 'devtools');
    } else if (activeTab === 'gaming') {
      list = catalog.filter((p) => p.category === 'gaming' || p.category === 'multimedia');
    }

    if (activeCategory !== 'all' && (activeTab === 'discover' || activeTab === 'apps')) {
      list = list.filter((p) => p.category === activeCategory);
    }
    return list;
  }, [catalog, activeTab, activeCategory]);

  const visualShowcasePackages = useMemo(() => {
    const withGuiShots = filteredCatalog.filter(
      (p) => p.screenshots.length > 0 && p.name !== featuredHeroPackages[0]?.name
    );
    const remaining = filteredCatalog.filter(
      (p) => !withGuiShots.includes(p) && p.name !== featuredHeroPackages[0]?.name
    );
    return [...withGuiShots, ...remaining].slice(0, 6);
  }, [filteredCatalog, featuredHeroPackages]);

  const pageHeading = useMemo(() => {
    if (searchResults !== null) return `"${activeQuery}" için AUR Sonuçları`;
    if (activeTab === 'apps') return 'Uygulamalar';
    if (activeTab === 'cli') return 'Geliştirici & CLI Araçları';
    if (activeTab === 'gaming') return 'Oyun, 3B Tasarım & Stüdyo';
    if (activeCategory !== 'all') {
      return STORE_CATEGORIES.find((c) => c.id === activeCategory)?.label || 'Keşfet';
    }
    return 'Keşfet';
  }, [searchResults, activeQuery, activeTab, activeCategory]);

  return (
    <div className="min-h-screen flex bg-[#F3F1EC] dark:bg-[#131314] text-[#1D1D1F] dark:text-[#F2F2F5] overflow-x-clip">
      <Sidebar
        activeTab={activeTab}
        activeCategory={activeCategory}
        searchInput={searchInput}
        installedCount={installedPackages.length}
        cilDirectory={cilDirectory}
        isDark={isDark}
        mobileOpen={mobileSidebarOpen}
        onCloseMobile={() => setMobileSidebarOpen(false)}
        onSearchInputChange={setSearchInput}
        onSearchSubmit={(e) => {
          e.preventDefault();
          executeSearch(searchInput);
        }}
        onClearSearch={() => {
          setSearchInput('');
          setSearchResults(null);
          setActiveQuery('');
          setSearchWarning(null);
        }}
        onSelectTab={(tab) => {
          inspectSeqRef.current += 1;
          setActiveTab(tab);
          setSelectedPkg(null);
          if (tab !== 'discover') {
            setSearchResults(null);
            setActiveQuery('');
          }
          if (tab === 'installed') {
            refreshInstalled();
          }
        }}
        onSelectCategory={(cat) => {
          inspectSeqRef.current += 1;
          setActiveCategory(cat);
          setSelectedPkg(null);
          setSearchResults(null);
          setActiveQuery('');
        }}
        onToggleTheme={handleToggleTheme}
      />

      {/* Main Content Workspace */}
      <div className="flex-1 min-w-0 flex flex-col">
        {/* Warm Matte App Store Top Toolbar */}
        <header className="sticky top-0 z-30 bg-[#F3F1EC]/90 dark:bg-[#131314]/90 backdrop-blur-md border-b border-[#E2DFD7] dark:border-[#242427] px-4 sm:px-8 py-2.5">
          <div className="max-w-6xl mx-auto flex items-center justify-between gap-3">
            <div className="flex items-center gap-2.5 min-w-0">
              <button
                type="button"
                onClick={() => setMobileSidebarOpen(true)}
                aria-label="Gezinti menüsünü aç"
                className="lg:hidden p-2 -ml-1 rounded-lg text-[#4A4944] dark:text-[#D1D1D6] hover:bg-[#E3E0D8] dark:hover:bg-[#242427] shrink-0"
              >
                <Menu className="w-5 h-5" />
              </button>
              <div className="flex items-center gap-2 text-xs text-[#6E6D68] dark:text-[#8E8E93] truncate">
                <img
                  src="/assets/portadora-logo.png"
                  alt=""
                  aria-hidden="true"
                  className="w-5 h-5 object-contain shrink-0 lg:hidden"
                />
                <span className="font-medium text-[#3A3935] dark:text-[#D1D1D6] truncate">
                  Deterministik Güvenlik Kapısı
                </span>
                <span className="hidden xl:inline" aria-hidden="true">
                  ·
                </span>
                <span className="hidden xl:inline font-mono text-[#7C7B75] dark:text-[#7C7C80]">
                  Fedora 45 Rootless CIL
                </span>
              </div>
            </div>

            <div className="flex items-center gap-2 shrink-0">
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  if (directInspectName.trim()) {
                    runLivePackageInspection(directInspectName.trim());
                    setDirectInspectName('');
                  }
                }}
                className="hidden md:flex items-center gap-1.5"
              >
                <label htmlFor="direct-inspect-input" className="sr-only">
                  Doğrudan AUR paket adı denetle
                </label>
                <input
                  id="direct-inspect-input"
                  type="text"
                  value={directInspectName}
                  onChange={(e) => setDirectInspectName(e.target.value)}
                  placeholder="Paket adı (ör. gojq-bin)..."
                  className="w-40 px-3 py-1.5 text-xs font-mono rounded-lg bg-[#E6E3DB] dark:bg-[#202023] border border-[#D4D0C7] dark:border-[#2E2E32] text-[#1D1D1F] dark:text-[#EBEBF0] placeholder:font-sans placeholder:text-[#7C7B75] dark:placeholder:text-[#7C7C80] focus:outline-none focus:border-[#2997FF]/70"
                />
                <button
                  type="submit"
                  className="px-3 py-1.5 rounded-lg text-xs font-semibold bg-[#DFDCD3] dark:bg-[#252528] text-[#3A3935] dark:text-[#D1D1D6] border border-[#D2CEC4] dark:border-[#323236] hover:bg-[#D5D1C7] dark:hover:bg-[#2F2F33] transition-colors whitespace-nowrap shrink-0"
                >
                  Doğrudan Denetle
                </button>
              </form>

              <div className="flex items-center gap-1.5 shrink-0">
                <label htmlFor="strategy-select" className="sr-only">
                  İzolasyon Stratejisi
                </label>
                <select
                  id="strategy-select"
                  value={strategy}
                  onChange={(e) => {
                    const next = e.target.value as IsolationStrategy;
                    setStrategy(next);
                    if (selectedPkg) runLivePackageInspection(selectedPkg, next, profile, aiMode);
                  }}
                  className="min-w-[144px] px-2.5 py-1.5 rounded-lg text-xs font-medium bg-[#E6E3DB] dark:bg-[#202023] border border-[#D4D0C7] dark:border-[#2E2E32] text-[#3A3935] dark:text-[#D1D1D6] focus:outline-none focus:border-[#2997FF]/70 whitespace-nowrap shrink-0"
                >
                  <option value="auto">Strateji: Otomatik</option>
                  <option value="native">Strateji: Yerel İzole (bwrap)</option>
                  <option value="arch-oci">Strateji: Arch OCI (Podman)</option>
                </select>

                <label htmlFor="profile-select" className="sr-only">
                  İzolasyon Profili
                </label>
                <select
                  id="profile-select"
                  value={profile}
                  onChange={(e) => {
                    const next = e.target.value as IsolationProfile;
                    setProfile(next);
                    if (selectedPkg) runLivePackageInspection(selectedPkg, strategy, next, aiMode);
                  }}
                  className="hidden sm:block min-w-[138px] px-2.5 py-1.5 rounded-lg text-xs font-medium bg-[#E6E3DB] dark:bg-[#202023] border border-[#D4D0C7] dark:border-[#2E2E32] text-[#3A3935] dark:text-[#D1D1D6] focus:outline-none focus:border-[#2997FF]/70 whitespace-nowrap shrink-0"
                >
                  <option value="auto">Profil: Otomatik</option>
                  <option value="gui-standard">Profil: Masaüstü GUI</option>
                  <option value="cli-net">Profil: CLI + Ağ</option>
                  <option value="cli-strict">Profil: CLI Katı (Ağsız)</option>
                </select>

                <label htmlFor="ai-select" className="sr-only">
                  Blaze AI Danışmanı
                </label>
                <select
                  id="ai-select"
                  value={aiMode}
                  onChange={(e) => {
                    const next = e.target.value as AiAdvisorMode;
                    setAiMode(next);
                    if (selectedPkg) runLivePackageInspection(selectedPkg, strategy, profile, next);
                  }}
                  className="hidden 2xl:block px-2.5 py-1.5 rounded-lg text-xs font-medium bg-[#E6E3DB] dark:bg-[#202023] border border-[#D4D0C7] dark:border-[#2E2E32] text-[#3A3935] dark:text-[#D1D1D6] focus:outline-none focus:border-[#2997FF]/70 whitespace-nowrap shrink-0"
                >
                  <option value="off">AI: Kapalı</option>
                  <option value="assisted">AI: Yardımlı</option>
                  <option value="advanced">AI: Gelişmiş</option>
                </select>
              </div>
            </div>
          </div>
        </header>

        {/* Main Viewport Container */}
        <main className="flex-1 px-4 sm:px-8 py-6 sm:py-8">
          <div className="max-w-6xl mx-auto space-y-10">
            {selectedPkg ? (
              <PackageDetailView
                pkg={selectedPkg}
                audit={selectedAudit}
                auditLoading={auditLoading}
                auditError={auditError}
                isInstalled={installedNames.has(selectedPkg.name)}
                busyAction={detailBusyAction}
                actionNotice={detailNotice}
                strategy={strategy}
                profile={profile}
                onBack={() => {
                  inspectSeqRef.current += 1;
                  setSelectedPkg(null);
                  setAuditLoading(false);
                }}
                onReaudit={() => runLivePackageInspection(selectedPkg)}
                onInstall={handleInstallIsolated}
                onUninstall={handleUninstallFromDetail}
                onEmitSpec={handleEmitSpec}
                onBuildRpm={handleBuildRpm}
              />
            ) : activeTab === 'installed' ? (
              <InstalledPackagesView
                installed={installedPackages}
                cilDirectory={cilDirectory}
                loading={installedLoading}
                busyPkg={installedBusyPkg}
                statusBanner={installedBanner}
                onDismissBanner={() => setInstalledBanner(null)}
                onRefresh={refreshInstalled}
                onGoDiscover={() => setActiveTab('discover')}
                onRunPackage={handleRunInstalled}
                onRollbackPackage={handleRollbackInstalled}
                onUninstall={handleUninstallInstalled}
                onInspectInstalled={(pkgName) => {
                  const found = catalog.find((c) => c.name === pkgName) || pkgName;
                  runLivePackageInspection(found);
                }}
                onShowPermissions={handleShowPermissions}
              />
            ) : activeTab === 'doctor' ? (
              <SystemDoctorView
                report={doctorReport}
                loading={doctorLoading}
                error={doctorError}
                onRefresh={fetchDoctorReport}
              />
            ) : activeTab === 'macos-bsm' ? (
              <MacosBsmBridgeView
                onLaunchBsm={handleLaunchBsm}
                launching={bsmLaunching}
                launchNotice={bsmNotice}
              />
            ) : (
              <div className="space-y-10 animate-view-enter">
                <div className="space-y-4">
                  <div className="flex flex-wrap items-baseline justify-between gap-4">
                    <h1 className="text-3xl font-bold tracking-tight text-[#1D1D1F] dark:text-[#F2F2F5]">
                      {pageHeading}
                    </h1>
                    {searchResults !== null ? (
                      <div className="flex items-center gap-3 text-xs text-[#6E6D68] dark:text-[#8E8E93]">
                        <span className="tabular-nums">
                          {searchTotalCount} AUR paketi bulundu
                        </span>
                        <button
                          type="button"
                          onClick={() => {
                            setSearchResults(null);
                            setSearchInput('');
                            setActiveQuery('');
                            setSearchWarning(null);
                          }}
                          className="text-[#0066CC] dark:text-[#2997FF] font-semibold hover:underline"
                        >
                          Vitrine Dön
                        </button>
                      </div>
                    ) : (
                      <div className="text-xs text-[#6E6D68] dark:text-[#8E8E93]">
                        {catalogLoading
                          ? 'Yüksek çözünürlüklü ekran görüntüleri eşitleniyor...'
                          : 'Gerçek portadora CLI motoru bağlı · Rootless CIL aktif'}
                      </div>
                    )}
                  </div>

                  {searchWarning && (
                    <div className="px-3.5 py-2 rounded-lg bg-amber-500/10 border border-amber-500/20 text-xs text-amber-800 dark:text-[#FFD60A]">
                      {searchWarning}
                    </div>
                  )}

                  {/* Category Filter Strip */}
                  {(activeTab === 'discover' || activeTab === 'apps') && searchResults === null && (
                    <div
                      role="tablist"
                      aria-label="Uygulama kategorisi filtresi"
                      className="flex items-center gap-2 overflow-x-auto pb-1"
                    >
                      {STORE_CATEGORIES.map((cat) => {
                        const selected = activeCategory === cat.id;
                        return (
                          <button
                            key={cat.id}
                            type="button"
                            role="tab"
                            aria-selected={selected}
                            onClick={() => setActiveCategory(cat.id as StoreCategory)}
                            className={`px-4 py-1.5 rounded-lg text-xs font-semibold transition-colors whitespace-nowrap shrink-0 border ${
                              selected
                                ? 'bg-[#D6D2C8] text-[#1D1D1F] border-[#C4C0B5] dark:bg-[#303034] dark:text-[#F5F5F7] dark:border-[#424247]'
                                : 'bg-[#E7E4DC] dark:bg-[#1E1E21] text-[#5C5B57] dark:text-[#AEAEB2] border-[#D8D4CA] dark:border-[#2A2A2E] hover:bg-[#DFDCD3] dark:hover:bg-[#27272B] hover:text-[#1D1D1F] dark:hover:text-[#F2F2F5]'
                            }`}
                          >
                            {cat.label}
                          </button>
                        );
                      })}
                    </div>
                  )}
                </div>

                {searchResults !== null ? (
                  searchLoading ? (
                    <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-3 gap-6">
                      {[1, 2, 3, 4, 5, 6].map((n) => (
                        <div
                          key={n}
                          className="h-64 rounded-2xl bg-[#E5E2DA] dark:bg-[#1E1E21] animate-pulse"
                        />
                      ))}
                    </div>
                  ) : searchResults.length === 0 ? (
                    <div className="rounded-2xl border border-[#E2DFD7] dark:border-[#2A2A2E] bg-[#FAF8F4] dark:bg-[#1C1C1E] p-12 text-center space-y-3">
                      <Search className="w-8 h-8 text-[#8E8E93] mx-auto" />
                      <h2 className="text-base font-semibold text-[#1D1D1F] dark:text-[#F2F2F5]">
                        "{activeQuery}" ile eşleşen AUR paketi bulunamadı
                      </h2>
                      <p className="text-xs text-[#6E6D68] dark:text-[#8E8E93] max-w-md mx-auto">
                        Paket adını kontrol edin (ör. spotify, obs-studio, gojq-bin, ripgrep) veya
                        üst araç çubuğundan Doğrudan Denetle özelliğini kullanın.
                      </p>
                    </div>
                  ) : (
                    <div className="space-y-10">
                      <VisualShowcaseGrid
                        title="Görsel Önizlemeli Sonuçlar"
                        subtitle="Gerçek portadora AUR RPC v5 araması Flathub ve GitHub varlıklarıyla zenginleştirildi"
                        packages={searchResults.slice(0, 6)}
                        installedNames={installedNames}
                        onOpenPackage={(pkg) => runLivePackageInspection(pkg)}
                      />

                      {searchResults.length > 6 && (
                        <CompactAppListSection
                          title="Diğer Eşleşen AUR Paketleri"
                          packages={searchResults.slice(6)}
                          installedNames={installedNames}
                          onOpenPackage={(pkg) => runLivePackageInspection(pkg)}
                        />
                      )}
                    </div>
                  )
                ) : (
                  <>
                    {activeTab === 'discover' && activeCategory === 'all' && (
                      <HeroCarousel
                        featuredPackages={featuredHeroPackages}
                        installedNames={installedNames}
                        onOpenPackage={(pkg) => runLivePackageInspection(pkg)}
                      />
                    )}

                    <CompactAppListSection
                      title={
                        activeTab === 'cli'
                          ? 'Popüler İzole CLI & Geliştirici Paketleri'
                          : 'Elinden Düşmeyecek AUR Paketleri'
                      }
                      subtitle="Fedora 45 Rootless CIL katmanında deterministik güvenlik taramasına hazır popüler paketler"
                      packages={filteredCatalog.slice(0, 9)}
                      installedNames={installedNames}
                      onOpenPackage={(pkg) => runLivePackageInspection(pkg)}
                      onSeeAll={
                        activeTab === 'discover' && activeCategory === 'all'
                          ? () => setActiveTab('apps')
                          : undefined
                      }
                    />

                    <VisualShowcaseGrid
                      title="Yüksek Çözünürlüklü Vitrin"
                      subtitle="Otomatik çekilen yüksek çözünürlüklü uygulama ekran görüntüleri ve Retina ikonlar"
                      packages={visualShowcasePackages}
                      installedNames={installedNames}
                      onOpenPackage={(pkg) => runLivePackageInspection(pkg)}
                    />
                  </>
                )}
              </div>
            )}
          </div>
        </main>
      </div>
    </div>
  );
}
