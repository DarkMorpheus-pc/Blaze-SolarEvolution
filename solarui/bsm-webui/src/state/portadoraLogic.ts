import {
  AurPackageItem,
  BtrfsSnapshot,
  DoctorCheckItem,
  MacApplication,
  PortadoraState,
  VmResources,
} from '../types/portadora';

export function createInitialPortadoraState(): PortadoraState {
  const apps: MacApplication[] = [
    {
      id: 'finder',
      name: 'Finder',
      bundleId: 'com.apple.finder',
      category: 'system',
      iconKey: 'folder',
      isRunning: true,
      version: '15.2',
    },
    {
      id: 'safari',
      name: 'Safari',
      bundleId: 'com.apple.Safari',
      category: 'productivity',
      iconKey: 'compass',
      isRunning: false,
      version: '18.2',
    },
    {
      id: 'terminal',
      name: 'Terminal',
      bundleId: 'com.apple.Terminal',
      category: 'developer',
      iconKey: 'terminal',
      isRunning: false,
      version: '2.14',
    },
    {
      id: 'system-settings',
      name: 'System Settings',
      bundleId: 'com.apple.systempreferences',
      category: 'system',
      iconKey: 'sliders',
      isRunning: false,
      version: '15.2',
    },
    {
      id: 'activity-monitor',
      name: 'Activity Monitor',
      bundleId: 'com.apple.ActivityMonitor',
      category: 'system',
      iconKey: 'activity',
      isRunning: false,
      version: '10.14',
    },
    {
      id: 'console',
      name: 'Console',
      bundleId: 'com.apple.Console',
      category: 'developer',
      iconKey: 'scroll',
      isRunning: false,
      version: '1.1',
    },
    {
      id: 'disk-utility',
      name: 'Disk Utility',
      bundleId: 'com.apple.DiskUtility',
      category: 'system',
      iconKey: 'harddrive',
      isRunning: false,
      version: '22.7',
    },
    {
      id: 'calculator',
      name: 'Calculator',
      bundleId: 'com.apple.calculator',
      category: 'productivity',
      iconKey: 'calculator',
      isRunning: false,
      version: '11.0',
    },
    {
      id: 'xcode',
      name: 'Xcode',
      bundleId: 'com.apple.dt.Xcode',
      category: 'developer',
      iconKey: 'code',
      isRunning: false,
      version: '16.2',
    },
    {
      id: 'preview',
      name: 'Preview',
      bundleId: 'com.apple.Preview',
      category: 'productivity',
      iconKey: 'eye',
      isRunning: false,
      version: '11.0',
    },
    {
      id: 'notes',
      name: 'Notes',
      bundleId: 'com.apple.Notes',
      category: 'productivity',
      iconKey: 'filetext',
      isRunning: false,
      version: '4.11',
    },
    {
      id: 'textedit',
      name: 'TextEdit',
      bundleId: 'com.apple.TextEdit',
      category: 'productivity',
      iconKey: 'edit',
      isRunning: false,
      version: '1.19',
    },
    {
      id: 'keychain',
      name: 'Keychain Access',
      bundleId: 'com.apple.keychainaccess',
      category: 'system',
      iconKey: 'key',
      isRunning: false,
      version: '11.0',
    },
    {
      id: 'automator',
      name: 'Automator',
      bundleId: 'com.apple.Automator',
      category: 'developer',
      iconKey: 'cpu',
      isRunning: false,
      version: '2.10',
    },
    {
      id: 'shortcuts',
      name: 'Shortcuts',
      bundleId: 'com.apple.shortcuts',
      category: 'productivity',
      iconKey: 'layers',
      isRunning: false,
      version: '7.0',
    },
  ];

  const doctorChecks: DoctorCheckItem[] = [
    {
      id: 'arch',
      title: 'Mimari / Architecture',
      detail: 'x86_64 (KVM hızlandırmalı macOS misafiri destekleniyor)',
      severity: 'pass',
    },
    {
      id: 'kernel',
      title: 'Linux Çekirdeği (reims-vgpu >= 7.2)',
      detail: '7.3.8-300.fc45.x86_64 (>= 7.2 uyumlu)',
      severity: 'pass',
    },
    {
      id: 'kvm',
      title: 'KVM Donanım Sanallaştırması (/dev/kvm)',
      detail: '/dev/kvm okuma/yazma erişilebilir',
      severity: 'pass',
    },
    {
      id: 'udmabuf',
      title: 'Sıfır-Kopya GPU Belleği (/dev/udmabuf)',
      detail: '/dev/udmabuf okuma/yazma erişilebilir',
      severity: 'pass',
    },
    {
      id: 'vulkan',
      title: 'Vulkan 1.3+ GPU (Metal -> Vulkan)',
      detail:
        'Harici GPU hazır: Intel(R) UHD Graphics (CML GT2) (Vulkan 1.4.354, Mesa) · Quadro RTX 4000 (Vulkan 1.4.357, NVIDIA)',
      severity: 'pass',
    },
    {
      id: 'max_map_count',
      title: 'vm.max_map_count',
      detail: '2147483642',
      severity: 'pass',
    },
    {
      id: 'ram',
      title: 'Sistem Belleği (RAM)',
      detail: '62.4 GiB (16 vCPU)',
      severity: 'pass',
    },
    {
      id: 'storage',
      title: 'Depolama Alanı',
      detail: '351.5 GiB boş (Btrfs + nocow hazır, /home/user/.local/share/bsm)',
      severity: 'pass',
    },
    {
      id: 'lru_gen',
      title: 'Bellek Koruma (lru_gen min_ttl_ms)',
      detail:
        'Mevcut: 1000 ms — QEMU VM çalışırken boş RAM varken bile erken OOM riskini azaltmak için 0 önerilir',
      severity: 'warn',
      remediationLabel: '0 ms Uygula',
    },
  ];

  const aurPackages: AurPackageItem[] = [
    {
      id: 'reims-dkms',
      pkgName: 'reims-vgpu-dkms',
      installedVersion: '0.9.4-1',
      latestVersion: '0.9.4-1',
      description: 'Sıfır-kopya Metal -> Vulkan çekirdek modülü (udmabuf + syncobj)',
      repo: 'DKMS',
      synced: true,
    },
    {
      id: 'qemu-bsm',
      pkgName: 'qemu-system-x86-bsm',
      installedVersion: '9.2.0.bsm3-1',
      latestVersion: '9.2.0.bsm3-1',
      description: 'Apple SMC, reims-vgpu ve PipeWire ses yamalı QEMU derlemesi',
      repo: 'BSM-Repo',
      synced: true,
    },
    {
      id: 'wayland-bridge',
      pkgName: 'bsm-wayland-niri-bridge',
      installedVersion: '0.1.0-2',
      latestVersion: '0.1.1-1',
      description: 'Rootless macOS pencerelerini Wayland / Niri yüzeylerine bağlayan köprü',
      repo: 'AUR',
      synced: false,
    },
    {
      id: 'webdavd',
      pkgName: 'bsm-webdavd',
      installedVersion: '0.1.0-1',
      latestVersion: '0.1.0-1',
      description: '127.0.0.1 -> 10.0.2.2 düşük gecikmeli ev dizini dosya paylaşım servisi',
      repo: 'AUR',
      synced: true,
    },
  ];

  const snapshots: BtrfsSnapshot[] = [
    {
      id: 'snap-clean-boot',
      label: 'temiz-tahoe-kurulum',
      createdAt: '2026-12-18 21:14',
      sizeMib: 184,
      subvolume: '@bsm-default',
    },
  ];

  return {
    activeSection: 'general',
    vmName: 'bsm-default',
    vmState: 'running',
    displayMode: 'seamless',
    sshPort: 2222,
    vncPort: 5915,
    rssMib: 9652,
    resources: {
      vcpu: 8,
      ramMib: 8192,
      resolution: '1920x1080',
      gpuBackend: 'reims-vgpu (Vulkan)',
    },
    toolchain: {
      version: 'bsm-toolchain (2026-12-14.9260837)',
      installed: true,
      verifiedSha256: true,
      scriptPrepared: false,
      lastActionNote: 'SHA-256 imzası doğrulandı.',
    },
    setup: {
      percent: 55,
      stageLabel: 'VM hazır — ilk açılış ve macOS kurulumu bekleniyor',
      localImagePath: null,
      storageDir: '/home/user/.local/share/bsm',
      mediaMounted: true,
      adminPasswordUpdatedAt: null,
    },
    apps,
    desktopShortcutsSynced: 15,
    webdavEnabled: true,
    webdavGuestUrl: 'http://10.0.2.2',
    webdavHostBind: '127.0.0.1',
    webdavMappings: [
      {
        id: 'map-docs',
        guestPath: '/Documents',
        hostPath: '/home/user/Documents',
        enabled: true,
      },
      {
        id: 'map-downloads',
        guestPath: '/Downloads',
        hostPath: '/home/user/Downloads',
        enabled: true,
      },
      {
        id: 'map-desktop',
        guestPath: '/Desktop',
        hostPath: '/home/user/Desktop',
        enabled: true,
      },
      {
        id: 'map-belgeler',
        guestPath: '/Belgeler',
        hostPath: '/home/user/Belgeler',
        enabled: true,
      },
    ],
    snapshots,
    doctorOverall: 'Ready',
    selinuxMode: 'Enforcing',
    doctorChecks,
    aurPackages,
    statusMessage: 'Durum güncellendi.',
  };
}

