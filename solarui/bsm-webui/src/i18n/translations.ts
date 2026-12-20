import { SectionId } from '../types/portadora';

export type Locale = 'tr' | 'en';

export interface TranslationDictionary {
  brandTitle: string;
  sidebarFooter: string;
  toolbar: {
    showSidebar: string;
    hideSidebar: string;
    backPane: string;
    forwardPane: string;
    switchToLight: string;
    switchToDark: string;
    lightLabel: string;
    darkLabel: string;
    mobileNavAria: string;
    sidebarAria: string;
    mainSectionsAria: string;
    languageSwitchAria: string;
    helpButtonAria: string;
    closeHelpAria: string;
    aboutSuffix: string;
  };
  sections: Record<
    SectionId,
    {
      navLabel: string;
      title: string;
      helpText: string;
    }
  >;
  vmStatus: {
    running: string;
    paused: string;
    stopped: string;
  };
  general: {
    runtimeHeading: string;
    rootlessNote: string;
    startBtn: string;
    resumeBtn: string;
    pauseBtn: string;
    stopBtnEllipsis: string;
    displaySessionTitle: string;
    displaySeamlessDesc: string;
    displayFullDesc: string;
    returnRootlessBtn: string;
    fullMacModeBtn: string;
    refreshBtn: string;
    refreshAria: string;
    toolchainHeading: string;
    prebuiltTitle: string;
    installToolchainBtn: string;
    patchedScriptTitle: string;
    scriptReadyDesc: string;
    scriptIdleDesc: string;
    prepareScriptBtn: string;
    tahoeHeading: string;
    progressAria: string;
    mediaMountedText: string;
    mediaEjectedText: string;
    ejectMediaBtn: string;
    startInstallBtn: string;
    vcpuLabel: string;
    ramLabel: string;
    resolutionLabel: string;
    gpuLabel: string;
    dirtyResourcesNote: string;
    cleanResourcesNote: string;
    maxPerfBtn: string;
    saveSettingsBtn: string;
    installImgLabel: string;
    autoRecoveryImg: string;
    selectLocalImgBtn: string;
    storageDirLabel: string;
    storageDirBtn: string;
    storageDirInputAria: string;
    cancelBtn: string;
    chooseBtn: string;
    adminPasswordLabel: string;
    adminPasswordPlaceholder: string;
    showPasswordAria: string;
    hidePasswordAria: string;
    updatePasswordBtn: string;
  };
  apps: {
    summary: (total: number, running: number, shortcuts: number) => string;
    syncShortcutsBtn: string;
    refreshBtn: string;
    refreshAria: string;
    installPkgBtnEllipsis: string;
    searchPlaceholder: string;
    searchAria: string;
    filterGroupAria: string;
    filters: {
      all: string;
      running: string;
      system: string;
      developer: string;
    };
    emptyTitle: string;
    emptySubtitle: string;
    resetFilterBtn: string;
    openSuffix: string;
    quitBtn: string;
    launchBtn: string;
    toggleAppAria: (name: string, isRunning: boolean) => string;
    sheetTitle: string;
    sheetSubtitle: string;
    pkgFileLabel: string;
    pkgPlaceholder: string;
    browseBtnEllipsis: string;
    cancelBtn: string;
    installSubmitBtn: string;
  };
  sharing: {
    webdavHeading: string;
    webdavTitle: string;
    webdavSubtitle: string;
    webdavSwitchAria: string;
    mappingSwitchAria: (path: string) => string;
    guestPathLabel: string;
    hostPathLabel: string;
    cancelBtn: string;
    addBtn: string;
    addMappingAria: string;
    mountedCount: (count: number) => string;
    btrfsHeading: string;
    recordsCount: (count: number) => string;
    snapshotInputAria: string;
    snapshotPlaceholder: string;
    takeSnapshotBtn: string;
    emptySnapshots: string;
    cowDiffLabel: string;
    restoreBtn: string;
    deleteBtnEllipsis: string;
    restoreAria: (label: string) => string;
    deleteAria: (label: string) => string;
  };
  doctor: {
    overallPrefix: string;
    passedLabel: string;
    warningsLabel: (count: number) => string;
    filterGroupAria: string;
    filterAll: (count: number) => string;
    filterWarn: (count: number) => string;
    rescanBtn: string;
    noWarningsTitle: string;
    noWarningsSubtitle: string;
    severity: {
      pass: string;
      warn: string;
      fail: string;
    };
    remediateLruBtn: string;
    checks: Record<
      string,
      {
        title: string;
        detailPass: string;
        detailWarn?: string;
      }
    >;
  };
  aur: {
    summaryPrefix: string;
    componentsLabel: string;
    updatesAvailable: (count: number) => string;
    allUpToDate: string;
    updateAllBtn: (count: number) => string;
    checkReposBtn: string;
    upToDateBadge: string;
    newVersionBadge: (ver: string) => string;
    installedLabel: string;
    latestLabel: string;
    rebuildBtn: string;
    upgradeBtn: string;
    cliHeading: string;
    copiedBtn: string;
    copyCmdBtn: string;
    packages: Record<string, string>;
  };
  alerts: {
    stopVmTitle: string;
    stopVmDesc: (vmName: string) => string;
    stopVmConfirm: string;
    deleteSnapTitle: string;
    deleteSnapDesc: (label: string) => string;
    deleteSnapConfirm: string;
    cancel: string;
  };
  messages: {
    initialReady: string;
    vmStarted: (vm: string) => string;
    vmPaused: (vm: string) => string;
    vmResumed: (vm: string) => string;
    vmStopped: (vm: string) => string;
    fullMacSwitched: string;
    seamlessSwitched: string;
    runtimeRefreshed: string;
    toolchainVerifiedNote: string;
    toolchainVerifiedStatus: string;
    toolchainInitialNote: string;
    scriptPreparedNote: string;
    scriptPreparedStatus: string;
    resourcesSaved: (vcpu: number, ram: number) => string;
    localImgMounted: (file: string) => string;
    storageUpdated: (dir: string) => string;
    stageWaiting: string;
    stageInstalling: (pct: number) => string;
    stageComplete: string;
    installStartedStatus: string;
    installCompletedStatus: string;
    mediaEjectedStatus: string;
    passwordUpdatedStatus: string;
    appLaunched: (name: string) => string;
    appClosed: (name: string) => string;
    shortcutsSynced: (count: number) => string;
    appsListed: (count: number) => string;
    pkgInstalled: (name: string, total: number) => string;
    webdavOn: string;
    webdavOff: string;
    mappingToggled: string;
    mappingAdded: (path: string) => string;
    snapshotCreated: (label: string) => string;
    snapshotRestored: (label: string) => string;
    snapshotDeleted: (label: string) => string;
    doctorCompleted: (pass: number, total: number) => string;
    lruRemediated: string;
    aurAllSynced: string;
    aurOneSynced: (pkg: string, ver: string) => string;
  };
  errors: {
    vcpuRange: string;
    ramRange: string;
    passwordEmpty: string;
    passwordShort: string;
    pkgEmpty: string;
    pkgExt: string;
    pkgInvalidName: string;
    pkgAlreadyInstalled: (name: string) => string;
    snapEmpty: string;
    snapInvalidChars: string;
    snapDuplicate: (label: string) => string;
    mappingSlash: string;
    mappingDuplicate: (path: string) => string;
  };
}

