import { DurableObject } from "cloudflare:workers";
import { isValidHex, verifyMailboxCapability } from "./auth.js";
import type {
  AckResult,
  EnqueueResult,
  Env,
  PollResult,
  RelayEnvelopePayload,
} from "./types.js";

export const MAX_ENVELOPE_BYTES = 262_144; // 256 KiB ciphertext ceiling
export const MAX_MAILBOX_ENVELOPES = 100;
export const ENVELOPE_TTL_MS = 24 * 60 * 60 * 1000;

interface SqlEnvelopeRow extends Record<string, SqlStorageValue> {
  envelope_id: string;
  mailbox_id: string;
  sender_tag: string;
  version: number;
  nonce_hex: string;
  ciphertext_hex: string;
  tag_hex: string;
  created_at_ms: number;
}

interface WsAttachment {
  authed: boolean;
  mailboxId: string;
}

export class FireBondRelayRoom extends DurableObject<Env> {
  constructor(ctx: DurableObjectState, env: Env) {
    super(ctx, env);
    ctx.blockConcurrencyWhile(async () => {
      this.ctx.storage.sql.exec(`
        CREATE TABLE IF NOT EXISTS envelopes (
          seq INTEGER PRIMARY KEY AUTOINCREMENT,
          envelope_id TEXT UNIQUE NOT NULL,
          mailbox_id TEXT NOT NULL,
          sender_tag TEXT NOT NULL,
          version INTEGER NOT NULL,
          nonce_hex TEXT NOT NULL,
          ciphertext_hex TEXT NOT NULL,
          tag_hex TEXT NOT NULL,
          created_at_ms INTEGER NOT NULL,
          expires_at_ms INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_envelopes_expires ON envelopes(expires_at_ms);
      `);
    });
  }

  private logEvent(event: string, mailboxPrefix: string, count?: number): void {
    console.log(
      JSON.stringify({
        service: "blaze-firebond-relay",
        event,
        mailbox_prefix: mailboxPrefix.slice(0, 8),
        ...(count !== undefined ? { count } : {}),
      })
    );
  }

  private pruneExpired(nowMs: number): void {
    this.ctx.storage.sql.exec("DELETE FROM envelopes WHERE expires_at_ms <= ?", nowMs);
  }

  private async rescheduleAlarm(): Promise<void> {
    const rows = this.ctx.storage.sql
      .exec("SELECT MIN(expires_at_ms) AS next_exp FROM envelopes")
      .toArray();
    const nextExp = rows[0]?.next_exp;
    if (typeof nextExp === "number" && Number.isFinite(nextExp)) {
      await this.ctx.storage.setAlarm(nextExp);
    } else {
      await this.ctx.storage.deleteAlarm();
    }
  }