export function transitionVmState(
  state: PortadoraState,
  action: 'start' | 'pause' | 'resume' | 'stop',
  locale: 'tr' | 'en' = 'tr'
): PortadoraState {
  const isEn = locale === 'en';
  if (action === 'start') {
    return {
      ...state,
      vmState: 'running',
      rssMib: Math.max(state.resources.ramMib + 1460, 4096),
      statusMessage: isEn
        ? `Virtual machine ${state.vmName} started.`
        : `${state.vmName} sanal makinesi başlatıldı.`,
    };
  }
  if (action === 'pause' && state.vmState === 'running') {
    return {
      ...state,
      vmState: 'paused',
      statusMessage: isEn
        ? `Runtime ${state.vmName} paused.`
        : `${state.vmName} çalışma zamanı duraklatıldı.`,
    };
  }
  if (action === 'resume' && state.vmState === 'paused') {
    return {
      ...state,
      vmState: 'running',
      statusMessage: isEn
        ? `Runtime ${state.vmName} resumed.`
        : `${state.vmName} çalışmaya devam ediyor.`,
    };
  }
  if (action === 'stop') {
    return {
      ...state,
      vmState: 'stopped',
      rssMib: 0,
      apps: state.apps.map((app) => ({ ...app, isRunning: false })),
      statusMessage: isEn
        ? `Virtual machine ${state.vmName} stopped safely.`
        : `${state.vmName} güvenli şekilde durduruldu.`,
    };
  }
  return state;
}

