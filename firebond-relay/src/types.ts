export interface RelayEnvelopePayload {
  version: number;
  mailbox_id: string;
  envelope_id: string;
  sender_tag: string;
  nonce_hex: string;
  ciphertext_hex: string;
  tag_hex: string;
  created_at_ms: number;
}

export interface EnqueueResult {
  ok: boolean;
  duplicate?: boolean;
  stored?: number;
  error?: string;
}

export interface PollResult {
  envelopes: RelayEnvelopePayload[];
}

export interface AckResult {
  ok: boolean;
  deleted: number;
}

export interface RelayRoomStub {
  enqueueEnvelope(envelope: RelayEnvelopePayload): Promise<EnqueueResult>;
  pollEnvelopes(limit?: number): Promise<PollResult>;
  ackEnvelopes(envelopeIds: string[]): Promise<AckResult>;
  fetch(request: Request): Promise<Response>;
}

export interface Env {
  FIREBOND_RELAY: {
    getByName(name: string): RelayRoomStub;
  };
}
