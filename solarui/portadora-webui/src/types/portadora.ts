export type IsolationStrategy = 'auto' | 'native' | 'arch-oci';
export type IsolationProfile = 'auto' | 'gui-standard' | 'cli-net' | 'cli-strict';
export type AiAdvisorMode = 'off' | 'assisted' | 'advanced';

export type StoreCategory =
  | 'all'
  | 'productivity'
  | 'devtools'
  | 'multimedia'
  | 'gaming'
  | 'system'
  | 'security';

export type NavigationTab =
  | 'discover'
  | 'apps'
  | 'cli'
  | 'gaming'
  | 'installed'
  | 'doctor'
  | 'macos-bsm';

export interface HighResScreenshot {
  id: string;
  highResUrl: string;
  previewUrl: string;
  width: number;
  height: number;
  resolutionTier: string;
  caption?: string;
}

export interface DependencyMapping {
  archDep: string;
  fedora45Pkg: string;
  status: 'mapped' | 'cil-bundled' | 'host-kernel';
  note: string;
}

export interface SecurityFinding {
  id: string;
  rule: string;
  severity: 'pass' | 'warn' | 'block';
  detail: string;
}

export interface AiAdvisorNote {
  mode: string;
  models_consulted?: string[];
  consent_verified?: boolean;
  summary?: string;
  dependency_hints?: string[];
  authority_disclaimer?: string;
}

export interface DeterministicAuditReport {
  packageName: string;
  portabilityScore: number;
  verdict: 'portable' | 'needs_review' | 'rejected';
  recommendedStrategy: 'native_isolated' | 'arch_oci_sandbox' | 'blocked';
  compatibilityMode: string;
  recommendedProfile: Exclude<IsolationProfile, 'auto'>;
  appliedStrategy: string;
  appliedProfile: string;
  auditFingerprint: string;
  depMapVersion: string;
  breakdown: Record<string, string>;
  cilTargetDir: string;
  elfAbiCompatibility: string;
  findings: SecurityFinding[];
  dependencies: DependencyMapping[];
  pkgbuildSnippet: string;
  aiNote?: AiAdvisorNote | null;
  auditedAt: string;
}

export interface AurPackageItem {
  name: string;
  packageBase: string;
  displayName: string;
  version: string;
  description: string;
  longDescription?: string;
  url: string;
  votes: number;
  popularity: number;
  maintainer: string;
  license: string;
  lastModified: number;
  outOfDate: number | null;
  category: Exclude<StoreCategory, 'all'>;
  isCli?: boolean;
  flathubId?: string;
  developerName?: string;
  iconHighResUrl?: string;
  iconFallbackUrl?: string;
  iconResolutionLabel?: string;
  accentHex: string;
  screenshots: HighResScreenshot[];
  depends: string[];
  makeDepends?: string[];
  featuredHeadline?: string;
  featuredKicker?: string;
  featuredSubtitle?: string;
  portabilityPreviewScore: number;
}

export interface InstalledCilPackage {
  name: string;
  displayName: string;
  version: string;
  previousVersion?: string | null;
  installedAt: string;
  cilPath: string;
  dataDir?: string;
  strategy: string;
  compatibilityMode?: string;
  profile: string;
  portabilityScore: number;
  verdict?: string;
  sizeMiB: number;
  iconHighResUrl?: string;
  iconFallbackUrl?: string;
  accentHex: string;
  sandboxPermissions: string[];
  launchers?: string[];
  desktopFiles?: string[];
  auditFingerprint?: string | null;
}

export interface DoctorCheckItem {
  id: string;
  component: string;
  status: 'OK' | 'WARN';
  binaryPathOrValue: string;
  detail: string;
}

export interface SystemDoctorReport {
  overallOk?: boolean;
  cilDirectory: string;
  liveIso: boolean;
  availableRamMiB: number;
  podmanStorageBackend?: string;
  fedoraTarget: string;
  checkedAt: string;
  checks: DoctorCheckItem[];
}

export interface RpmVerificationInfo {
  rpm_name?: string;
  stage?: string;
  rpm_path?: string;
  rpm_sha256?: string;
  build_backend?: string;
  rpmlint_executed?: boolean;
  rpmlint_errors?: number | null;
  rpmlint_warnings?: number | null;
  notes?: string[];
}