export function validateAndSaveResources(
  state: PortadoraState,
  draft: VmResources,
  locale: 'tr' | 'en' = 'tr'
): { ok: true; nextState: PortadoraState } | { ok: false; error: string } {
  const isEn = locale === 'en';
  if (!Number.isInteger(draft.vcpu) || draft.vcpu < 2 || draft.vcpu > 64) {
    return {
      ok: false,
      error: isEn
        ? 'vCPU count must be an integer between 2 and 64.'
        : 'vCPU değeri 2 ile 64 arasında tam sayı olmalıdır.',
    };
  }
  if (!Number.isInteger(draft.ramMib) || draft.ramMib < 4096 || draft.ramMib > 65536) {
    return {
      ok: false,
      error: isEn
        ? 'RAM allocation must be between 4096 MiB and 65536 MiB.'
        : 'RAM miktarı 4096 MiB ile 65536 MiB arasında olmalıdır.',
    };
  }

  return {
    ok: true,
    nextState: {
      ...state,
      resources: { ...draft },
      rssMib: state.vmState === 'stopped' ? 0 : draft.ramMib + 1460,
      statusMessage: isEn
        ? `Resource settings saved (${draft.vcpu} vCPU · ${draft.ramMib} MiB RAM).`
        : `Kaynak ayarları kaydedildi (${draft.vcpu} vCPU · ${draft.ramMib} MiB RAM).`,
    },
  };
}

export function getMaxPerformanceResources(current: VmResources): VmResources {
  return {
    ...current,
    vcpu: 16,
    ramMib: 16384,
    gpuBackend: 'reims-vgpu (Vulkan)',
  };
}

export function validateAdminPassword(
  password: string,
  locale: 'tr' | 'en' = 'tr'
): { ok: boolean; error?: string } {
  const isEn = locale === 'en';
  const trimmed = password.trim();
  if (trimmed.length === 0) {
    return {
      ok: false,
      error: isEn
        ? 'Please enter a new administrator password.'
        : 'Lütfen yeni yönetici parolasını girin.',
    };
  }
  if (trimmed.length < 6) {
    return {
      ok: false,
      error: isEn
        ? 'Administrator password must be at least 6 characters.'
        : 'Yönetici parolası en az 6 karakter olmalıdır.',
    };
  }
  return { ok: true };
}

export function filterApplications(
  apps: MacApplication[],
  query: string,
  filter: 'all' | 'running' | 'system' | 'developer'
): MacApplication[] {
  const q = query.trim().toLowerCase();
  return apps.filter((app) => {
    if (filter === 'running' && !app.isRunning) return false;
    if (filter === 'system' && app.category !== 'system') return false;
    if (filter === 'developer' && app.category !== 'developer') return false;
    if (!q) return true;
    return (
      app.name.toLowerCase().includes(q) || app.bundleId.toLowerCase().includes(q)
    );
  });
}

