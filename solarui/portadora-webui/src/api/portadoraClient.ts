import type {
  AiAdvisorMode,
  AurPackageItem,
  DeterministicAuditReport,
  InstalledCilPackage,
  IsolationProfile,
  IsolationStrategy,
  NavigationTab,
  RpmVerificationInfo,
  SystemDoctorReport,
} from '../types/portadora.ts';

export interface PortadoraBootstrapInfo {
  token: string;
  initialTab: NavigationTab;
  theme: 'dark' | 'light';
  cilDirectory: string;
}

export interface ActionResponse {
  ok: boolean;
  message?: string;
  error?: string;
  installed?: InstalledCilPackage[];
  spec?: string;
  verification?: RpmVerificationInfo;
  manifest?: Record<string, unknown>;
  pid?: number;
  output?: string;
  theme?: 'dark' | 'light';
}

const SESSION_TOKEN_KEY = 'portadora_session_token_v1';

let cachedBootstrap: PortadoraBootstrapInfo | null = null;
let bootstrapPromise: Promise<PortadoraBootstrapInfo> | null = null;

async function parseJsonSafe(res: Response): Promise<Record<string, unknown>> {
  try {
    const text = await res.text();
    if (!text.trim()) return {};
    const parsed = JSON.parse(text);
    return parsed && typeof parsed === 'object' ? (parsed as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

export async function bootstrapPortadora(): Promise<PortadoraBootstrapInfo> {
  if (cachedBootstrap) return cachedBootstrap;
  if (bootstrapPromise) return bootstrapPromise;

  const inflight = (async () => {
    const params = new URLSearchParams(window.location.search);
    const bootNonce = params.get('boot') || '';
    if (bootNonce && window.history?.replaceState) {
      params.delete('boot');
      const clean = params.toString();
      const nextUrl = `${window.location.pathname}${clean ? `?${clean}` : ''}`;
      window.history.replaceState({}, '', nextUrl);
    }

    if (!bootNonce) {
      let existingToken = '';
      try {
        existingToken = sessionStorage.getItem(SESSION_TOKEN_KEY) || '';
      } catch {
        existingToken = '';
      }
      if (existingToken) {
        const prefRes = await fetch('/api/prefs', {
          method: 'GET',
          headers: { 'X-Portadora-Token': existingToken },
          credentials: 'same-origin',
          cache: 'no-store',
        });
        if (prefRes.ok) {
          const prefData = await parseJsonSafe(prefRes);
          const info: PortadoraBootstrapInfo = {
            token: existingToken,
            initialTab: 'discover',
            theme: prefData?.theme === 'light' ? 'light' : 'dark',
            cilDirectory: String(prefData?.cilDirectory || '~/.local/share/portadora'),
          };
          cachedBootstrap = info;
          return info;
        }
      }
    }

    const url = bootNonce
      ? `/api/bootstrap?boot=${encodeURIComponent(bootNonce)}`
      : '/api/bootstrap';
    const res = await fetch(url, {
      method: 'GET',
      credentials: 'same-origin',
      cache: 'no-store',
    });
    if (!res.ok) {
      throw new Error(`Portadora bootstrap başarısız (${res.status})`);
    }
    const data = await parseJsonSafe(res);
    if (!data?.token) {
      throw new Error('Portadora API jetonu alınamadı');
    }
    const tokenStr = String(data.token);
    try {
      sessionStorage.setItem(SESSION_TOKEN_KEY, tokenStr);
    } catch {
      // ignore sessionStorage restrictions
    }
    const info: PortadoraBootstrapInfo = {
      token: tokenStr,
      initialTab: (data.initialTab || 'discover') as NavigationTab,
      theme: data.theme === 'light' ? 'light' : 'dark',
      cilDirectory: String(data.cilDirectory || '~/.local/share/portadora'),
    };
    cachedBootstrap = info;
    return info;
  })().finally(() => {
    if (bootstrapPromise === inflight) {
      bootstrapPromise = null;
    }
  });

  bootstrapPromise = inflight;
  return inflight;
}

async function authHeaders(): Promise<Record<string, string>> {
  const info = await bootstrapPortadora();
  return { 'X-Portadora-Token': info.token };
}

export async function fetchStorefront(): Promise<{ items: AurPackageItem[]; source: string }> {
  const headers = await authHeaders();
  const res = await fetch('/api/aur/storefront', { headers, cache: 'no-store' });
  const data = await parseJsonSafe(res);
  if (!res.ok || !Array.isArray(data?.items)) {
    throw new Error(String(data?.error || `Vitrin yüklenemedi (${res.status})`));
  }
  return { items: data.items as AurPackageItem[], source: String(data.source || 'live') };
}

export async function searchAurPackages(
  query: string
): Promise<{ results: AurPackageItem[]; count: number; source?: string; warning?: string }> {
  const headers = await authHeaders();
  const res = await fetch(`/api/aur/search?q=${encodeURIComponent(query)}`, {
    headers,
    cache: 'no-store',
  });
  const data = await parseJsonSafe(res);
  if (!res.ok) {
    throw new Error(String(data?.error || `AUR araması başarısız (${res.status})`));
  }
  return {
    results: Array.isArray(data?.results) ? (data.results as AurPackageItem[]) : [],
    count: Number(data?.count || 0),
    source: data?.source ? String(data.source) : undefined,
    warning: data?.warning ? String(data.warning) : undefined,
  };
}

export async function inspectAurPackage(
  pkgName: string,
  strategy: IsolationStrategy,
  profile: IsolationProfile,
  ai: AiAdvisorMode
): Promise<{ package: AurPackageItem; audit: DeterministicAuditReport }> {
  const headers = await authHeaders();
  const params = new URLSearchParams({
    name: pkgName,
    strategy,
    profile,
    ai,
  });
  const res = await fetch(`/api/aur/inspect?${params.toString()}`, {
    headers,
    cache: 'no-store',
  });
  const data = await parseJsonSafe(res);
  if (!res.ok || !data?.ok || !data?.audit) {
    throw new Error(String(data?.error || `Denetim başarısız (${res.status})`));
  }
  return {
    package: data.package as AurPackageItem,
    audit: data.audit as DeterministicAuditReport,
  };
}

export async function fetchInstalledPackages(): Promise<InstalledCilPackage[]> {
  const headers = await authHeaders();
  const res = await fetch('/api/installed', { headers, cache: 'no-store' });
  const data = await parseJsonSafe(res);
  if (!res.ok || !Array.isArray(data?.items)) {
    throw new Error(String(data?.error || `Kurulu paket listesi alınamadı (${res.status})`));
  }
  return data.items as InstalledCilPackage[];
}

export async function fetchDoctorReportApi(): Promise<SystemDoctorReport> {
  const headers = await authHeaders();
  const res = await fetch('/api/doctor', { headers, cache: 'no-store' });
  const data = await parseJsonSafe(res);
  if (!res.ok || !Array.isArray(data?.checks)) {
    throw new Error(String(data?.error || `Sistem doktoru çalıştırılamadı (${res.status})`));
  }
  return data as unknown as SystemDoctorReport;
}

export async function runPortadoraAction(
  action: string,
  payload: Record<string, unknown> = {}
): Promise<ActionResponse> {
  try {
    const headers = await authHeaders();
    const res = await fetch('/api/action', {
      method: 'POST',
      headers: {
        'Content-Type': 'application/json',
        ...headers,
      },
      credentials: 'same-origin',
      cache: 'no-store',
      body: JSON.stringify({ action, payload }),
    });
    const data = (await parseJsonSafe(res)) as unknown as ActionResponse;
    if (!res.ok) {
      return {
        ...data,
        ok: false,
        error: data?.error || `İstek başarısız (${res.status})`,
      };
    }
    return data;
  } catch (err) {
    return {
      ok: false,
      error: err instanceof Error ? err.message : 'Yerel Portadora sunucusuna ulaşılamadı.',
    };
  }
}
