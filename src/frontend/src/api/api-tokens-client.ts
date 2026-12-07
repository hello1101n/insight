import { CustomApiError, ensureOk, readJson } from "@/api/custom-client";
import { fetchWithAuth } from "@/api/fetch-with-auth";

const BASE = "/api/authenticator/v1";

export type RevokeReason = "no_longer_needed" | "superseded" | "key_compromise";

export interface ApiTokenEntry {
  token_id: string;
  label: string;
  hint: string;
  created_at: string;
  expires_at: string;
}

export interface PageInfo {
  next_cursor: string | null;
  prev_cursor: string | null;
  limit: number;
}

export interface ApiTokenPage {
  items: ApiTokenEntry[];
  page_info: PageInfo;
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
  cursor: string | undefined,
  signal?: AbortSignal
): Promise<ApiTokenPage> {
  const query =
    cursor === undefined
      ? ""
      : `?${new URLSearchParams({ cursor }).toString()}`;

  const res = await fetchWithAuth(`${BASE}/api-tokens${query}`, { signal });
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
): Promise<void> {
  const res = await fetchWithAuth(
    `${BASE}/api-tokens/${encodeURIComponent(tokenId)}/revoke`,
    {
      method: "POST",
      headers: JSON_HEADERS,
      body: JSON.stringify({ reason }),
    }
  );
  await ensureOk(res);
}

export function isConflict(error: unknown): boolean {
  return error instanceof CustomApiError && error.status === 409;
}

export function isNotFound(error: unknown): boolean {
  return error instanceof CustomApiError && error.status === 404;
}