export function installMacPackage(
  state: PortadoraState,
  packageFileName: string,
  locale: 'tr' | 'en' = 'tr'
): { ok: true; nextState: PortadoraState } | { ok: false; error: string } {
  const isEn = locale === 'en';
  const clean = packageFileName.trim();
  if (!clean) {
    return {
      ok: false,
      error: isEn
        ? 'Please specify a .dmg, .pkg, or .zip package file name.'
        : 'Lütfen kurulacak .dmg, .pkg veya .zip paket adını belirtin.',
    };
  }
  if (!/\.(dmg|pkg|zip)$/i.test(clean)) {
    return {
      ok: false,
      error: isEn
        ? 'Only .dmg, .pkg, or .zip packages are supported.'
        : 'Yalnızca .dmg, .pkg veya .zip uzantılı paketler desteklenir.',
    };
  }

  const baseName = clean.replace(/\.(dmg|pkg|zip)$/i, '').trim();
  if (!baseName) {
    return {
      ok: false,
      error: isEn
        ? 'Please enter a valid application name.'
        : 'Geçerli bir uygulama adı girin.',
    };
  }

  const slug = baseName.toLowerCase().replace(/[^a-z0-9]+/g, '');
  const bundleId = `org.portadora.${slug || 'customapp'}`;
  if (state.apps.some((a) => a.bundleId.toLowerCase() === bundleId.toLowerCase())) {
    return {
      ok: false,
      error: isEn
        ? `${baseName} is already installed.`
        : `${baseName} zaten sistemde kurulu.`,
    };
  }

  const newApp: MacApplication = {
    id: `app-${Date.now()}-${slug}`,
    name: baseName,
    bundleId,
    category: 'productivity',
    iconKey: 'package',
    isRunning: false,
    version: '1.0',
  };

  return {
    ok: true,
    nextState: {
      ...state,
      apps: [newApp, ...state.apps],
      statusMessage: isEn
        ? `${baseName} installed (${state.apps.length + 1} macOS applications).`
        : `${baseName} paketi kuruldu (${state.apps.length + 1} macOS uygulaması).`,
    },
  };
}

export function createBtrfsSnapshot(
  state: PortadoraState,
  rawLabel: string,
  timestampLabel: string,
  locale: 'tr' | 'en' = 'tr'
): { ok: true; nextState: PortadoraState } | { ok: false; error: string } {
  const isEn = locale === 'en';
  const cleaned = rawLabel.trim();
  if (!cleaned) {
    return {
      ok: false,
      error: isEn
        ? 'Enter a snapshot label (e.g. pre-xcode).'
        : 'Anlık görüntü için bir etiket girin (ör. xcode-oncesi).',
    };
  }
  if (!/^[a-zA-Z0-9._-]+$/.test(cleaned)) {
    return {
      ok: false,
      error: isEn
        ? 'Label may only contain letters, digits, hyphens (-), underscores (_), and dots.'
        : 'Etiket yalnızca harf, rakam, tire (-), alt çizgi (_) ve nokta içerebilir.',
    };
  }
  if (state.snapshots.some((s) => s.label.toLowerCase() === cleaned.toLowerCase())) {
    return {
      ok: false,
      error: isEn
        ? `A snapshot labeled "${cleaned}" already exists.`
        : `"${cleaned}" etiketiyle bir anlık görüntü zaten mevcut.`,
    };
  }

  const snap: BtrfsSnapshot = {
    id: `snap-${Date.now()}`,
    label: cleaned,
    createdAt: timestampLabel,
    sizeMib: 64,
    subvolume: `@${state.vmName}`,
  };

  return {
    ok: true,
    nextState: {
      ...state,
      snapshots: [snap, ...state.snapshots],
      statusMessage: isEn
        ? `Btrfs CoW snapshot created: ${cleaned}`
        : `Btrfs CoW anlık görüntüsü alındı: ${cleaned}`,
    },
  };
}

export function remediateDoctorCheck(
  state: PortadoraState,
  checkId: string,
  locale: 'tr' | 'en' = 'tr'
): PortadoraState {
  const isEn = locale === 'en';
  const updatedChecks = state.doctorChecks.map((check) => {
    if (check.id !== checkId) return check;
    if (check.id === 'lru_gen') {
      return {
        ...check,
        severity: 'pass' as const,
        detail: isEn
          ? '0 ms (Early OOM protection active — sysctl vm.lru_gen.min_ttl_ms=0)'
          : '0 ms (Erken OOM koruması etkin — sysctl vm.lru_gen.min_ttl_ms=0)',
        remediationLabel: undefined,
      };
    }
    return { ...check, severity: 'pass' as const, remediationLabel: undefined };
  });

  return {
    ...state,
    doctorChecks: updatedChecks,
    statusMessage: isEn
      ? 'Kernel parameter vm.lru_gen.min_ttl_ms updated to 0.'
      : 'Çekirdek parametresi vm.lru_gen.min_ttl_ms=0 olarak güncellendi.',
  };
}
