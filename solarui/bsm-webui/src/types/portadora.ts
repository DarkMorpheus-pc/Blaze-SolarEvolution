export type SectionId = 'general' | 'apps' | 'sharing' | 'doctor' | 'aur';

export type VmRuntimeState = 'running' | 'paused' | 'stopped';

export type DisplayMode = 'seamless' | 'full_macos';

export interface VmResources {
  vcpu: number;
  ramMib: number;
  resolution: '1920x1080' | '2560x1440' | '2880x1800' | '3840x2160';
  gpuBackend: 'reims-vgpu (Vulkan)' | 'virtio-gpu (2D)' | 'VFIO Passthrough';
}

export interface ToolchainInfo {
  version: string;
  installed: boolean;
  verifiedSha256: boolean;
  scriptPrepared: boolean;
  lastActionNote: string;
}

export interface SetupProgressInfo {
  percent: number;
  stageLabel: string;
  localImagePath: string | null;
  storageDir: string;
  mediaMounted: boolean;
  adminPasswordUpdatedAt: string | null;
}

export type AppCategory = 'system' | 'developer' | 'productivity';

export interface MacApplication {
  id: string;
  name: string;
  bundleId: string;
  category: AppCategory;
  iconKey: string;
  isRunning: boolean;
  version: string;
}

export interface WebDavMapping {
  id: string;
  guestPath: string;
  hostPath: string;
  enabled: boolean;
}

export interface BtrfsSnapshot {
  id: string;
  label: string;
  createdAt: string;
  sizeMib: number;
  subvolume: string;
}

export type CheckSeverity = 'pass' | 'warn' | 'fail';

export interface DoctorCheckItem {
  id: string;
  title: string;
  detail: string;
  severity: CheckSeverity;
  remediationLabel?: string;
}

export interface AurPackageItem {
  id: string;
  pkgName: string;
  installedVersion: string;
  latestVersion: string;
  description: string;
  repo: 'AUR' | 'BSM-Repo' | 'DKMS';
  synced: boolean;
}

export interface PortadoraState {
  activeSection: SectionId;
  vmName: string;
  vmState: VmRuntimeState;
  displayMode: DisplayMode;
  sshPort: number;
  vncPort: number;
  rssMib: number;
  resources: VmResources;
  toolchain: ToolchainInfo;
  setup: SetupProgressInfo;
  apps: MacApplication[];
  desktopShortcutsSynced: number;
  webdavEnabled: boolean;
  webdavGuestUrl: string;
  webdavHostBind: string;
  webdavMappings: WebDavMapping[];
  snapshots: BtrfsSnapshot[];
  doctorOverall: string;
  selinuxMode: string;
  doctorChecks: DoctorCheckItem[];
  aurPackages: AurPackageItem[];
  statusMessage: string;
}