export const TRANSLATIONS: Record<Locale, TranslationDictionary> = {
  tr: {
    brandTitle: 'Portadora MacOS - BSM',
    sidebarFooter: 'BSM v0.1.0 · KVM · reims-vgpu (Vulkan)',
    toolbar: {
      showSidebar: 'Kenar çubuğunu göster',
      hideSidebar: 'Kenar çubuğunu gizle',
      backPane: 'Önceki panele dön',
      forwardPane: 'Sonraki panele ilerle',
      switchToLight: 'Açık görünüme geç',
      switchToDark: 'Koyu görünüme geç',
      lightLabel: 'Açık',
      darkLabel: 'Koyu',
      mobileNavAria: 'Mobil bölüm seçici',
      sidebarAria: 'Portadora kenar çubuğu',
      mainSectionsAria: 'Ana bölümler',
      languageSwitchAria: 'Uygulama dili',
      helpButtonAria: 'Yardım',
      closeHelpAria: 'Yardım balonunu kapat',
      aboutSuffix: 'Hakkında',
    },
    sections: {
      general: {
        navLabel: 'Genel & Kurulum',
        title: 'Genel & Kurulum',
        helpText:
          'KVM + reims-vgpu (Vulkan) sanal makinesini başlatır, vCPU/RAM sınırlarını düzenler ve macOS Tahoe kurtarma imajını yönetir. Kısayol: Alt+1.',
      },
      apps: {
        navLabel: 'Uygulamalar',
        title: 'Uygulamalar',
        helpText:
          'Misafir /Applications içindeki uygulamaları Wayland / Niri üzerinde ayrı pencereler halinde çalıştırır ve Linux .desktop kısayollarıyla eşitler. Kısayol: Alt+2.',
      },
      sharing: {
        navLabel: 'Paylaşım & Disk',
        title: 'Paylaşım & Disk',
        helpText:
          '127.0.0.1 üzerinden misafir http://10.0.2.2 adresine düşük gecikmeli WebDAV köprüsü kurar ve Btrfs alt birimlerinde CoW anlık görüntü alır. Kısayol: Alt+3.',
      },
      doctor: {
        navLabel: 'Doktor',
        title: 'Doktor',
        helpText:
          '/dev/kvm, /dev/udmabuf, Vulkan 1.3+ sürücüleri ve vm.lru_gen.min_ttl_ms erken OOM koruma parametrelerini denetler. Kısayol: Alt+4.',
      },
      aur: {
        navLabel: 'AUR Köprüsü',
        title: 'AUR Köprüsü',
        helpText:
          'reims-vgpu DKMS çekirdek modülü, yamalı QEMU ve Wayland/Niri pencere köprüsü paketlerinin sürüm durumunu izler. Kısayol: Alt+5.',
      },
    },
    vmStatus: {
      running: 'Çalışıyor',
      paused: 'Duraklatıldı',
      stopped: 'Durduruldu',
    },
    general: {
      runtimeHeading: 'macOS Çalışma Zamanı',
      rootlessNote: 'Rootless · Apple İkili İçermez',
      startBtn: 'Başlat',
      resumeBtn: 'Devam',
      pauseBtn: 'Duraklat',
      stopBtnEllipsis: 'Durdur…',
      displaySessionTitle: 'Görüntüleme Oturumu',
      displaySeamlessDesc: 'Wayland / Niri bütünleşik uygulama pencereleri',
      displayFullDesc: 'Tam masaüstü macOS oturumu',
      returnRootlessBtn: 'Rootless Moda Dön',
      fullMacModeBtn: 'Tam macOS Modu',
      refreshBtn: 'Yenile',
      refreshAria: 'Çalışma zamanı durumunu yenile',
      toolchainHeading: 'reims-vgpu & QEMU Linux Araç Zinciri',
      prebuiltTitle: 'Hazır İkili Araç Zinciri (SHA-256 Doğrulamalı)',
      installToolchainBtn: 'Hazır Toolchain Kur',
      patchedScriptTitle: 'Yamalı Kaynak Derleme Betiği',
      scriptReadyDesc: 'Betik hazır: ~/.local/share/bsm/build-toolchain.sh',
      scriptIdleDesc:
        'QEMU + reims-vgpu yamalarını yerel çekirdek için kaynaktan derler',
      prepareScriptBtn: 'Derleme Betiği Hazırla',
      tahoeHeading: 'macOS Tahoe Kurulumu & Donanım Kaynakları',
      progressAria: 'macOS Tahoe kurulum ilerlemesi',
      mediaMountedText: 'Kurulum diski bağlı (BaseSystem.dmg)',
      mediaEjectedText: 'Kurulum medyası çıkarıldı',
      ejectMediaBtn: 'Kurulum İmajını Çıkar',
      startInstallBtn: 'macOS Kurulumunu Başlat',
      vcpuLabel: 'Sanal İşlemci (vCPU)',
      ramLabel: 'Bellek — RAM (MiB)',
      resolutionLabel: 'Ekran Çözünürlüğü',
      gpuLabel: 'GPU Hızlandırma',
      dirtyResourcesNote: 'Kaydedilmemiş donanım değişiklikleri var.',
      cleanResourcesNote: 'Donanım kaynakları güncel.',
      maxPerfBtn: 'Maksimum Performans',
      saveSettingsBtn: 'Ayarları Kaydet',
      installImgLabel: 'Kurulum İmajı (.img)',
      autoRecoveryImg: 'Otomatik Apple Kurtarma İmajı',
      selectLocalImgBtn: 'Yerel .img Seç…',
      storageDirLabel: 'Depolama Klasörü',
      storageDirBtn: 'Depolama Klasörü…',
      storageDirInputAria: 'Depolama Klasörü Yolu',
      cancelBtn: 'Vazgeç',
      chooseBtn: 'Seç',
      adminPasswordLabel: 'macOS Yönetici Parolası',
      adminPasswordPlaceholder: 'Yönetici parolası…',
      showPasswordAria: 'Parolayı göster',
      hidePasswordAria: 'Parolayı gizle',
      updatePasswordBtn: 'Parolayı Güncelle',
    },
    apps: {
      summary: (total, running, shortcuts) =>
        `${total} uygulama · ${running} açık · ${shortcuts} .desktop kısayolu`,
      syncShortcutsBtn: 'Kısayolları Eşitle',
      refreshBtn: 'Yenile',
      refreshAria: 'Uygulama listesini yenile',
      installPkgBtnEllipsis: '.dmg / .pkg Kur…',
      searchPlaceholder: 'Uygulama ara',
      searchAria: 'Uygulama veya Bundle ID ara',
      filterGroupAria: 'Uygulama kategorisi filtresi',
      filters: {
        all: 'Tümü',
        running: 'Açık',
        system: 'Sistem',
        developer: 'Geliştirici',
      },
      emptyTitle: 'Eşleşen macOS uygulaması bulunamadı',
      emptySubtitle: 'Aramayı sıfırlayın veya yeni bir .dmg / .pkg paketi kurun.',
      resetFilterBtn: 'Filtreyi Sıfırla',
      openSuffix: '· Açık',
      quitBtn: 'Kapat',
      launchBtn: 'Başlat',
      toggleAppAria: (name, isRunning) =>
        `${name} uygulamasını ${isRunning ? 'kapat' : 'başlat'}`,
      sheetTitle: 'macOS Paketi Kur',
      sheetSubtitle:
        'Seçilen .dmg, .pkg veya .zip arşivi /Applications dizinine kurulur ve Wayland başlatıcısına eklenir.',
      pkgFileLabel: 'Paket Dosyası',
      pkgPlaceholder: 'Örn: Blender.dmg veya iTerm2.zip',
      browseBtnEllipsis: 'Gözat…',
      cancelBtn: 'Vazgeç',
      installSubmitBtn: 'Paketi Kur',
    },
    sharing: {
      webdavHeading: 'WebDAV Dosya Paylaşımı',
      webdavTitle: 'WebDAV Ev Dizini Paylaşımı',
      webdavSubtitle:
        'Misafir macOS ortamından Linux dizinlerine sıfır yapılandırmalı erişim',
      webdavSwitchAria: 'WebDAV dosya paylaşımını aç veya kapat',
      mappingSwitchAria: (path) => `${path} paylaşımını aç veya kapat`,
      guestPathLabel: 'macOS Misafir Yolu',
      hostPathLabel: 'Linux Ev Dizini Yolu',
      cancelBtn: 'Vazgeç',
      addBtn: 'Ekle',
      addMappingAria: 'Yeni paylaşım dizini ekle',
      mountedCount: (count) => `${count} dizin bağlı`,
      btrfsHeading: 'Btrfs Anlık Görüntü (CoW Snapshot)',
      recordsCount: (count) => `${count} kayıt`,
      snapshotInputAria: 'Btrfs anlık görüntü etiketi',
      snapshotPlaceholder: 'Etiket (ör. xcode-oncesi)',
      takeSnapshotBtn: 'Anlık Görüntü Al',
      emptySnapshots: 'Henüz kayıtlı bir Btrfs anlık görüntüsü bulunmuyor.',
      cowDiffLabel: 'CoW farkı',
      restoreBtn: 'Geri Yükle',
      deleteBtnEllipsis: 'Sil…',
      restoreAria: (label) => `${label} anlık görüntüsüne geri dön`,
      deleteAria: (label) => `${label} anlık görüntüsünü sil`,
    },
    doctor: {
      overallPrefix: 'Genel',
      passedLabel: 'başarılı',
      warningsLabel: (count) => ` · ${count} uyarı`,
      filterGroupAria: 'Doktor denetim filtresi',
      filterAll: (count) => `Tümü (${count})`,
      filterWarn: (count) => `Uyarılar (${count})`,
      rescanBtn: 'Taramayı Yenile',
      noWarningsTitle: 'Aktif uyarı bulunmuyor',
      noWarningsSubtitle:
        'Tüm çekirdek, KVM, Vulkan ve Btrfs denetimleri başarıyla geçti.',
      severity: {
        pass: 'Başarılı',
        warn: 'Uyarı',
        fail: 'Hata',
      },
      remediateLruBtn: '0 ms Uygula',
      checks: {
        arch: {
          title: 'Mimari / Architecture',
          detailPass: 'x86_64 (KVM hızlandırmalı macOS misafiri destekleniyor)',
        },
        kernel: {
          title: 'Linux Çekirdeği (reims-vgpu >= 7.2)',
          detailPass: '7.3.8-300.fc45.x86_64 (>= 7.2 uyumlu)',
        },
        kvm: {
          title: 'KVM Donanım Sanallaştırması (/dev/kvm)',
          detailPass: '/dev/kvm okuma/yazma erişilebilir',
        },
        udmabuf: {
          title: 'Sıfır-Kopya GPU Belleği (/dev/udmabuf)',
          detailPass: '/dev/udmabuf okuma/yazma erişilebilir',
        },
        vulkan: {
          title: 'Vulkan 1.3+ GPU (Metal -> Vulkan)',
          detailPass:
            'Harici GPU hazır: Intel(R) UHD Graphics (CML GT2) (Vulkan 1.4.354, Mesa) · Quadro RTX 4000 (Vulkan 1.4.357, NVIDIA)',
        },
        max_map_count: {
          title: 'vm.max_map_count',
          detailPass: '2147483642',
        },
        ram: {
          title: 'Sistem Belleği (RAM)',
          detailPass: '62.4 GiB (16 vCPU)',
        },
        storage: {
          title: 'Depolama Alanı',
          detailPass:
            '351.5 GiB boş (Btrfs + nocow hazır, /home/user/.local/share/bsm)',
        },
        lru_gen: {
          title: 'Bellek Koruma (lru_gen min_ttl_ms)',
          detailWarn:
            'Mevcut: 1000 ms — QEMU VM çalışırken boş RAM varken bile erken OOM riskini azaltmak için 0 önerilir',
          detailPass:
            '0 ms (Erken OOM koruması etkin — sysctl vm.lru_gen.min_ttl_ms=0)',
        },
      },
    },
    aur: {
      summaryPrefix: 'Linux paket köprüsü',
      componentsLabel: 'bileşen',
      updatesAvailable: (count) => `${count} güncelleme mevcut`,
      allUpToDate: 'tüm paketler güncel',
      updateAllBtn: (count) => `Paketleri Güncelle (${count})`,
      checkReposBtn: 'Depoları Denetle',
      upToDateBadge: 'Güncel',
      newVersionBadge: (ver) => `Yeni sürüm (${ver})`,
      installedLabel: 'Kurulu',
      latestLabel: 'Son',
      rebuildBtn: 'Yeniden Derle',
      upgradeBtn: 'Yükselt',
      cliHeading: 'Terminal Paket Eşitleme Komutu',
      copiedBtn: 'Kopyalandı',
      copyCmdBtn: 'Komutu Kopyala',
      packages: {
        'reims-dkms':
          'Sıfır-kopya Metal -> Vulkan çekirdek modülü (udmabuf + syncobj)',
        'qemu-bsm':
          'Apple SMC, reims-vgpu ve PipeWire ses yamalı QEMU derlemesi',
        'wayland-bridge':
          'Rootless macOS pencerelerini Wayland / Niri yüzeylerine bağlayan köprü',
        webdavd:
          '127.0.0.1 -> 10.0.2.2 düşük gecikmeli ev dizini dosya paylaşım servisi',
      },
    },
    alerts: {
      stopVmTitle: 'macOS Sanal Makinesi Durdurulsun mu?',
      stopVmDesc: (vmName) =>
        `${vmName} üzerindeki açık Wayland uygulama pencereleri kapatılacak ve oturum sonlandırılacak.`,
      stopVmConfirm: 'Durdur',
      deleteSnapTitle: 'Anlık Görüntü Silinsin mi?',
      deleteSnapDesc: (label) =>
        `"${label}" adlı Btrfs CoW anlık görüntüsü kalıcı olarak kaldırılacak. Bu işlem geri alınamaz.`,
      deleteSnapConfirm: 'Sil',
      cancel: 'Vazgeç',
    },
    messages: {
      initialReady: 'Durum güncellendi.',
      vmStarted: (vm) => `${vm} sanal makinesi başlatıldı.`,
      vmPaused: (vm) => `${vm} çalışma zamanı duraklatıldı.`,
      vmResumed: (vm) => `${vm} çalışmaya devam ediyor.`,
      vmStopped: (vm) => `${vm} güvenli şekilde durduruldu.`,
      fullMacSwitched: 'Tam macOS masaüstü oturumuna geçildi.',
      seamlessSwitched: 'Wayland / Niri bütünleşik pencere moduna dönüldü.',
      runtimeRefreshed: 'Çalışma zamanı telemetrisi güncellendi.',
      toolchainVerifiedNote:
        'Hazır toolchain yeniden doğrulandı (SHA-256 tamam).',
      toolchainVerifiedStatus:
        'bsm-toolchain SHA-256 imzası doğrulandı ve etkinleştirildi.',
      toolchainInitialNote: 'SHA-256 imzası doğrulandı.',
      scriptPreparedNote:
        'Derleme betiği ~/.local/share/bsm/build-toolchain.sh konumuna yazıldı.',
      scriptPreparedStatus: 'Yamalı kaynak derleme betiği hazırlandı.',
      resourcesSaved: (vcpu, ram) =>
        `Kaynak ayarları kaydedildi (${vcpu} vCPU · ${ram} MiB RAM).`,
      localImgMounted: (file) => `Yerel kurulum imajı bağlandı: ${file}`,
      storageUpdated: (dir) => `Depolama klasörü güncellendi: ${dir}`,
      stageWaiting: 'VM hazır — ilk açılış ve macOS kurulumu bekleniyor',
      stageInstalling: (pct) => `macOS Tahoe kurulumu devam ediyor (%${pct})`,
      stageComplete: 'macOS Tahoe kurulumu tamamlandı — kullanıma hazır',
      installStartedStatus: 'macOS Tahoe kurulum aşaması başlatıldı.',
      installCompletedStatus: 'macOS Tahoe kurulumu tamamlandı.',
      mediaEjectedStatus: 'Kurulum imajı sanal sürücüden çıkarıldı.',
      passwordUpdatedStatus:
        'macOS yönetici parolası güvenli şekilde güncellendi.',
      appLaunched: (name) => `${name} Wayland üzerinde başlatıldı.`,
      appClosed: (name) => `${name} kapatıldı.`,
      shortcutsSynced: (count) =>
        `${count} .desktop kısayolu yazıldı, 0 eski kayıt temizlendi.`,
      appsListed: (count) => `${count} macOS uygulaması listelendi.`,
      pkgInstalled: (name, total) =>
        `${name} paketi kuruldu (${total} macOS uygulaması).`,
      webdavOn: 'WebDAV dosya paylaşımı etkinleştirildi.',
      webdavOff: 'WebDAV dosya paylaşımı durduruldu.',
      mappingToggled: 'Paylaşım dizini durumu güncellendi.',
      mappingAdded: (path) => `Yeni WebDAV dizini eklendi: ${path}`,
      snapshotCreated: (label) => `Btrfs CoW anlık görüntüsü alındı: ${label}`,
      snapshotRestored: (label) =>
        `Alt birim "${label}" anlık görüntüsüne geri yüklendi.`,
      snapshotDeleted: (label) => `Btrfs anlık görüntüsü silindi: ${label}`,
      doctorCompleted: (pass, total) =>
        `Sistem doktoru taraması tamamlandı (${pass}/${total} başarılı).`,
      lruRemediated:
        'Çekirdek parametresi vm.lru_gen.min_ttl_ms=0 olarak güncellendi.',
      aurAllSynced: 'Tüm AUR ve BSM çekirdek paketleri eşitlendi.',
      aurOneSynced: (pkg, ver) => `${pkg} (${ver}) derlendi ve kuruldu.`,
    },
    errors: {
      vcpuRange: 'vCPU değeri 2 ile 64 arasında tam sayı olmalıdır.',
      ramRange: 'RAM miktarı 4096 MiB ile 65536 MiB arasında olmalıdır.',
      passwordEmpty: 'Lütfen yeni yönetici parolasını girin.',
      passwordShort: 'Yönetici parolası en az 6 karakter olmalıdır.',
      pkgEmpty: 'Lütfen kurulacak .dmg, .pkg veya .zip paket adını belirtin.',
      pkgExt: 'Yalnızca .dmg, .pkg veya .zip uzantılı paketler desteklenir.',
      pkgInvalidName: 'Geçerli bir uygulama adı girin.',
      pkgAlreadyInstalled: (name) => `${name} zaten sistemde kurulu.`,
      snapEmpty: 'Anlık görüntü için bir etiket girin (ör. xcode-oncesi).',
      snapInvalidChars:
        'Etiket yalnızca harf, rakam, tire (-), alt çizgi (_) ve nokta içerebilir.',
      snapDuplicate: (label) =>
        `"${label}" etiketiyle bir anlık görüntü zaten mevcut.`,
      mappingSlash: 'Misafir ve Linux yolları "/" ile başlamalıdır.',
      mappingDuplicate: (path) => `${path} misafir yolu zaten eşlenmiş.`,
    },
  },

  en: {
    brandTitle: 'Portadora MacOS - BSM',
    sidebarFooter: 'BSM v0.1.0 · KVM · reims-vgpu (Vulkan)',
    toolbar: {
      showSidebar: 'Show sidebar',
      hideSidebar: 'Hide sidebar',
      backPane: 'Go back',
      forwardPane: 'Go forward',
      switchToLight: 'Switch to Light appearance',
      switchToDark: 'Switch to Dark appearance',
      lightLabel: 'Light',
      darkLabel: 'Dark',
      mobileNavAria: 'Mobile section selector',
      sidebarAria: 'Portadora sidebar',
      mainSectionsAria: 'Main sections',
      languageSwitchAria: 'Application language',
      helpButtonAria: 'Help',
      closeHelpAria: 'Close help popover',
      aboutSuffix: 'Overview',
    },
    sections: {
      general: {
        navLabel: 'General & Setup',
        title: 'General & Setup',
        helpText:
          'Starts the KVM + reims-vgpu (Vulkan) virtual machine, configures vCPU/RAM limits, and manages macOS Tahoe recovery media. Shortcut: Alt+1.',
      },
      apps: {
        navLabel: 'Applications',
        title: 'Applications',
        helpText:
          'Runs guest /Applications as rootless Wayland / Niri windows and syncs launchers with Linux .desktop shortcuts. Shortcut: Alt+2.',
      },
      sharing: {
        navLabel: 'Sharing & Disk',
        title: 'Sharing & Disk',
        helpText:
          'Exposes low-latency host folders over 127.0.0.1 to guest http://10.0.2.2 via WebDAV and manages zero-copy Btrfs CoW snapshots. Shortcut: Alt+3.',
      },
      doctor: {
        navLabel: 'Doctor',
        title: 'Doctor',
        helpText:
          'Audits /dev/kvm, /dev/udmabuf, Vulkan 1.3+ drivers, and vm.lru_gen.min_ttl_ms early-OOM protection sysctls. Shortcut: Alt+4.',
      },
      aur: {
        navLabel: 'AUR Bridge',
        title: 'AUR Bridge',
        helpText:
          'Tracks build and version synchronization for reims-vgpu DKMS, patched QEMU, and Wayland/Niri bridge packages. Shortcut: Alt+5.',
      },
    },
    vmStatus: {
      running: 'Running',
      paused: 'Paused',
      stopped: 'Stopped',
    },
    general: {
      runtimeHeading: 'macOS Runtime',
      rootlessNote: 'Rootless · No Apple Binaries Included',
      startBtn: 'Start',
      resumeBtn: 'Resume',
      pauseBtn: 'Pause',
      stopBtnEllipsis: 'Stop…',
      displaySessionTitle: 'Display Session',
      displaySeamlessDesc: 'Seamless Wayland / Niri application windows',
      displayFullDesc: 'Full macOS desktop session',
      returnRootlessBtn: 'Return to Rootless Mode',
      fullMacModeBtn: 'Full macOS Mode',
      refreshBtn: 'Refresh',
      refreshAria: 'Refresh runtime telemetry',
      toolchainHeading: 'reims-vgpu & QEMU Linux Toolchain',
      prebuiltTitle: 'Prebuilt Binary Toolchain (SHA-256 Verified)',
      installToolchainBtn: 'Install Prebuilt Toolchain',
      patchedScriptTitle: 'Patched Source Build Script',
      scriptReadyDesc: 'Script ready: ~/.local/share/bsm/build-toolchain.sh',
      scriptIdleDesc:
        'Compiles QEMU + reims-vgpu patches from source for the local kernel',
      prepareScriptBtn: 'Prepare Build Script',
      tahoeHeading: 'macOS Tahoe Setup & Hardware Resources',
      progressAria: 'macOS Tahoe installation progress',
      mediaMountedText: 'Installation media mounted (BaseSystem.dmg)',
      mediaEjectedText: 'Installation media ejected',
      ejectMediaBtn: 'Eject Install Media',
      startInstallBtn: 'Start macOS Installation',
      vcpuLabel: 'Virtual CPUs (vCPU)',
      ramLabel: 'Memory — RAM (MiB)',
      resolutionLabel: 'Display Resolution',
      gpuLabel: 'GPU Acceleration',
      dirtyResourcesNote: 'Unsaved hardware configuration changes.',
      cleanResourcesNote: 'Hardware resources are up to date.',
      maxPerfBtn: 'Max Performance',
      saveSettingsBtn: 'Save Settings',
      installImgLabel: 'Installer Image (.img)',
      autoRecoveryImg: 'Automatic Apple Recovery Image',
      selectLocalImgBtn: 'Choose Local .img…',
      storageDirLabel: 'Storage Directory',
      storageDirBtn: 'Storage Folder…',
      storageDirInputAria: 'Storage Folder Path',
      cancelBtn: 'Cancel',
      chooseBtn: 'Choose',
      adminPasswordLabel: 'macOS Admin Password',
      adminPasswordPlaceholder: 'Admin password…',
      showPasswordAria: 'Show password',
      hidePasswordAria: 'Hide password',
      updatePasswordBtn: 'Update Password',
    },
    apps: {
      summary: (total, running, shortcuts) =>
        `${total} apps · ${running} running · ${shortcuts} .desktop shortcuts`,
      syncShortcutsBtn: 'Sync Shortcuts',
      refreshBtn: 'Refresh',
      refreshAria: 'Refresh application list',
      installPkgBtnEllipsis: 'Install .dmg / .pkg…',
      searchPlaceholder: 'Search apps',
      searchAria: 'Search application or Bundle ID',
      filterGroupAria: 'Application category filter',
      filters: {
        all: 'All',
        running: 'Running',
        system: 'System',
        developer: 'Developer',
      },
      emptyTitle: 'No matching macOS applications',
      emptySubtitle:
        'Clear your search filter or install a new .dmg / .pkg archive.',
      resetFilterBtn: 'Reset Filter',
      openSuffix: '· Running',
      quitBtn: 'Quit',
      launchBtn: 'Launch',
      toggleAppAria: (name, isRunning) =>
        `${isRunning ? 'Quit' : 'Launch'} ${name}`,
      sheetTitle: 'Install macOS Package',
      sheetSubtitle:
        'Installs the selected .dmg, .pkg, or .zip archive into /Applications and registers a Wayland launcher.',
      pkgFileLabel: 'Package File',
      pkgPlaceholder: 'e.g. Blender.dmg or iTerm2.zip',
      browseBtnEllipsis: 'Browse…',
      cancelBtn: 'Cancel',
      installSubmitBtn: 'Install Package',
    },
    sharing: {
      webdavHeading: 'WebDAV File Sharing',
      webdavTitle: 'WebDAV Home Directory Sharing',
      webdavSubtitle:
        'Zero-configuration host directory access from the macOS guest',
      webdavSwitchAria: 'Toggle WebDAV file sharing',
      mappingSwitchAria: (path) => `Toggle ${path} directory sharing`,
      guestPathLabel: 'macOS Guest Path',
      hostPathLabel: 'Linux Host Path',
      cancelBtn: 'Cancel',
      addBtn: 'Add',
      addMappingAria: 'Add new shared directory mapping',
      mountedCount: (count) => `${count} folders mounted`,
      btrfsHeading: 'Btrfs Instant Snapshot (CoW)',
      recordsCount: (count) => `${count} snapshots`,
      snapshotInputAria: 'Btrfs snapshot label',
      snapshotPlaceholder: 'Label (e.g. pre-xcode)',
      takeSnapshotBtn: 'Take Snapshot',
      emptySnapshots: 'No Btrfs CoW snapshots recorded yet.',
      cowDiffLabel: 'CoW delta',
      restoreBtn: 'Restore',
      deleteBtnEllipsis: 'Delete…',
      restoreAria: (label) => `Restore snapshot ${label}`,
      deleteAria: (label) => `Delete snapshot ${label}`,
    },
    doctor: {
      overallPrefix: 'Overall',
      passedLabel: 'passed',
      warningsLabel: (count) => ` · ${count} warning${count > 1 ? 's' : ''}`,
      filterGroupAria: 'Doctor check filter',
      filterAll: (count) => `All (${count})`,
      filterWarn: (count) => `Warnings (${count})`,
      rescanBtn: 'Rescan System',
      noWarningsTitle: 'No active warnings',
      noWarningsSubtitle:
        'All kernel, KVM, Vulkan, and Btrfs diagnostics passed.',
      severity: {
        pass: 'Pass',
        warn: 'Warning',
        fail: 'Fail',
      },
      remediateLruBtn: 'Apply 0 ms',
      checks: {
        arch: {
          title: 'System Architecture',
          detailPass: 'x86_64 (KVM-accelerated macOS guest supported)',
        },
        kernel: {
          title: 'Linux Kernel (reims-vgpu >= 7.2)',
          detailPass: '7.3.8-300.fc45.x86_64 (>= 7.2 compatible)',
        },
        kvm: {
          title: 'KVM Hardware Virtualization (/dev/kvm)',
          detailPass: '/dev/kvm read/write accessible',
        },
        udmabuf: {
          title: 'Zero-Copy GPU Memory (/dev/udmabuf)',
          detailPass: '/dev/udmabuf read/write accessible',
        },
        vulkan: {
          title: 'Vulkan 1.3+ GPU (Metal -> Vulkan)',
          detailPass:
            'Discrete GPU ready: Intel(R) UHD Graphics (CML GT2) (Vulkan 1.4.354, Mesa) · Quadro RTX 4000 (Vulkan 1.4.357, NVIDIA)',
        },
        max_map_count: {
          title: 'vm.max_map_count',
          detailPass: '2147483642',
        },
        ram: {
          title: 'System Memory (RAM)',
          detailPass: '62.4 GiB (16 vCPU)',
        },
        storage: {
          title: 'Storage Space',
          detailPass:
            '351.5 GiB free (Btrfs + nocow ready, /home/user/.local/share/bsm)',
        },
        lru_gen: {
          title: 'Memory Protection (lru_gen min_ttl_ms)',
          detailWarn:
            'Current: 1000 ms — 0 ms is recommended to prevent premature OOM kills while QEMU VM runs with free RAM',
          detailPass:
            '0 ms (Early OOM protection active — sysctl vm.lru_gen.min_ttl_ms=0)',
        },
      },
    },
    aur: {
      summaryPrefix: 'Linux package bridge',
      componentsLabel: 'components',
      updatesAvailable: (count) =>
        `${count} update${count > 1 ? 's' : ''} available`,
      allUpToDate: 'all packages up to date',
      updateAllBtn: (count) => `Update Packages (${count})`,
      checkReposBtn: 'Check Repositories',
      upToDateBadge: 'Up to Date',
      newVersionBadge: (ver) => `Update (${ver})`,
      installedLabel: 'Installed',
      latestLabel: 'Latest',
      rebuildBtn: 'Rebuild',
      upgradeBtn: 'Upgrade',
      cliHeading: 'Terminal Package Sync Command',
      copiedBtn: 'Copied',
      copyCmdBtn: 'Copy Command',
      packages: {
        'reims-dkms':
          'Zero-copy Metal -> Vulkan kernel module (udmabuf + syncobj)',
        'qemu-bsm':
          'QEMU build patched with Apple SMC, reims-vgpu, and PipeWire audio',
        'wayland-bridge':
          'Bridge binding rootless macOS windows onto Wayland / Niri surfaces',
        webdavd:
          'Low-latency 127.0.0.1 -> 10.0.2.2 home directory file sharing daemon',
      },
    },
    alerts: {
      stopVmTitle: 'Stop macOS Virtual Machine?',
      stopVmDesc: (vmName) =>
        `Open Wayland application windows running on ${vmName} will close and the guest session will terminate.`,
      stopVmConfirm: 'Stop',
      deleteSnapTitle: 'Delete Btrfs Snapshot?',
      deleteSnapDesc: (label) =>
        `The Btrfs CoW snapshot "${label}" will be permanently removed. This action cannot be undone.`,
      deleteSnapConfirm: 'Delete',
      cancel: 'Cancel',
    },
    messages: {
      initialReady: 'Status updated.',
      vmStarted: (vm) => `Virtual machine ${vm} started.`,
      vmPaused: (vm) => `Runtime ${vm} paused.`,
      vmResumed: (vm) => `Runtime ${vm} resumed.`,
      vmStopped: (vm) => `Virtual machine ${vm} stopped safely.`,
      fullMacSwitched: 'Switched to full macOS desktop session.',
      seamlessSwitched: 'Returned to seamless Wayland / Niri window mode.',
      runtimeRefreshed: 'Runtime telemetry refreshed.',
      toolchainVerifiedNote:
        'Prebuilt toolchain re-verified (SHA-256 valid).',
      toolchainVerifiedStatus:
        'bsm-toolchain SHA-256 signature verified and enabled.',
      toolchainInitialNote: 'SHA-256 signature verified.',
      scriptPreparedNote:
        'Build script written to ~/.local/share/bsm/build-toolchain.sh.',
      scriptPreparedStatus: 'Patched source build script prepared.',
      resourcesSaved: (vcpu, ram) =>
        `Resource settings saved (${vcpu} vCPU · ${ram} MiB RAM).`,
      localImgMounted: (file) => `Local installer image mounted: ${file}`,
      storageUpdated: (dir) => `Storage directory updated: ${dir}`,
      stageWaiting: 'VM ready — awaiting first boot and macOS installation',
      stageInstalling: (pct) =>
        `macOS Tahoe installation in progress (${pct}%)`,
      stageComplete: 'macOS Tahoe installation complete — ready to use',
      installStartedStatus: 'macOS Tahoe installation stage started.',
      installCompletedStatus: 'macOS Tahoe installation completed.',
      mediaEjectedStatus: 'Installation image ejected from virtual drive.',
      passwordUpdatedStatus: 'macOS administrator password updated securely.',
      appLaunched: (name) => `${name} launched on Wayland.`,
      appClosed: (name) => `${name} closed.`,
      shortcutsSynced: (count) =>
        `${count} .desktop shortcuts written, 0 stale entries removed.`,
      appsListed: (count) => `${count} macOS applications listed.`,
      pkgInstalled: (name, total) =>
        `${name} installed (${total} macOS applications).`,
      webdavOn: 'WebDAV file sharing enabled.',
      webdavOff: 'WebDAV file sharing stopped.',
      mappingToggled: 'Shared directory state updated.',
      mappingAdded: (path) => `Added new WebDAV mapping: ${path}`,
      snapshotCreated: (label) => `Btrfs CoW snapshot created: ${label}`,
      snapshotRestored: (label) => `Subvolume restored to snapshot "${label}".`,
      snapshotDeleted: (label) => `Btrfs snapshot deleted: ${label}`,
      doctorCompleted: (pass, total) =>
        `System Doctor scan finished (${pass}/${total} passed).`,
      lruRemediated: 'Kernel parameter vm.lru_gen.min_ttl_ms updated to 0.',
      aurAllSynced: 'All AUR and BSM kernel packages synchronized.',
      aurOneSynced: (pkg, ver) => `${pkg} (${ver}) built and installed.`,
    },
    errors: {
      vcpuRange: 'vCPU count must be an integer between 2 and 64.',
      ramRange: 'RAM allocation must be between 4096 MiB and 65536 MiB.',
      passwordEmpty: 'Please enter a new administrator password.',
      passwordShort: 'Administrator password must be at least 6 characters.',
      pkgEmpty: 'Please specify a .dmg, .pkg, or .zip package file name.',
      pkgExt: 'Only .dmg, .pkg, or .zip packages are supported.',
      pkgInvalidName: 'Please enter a valid application name.',
      pkgAlreadyInstalled: (name) => `${name} is already installed.`,
      snapEmpty: 'Enter a snapshot label (e.g. pre-xcode).',
      snapInvalidChars:
        'Label may only contain letters, digits, hyphens (-), underscores (_), and dots.',
      snapDuplicate: (label) =>
        `A snapshot labeled "${label}" already exists.`,
      mappingSlash: 'Guest and Linux paths must start with "/".',
      mappingDuplicate: (path) => `Guest path ${path} is already mapped.`,
    },
  },
};
