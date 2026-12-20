import { PortadoraState, SectionId } from '../types/portadora';

export interface BootstrapInfo {
  token: string;
  initialSection: SectionId;
  theme: 'dark' | 'light';
}

export interface ActionResponse {
  ok: boolean;
  state?: PortadoraState;
  error?: string;
  path?: string | null;
  theme?: 'dark' | 'light';
}

let cachedBootstrap: BootstrapInfo | null = null;
let bootstrapPromise: Promise<BootstrapInfo> | null = null;

export async function bootstrapBsm(): Promise<BootstrapInfo> {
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
    const url = bootNonce
      ? `/api/bootstrap?boot=${encodeURIComponent(bootNonce)}`
      : '/api/bootstrap';
    const res = await fetch(url, {
      method: 'GET',
      credentials: 'same-origin',
      cache: 'no-store',
    });
    if (!res.ok) {
      throw new Error(`Bootstrap failed (${res.status})`);
    }
    const data = await res.json();
    if (!data?.token) {
      throw new Error('Missing BSM API token');
    }
    const theme: 'dark' | 'light' = data.theme === 'light' ? 'light' : 'dark';
    const info: BootstrapInfo = {
      token: String(data.token),
      initialSection: (data.initialSection || 'general') as SectionId,
      theme,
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

async function ensureToken(): Promise<string> {
  const info = await bootstrapBsm();
  return info.token;
}

export async function fetchBsmState(): Promise<PortadoraState> {
  const token = await ensureToken();
  const res = await fetch('/api/state', {
    method: 'GET',
    headers: { 'X-BSM-Token': token },
    credentials: 'same-origin',
    cache: 'no-store',
  });
  const data = await res.json();
  if (!res.ok || !data?.ok || !data?.state) {
    throw new Error(data?.error || `State fetch failed (${res.status})`);
  }
  return data.state as PortadoraState;
}

export async function runBsmAction(
  action: string,
  payload: Record<string, unknown> = {}
): Promise<ActionResponse> {
  const token = await ensureToken();
  const res = await fetch('/api/action', {
    method: 'POST',
    headers: {
      'Content-Type': 'application/json',
      'X-BSM-Token': token,
    },
    credentials: 'same-origin',
    cache: 'no-store',
    body: JSON.stringify({ action, payload }),
  });
  const data = (await res.json()) as ActionResponse;
  if (!res.ok && !data?.error) {
    return { ok: false, error: `Request failed (${res.status})` };
  }
  return data;
}
