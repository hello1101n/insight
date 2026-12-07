import { CustomApiError, readJson } from "@/api/custom-client";
import { fetchWithAuth } from "@/api/fetch-with-auth";

const BASE = "/api/authenticator/v1";

export type ApiTokenStatus = "active" | "expired" | "revoked";

export type RevokeReason = "no_longer_needed" | "superseded" | "key_compromise";

export interface ApiTokenEntry {
  token_id: string;
  label: string;
  hint: string;
  status: ApiTokenStatus;
  created_at: string;
  expires_at: string;
  revoked_at: string | null;
  revoke_reason: RevokeReason | null;
}

export interface ApiTokenPage {
  items: ApiTokenEntry[];
  next_cursor: string | null;
}

export interface ApiTokenListRequest {
  includeInactive: boolean;
  cursor?: string;
}

export interface ApiTokenRequest {
  label: string;
  lifetime_days: number;
}

export interface CreatedApiToken {
  token_id: string;
  token: string;
  label: string;
  hint: string;
  created_at: string;
  expires_at: string;
}

const JSON_HEADERS = { "Content-Type": "application/json" };

export async function listApiTokens(
  request: ApiTokenListRequest,
  signal?: AbortSignal
): Promise<ApiTokenPage> {
  const query = new URLSearchParams({
    include_inactive: String(request.includeInactive),
  });
  if (request.cursor !== undefined) query.set("cursor", request.cursor);

  const res = await fetchWithAuth(`${BASE}/api-tokens?${query.toString()}`, {
    signal,
  });
  return readJson<ApiTokenPage>(res);
}

export async function createApiToken(
  body: ApiTokenRequest
): Promise<CreatedApiToken> {
  const res = await fetchWithAuth(`${BASE}/api-tokens`, {
    method: "POST",
    headers: JSON_HEADERS,
    body: JSON.stringify(body),
  });
  return readJson<CreatedApiToken>(res);
}

export async function revokeApiToken(
  tokenId: string,
  reason: RevokeReason
): Promise<ApiTokenEntry> {
  const res = await fetchWithAuth(
    `${BASE}/api-tokens/${encodeURIComponent(tokenId)}/revoke`,
    {
      method: "POST",
      headers: JSON_HEADERS,
      body: JSON.stringify({ reason }),
    }
  );
  return readJson<ApiTokenEntry>(res);
}

export function isConflict(error: unknown): boolean {
  return error instanceof CustomApiError && error.status === 409;
}