  async enqueueEnvelope(env: RelayEnvelopePayload): Promise<EnqueueResult> {
    if (!env || typeof env !== "object") {
      return { ok: false, error: "Invalid envelope object" };
    }
    if (env.version !== 1) {
      return { ok: false, error: "Unsupported envelope version" };
    }
    if (!isValidHex(env.mailbox_id, 16) || !isValidHex(env.nonce_hex, 12) || !isValidHex(env.tag_hex, 16)) {
      return { ok: false, error: "Malformed envelope cryptographic metadata" };
    }
    if (!isValidHex(env.sender_tag, 8)) {
      return { ok: false, error: "Malformed sender_tag" };
    }
    if (
      typeof env.envelope_id !== "string" ||
      env.envelope_id.length < 4 ||
      env.envelope_id.length > 96
    ) {
      return { ok: false, error: "Invalid envelope_id" };
    }
    if (!isValidHex(env.ciphertext_hex) || env.ciphertext_hex.length / 2 > MAX_ENVELOPE_BYTES) {
      return { ok: false, error: "Ciphertext exceeds 256 KiB limit or invalid hex" };
    }

    const nowMs = Date.now();
    this.pruneExpired(nowMs);

    const existing = this.ctx.storage.sql
      .exec("SELECT 1 AS hit FROM envelopes WHERE envelope_id = ?", env.envelope_id)
      .toArray();
    if (existing.length > 0) {
      return { ok: true, duplicate: true };
    }

    const createdMs =
      typeof env.created_at_ms === "number" && Number.isFinite(env.created_at_ms)
        ? env.created_at_ms
        : nowMs;
    const expiresMs = nowMs + ENVELOPE_TTL_MS;

    this.ctx.storage.sql.exec(
      `INSERT INTO envelopes (
        envelope_id, mailbox_id, sender_tag, version, nonce_hex, ciphertext_hex, tag_hex, created_at_ms, expires_at_ms
      ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
      env.envelope_id,
      env.mailbox_id.toLowerCase(),
      env.sender_tag.toLowerCase(),
      env.version,
      env.nonce_hex.toLowerCase(),
      env.ciphertext_hex.toLowerCase(),
      env.tag_hex.toLowerCase(),
      createdMs,
      expiresMs
    );

    // FIFO trim above MAX_MAILBOX_ENVELOPES
    const countRow = this.ctx.storage.sql.exec("SELECT COUNT(*) AS cnt FROM envelopes").toArray();
    const cnt = Number(countRow[0]?.cnt ?? 0);
    if (cnt > MAX_MAILBOX_ENVELOPES) {
      const overflow = cnt - MAX_MAILBOX_ENVELOPES;
      this.ctx.storage.sql.exec(
        "DELETE FROM envelopes WHERE seq IN (SELECT seq FROM envelopes ORDER BY seq ASC LIMIT ?)",
        overflow
      );
    }

    await this.rescheduleAlarm();
    this.broadcastEnvelope(env);
    this.logEvent("enqueue", env.mailbox_id, 1);

    const storedRow = this.ctx.storage.sql.exec("SELECT COUNT(*) AS cnt FROM envelopes").toArray();
    return { ok: true, stored: Number(storedRow[0]?.cnt ?? 0) };
  }

  private broadcastEnvelope(env: RelayEnvelopePayload): void {
    const sockets = this.ctx.getWebSockets();
    if (!sockets || sockets.length === 0) {
      return;
    }
    const frame = JSON.stringify({ type: "envelope", envelope: env });
    for (const ws of sockets) {
      try {
        const att = ws.deserializeAttachment() as WsAttachment | null;
        if (att?.authed && att.mailboxId === env.mailbox_id.toLowerCase()) {
          ws.send(frame);
        }
      } catch {
        // Ignore dead sockets; WebSocket close handler cleans up
      }
    }
  }

  async pollEnvelopes(limit = MAX_MAILBOX_ENVELOPES): Promise<PollResult> {
    const capped = Math.max(1, Math.min(MAX_MAILBOX_ENVELOPES, Math.floor(limit)));
    const nowMs = Date.now();
    this.pruneExpired(nowMs);
    const rows = this.ctx.storage.sql
      .exec<SqlEnvelopeRow>(
        `SELECT envelope_id, mailbox_id, sender_tag, version, nonce_hex, ciphertext_hex, tag_hex, created_at_ms
         FROM envelopes ORDER BY seq ASC LIMIT ?`,
        capped
      )
      .toArray();
    return {
      envelopes: rows.map((r) => ({
        version: Number(r.version),
        mailbox_id: String(r.mailbox_id),
        envelope_id: String(r.envelope_id),
        sender_tag: String(r.sender_tag),
        nonce_hex: String(r.nonce_hex),
        ciphertext_hex: String(r.ciphertext_hex),
        tag_hex: String(r.tag_hex),
        created_at_ms: Number(r.created_at_ms),
      })),
    };
  }

  async ackEnvelopes(envelopeIds: string[]): Promise<AckResult> {
    if (!Array.isArray(envelopeIds) || envelopeIds.length === 0) {
      return { ok: true, deleted: 0 };
    }
    let deleted = 0;
    for (const rawId of envelopeIds.slice(0, MAX_MAILBOX_ENVELOPES)) {
      if (typeof rawId !== "string" || rawId.length === 0 || rawId.length > 96) {
        continue;
      }
      const before = Number(
        this.ctx.storage.sql.exec("SELECT COUNT(*) AS cnt FROM envelopes").toArray()[0]?.cnt ?? 0
      );
      this.ctx.storage.sql.exec("DELETE FROM envelopes WHERE envelope_id = ?", rawId);
      const after = Number(
        this.ctx.storage.sql.exec("SELECT COUNT(*) AS cnt FROM envelopes").toArray()[0]?.cnt ?? 0
      );
      if (after < before) {
        deleted += before - after;
      }
    }
    await this.rescheduleAlarm();
    return { ok: true, deleted };
  }

  async alarm(): Promise<void> {
    this.pruneExpired(Date.now());
    await this.rescheduleAlarm();
  }

  async fetch(request: Request): Promise<Response> {
    const url = new URL(request.url);
    const upgradeHeader = request.headers.get("Upgrade");
    if (upgradeHeader?.toLowerCase() === "websocket") {
      const mailboxId = (url.searchParams.get("mailbox_id") ?? "").toLowerCase();
      if (!isValidHex(mailboxId, 16)) {
        return new Response("Invalid mailbox_id", { status: 400 });
      }
      const existing = this.ctx.getWebSockets();
      if (existing.length >= 16) {
        return new Response("Too many concurrent relay WebSocket connections", { status: 429 });
      }
      const pair = new WebSocketPair();
      const [client, server] = Object.values(pair);
      this.ctx.acceptWebSocket(server);
      const initial: WsAttachment = { authed: false, mailboxId };
      server.serializeAttachment(initial);
      return new Response(null, { status: 101, webSocket: client });
    }
    return new Response("Not Found", { status: 404 });
  }

  async webSocketMessage(ws: WebSocket, message: string | ArrayBuffer): Promise<void> {
    const att = (ws.deserializeAttachment() as WsAttachment | null) ?? {
      authed: false,
      mailboxId: "",
    };
    if (att.authed) {
      return;
    }
    let parsed: { type?: string; token?: string };
    try {
      const raw = typeof message === "string" ? message : new TextDecoder().decode(message);
      parsed = JSON.parse(raw) as { type?: string; token?: string };
    } catch {
      ws.close(1008, "Invalid auth JSON");
      return;
    }
    if (
      parsed.type !== "auth" ||
      typeof parsed.token !== "string" ||
      !(await verifyMailboxCapability(att.mailboxId, parsed.token))
    ) {
      ws.close(1008, "Unauthorized mailbox capability");
      return;
    }
    ws.serializeAttachment({ authed: true, mailboxId: att.mailboxId } satisfies WsAttachment);
    ws.send(JSON.stringify({ type: "authed" }));
  }

  async webSocketClose(ws: WebSocket, code: number, reason: string): Promise<void> {
    try {
      ws.close(code, reason);
    } catch {
      // already closed
    }
  }

  async webSocketError(ws: WebSocket): Promise<void> {
    try {
      ws.close(1011, "WebSocket error");
    } catch {
      // already closed
    }
  }
}
