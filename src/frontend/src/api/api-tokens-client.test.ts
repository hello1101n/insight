import { beforeEach, describe, expect, it, vi } from "vitest";

vi.mock("@/api/fetch-with-auth", () => ({ fetchWithAuth: vi.fn() }));

import { CustomApiError } from "@/api/custom-client";
import { fetchWithAuth } from "@/api/fetch-with-auth";

import {
  createApiToken,
  isConflict,
  listApiTokens,
  revokeApiToken,
  type ApiTokenEntry,
} from "./api-tokens-client";

const mockFetch = fetchWithAuth as unknown as ReturnType<typeof vi.fn>;

function response(
  body: unknown,
  init?: { ok?: boolean; status?: number }
): Response {
  return {
    ok: init?.ok ?? true,
    status: init?.status ?? 200,
    json: async () => body,
  } as unknown as Response;
}

const ENTRY: ApiTokenEntry = {
  token_id: "t-1",
  label: "laptop",
  hint: "iapi_v1_…k3Fq",
  status: "active",
  created_at: "2026-11-12T10:00:00Z",
  expires_at: "2027-11-12T10:00:00Z",
  revoked_at: null,
  revoke_reason: null,
};

beforeEach(() => {
  mockFetch.mockReset();
});

describe("listApiTokens", () => {
  it.each([
    [
      { includeInactive: false },
      "/api/authenticator/v1/api-tokens?include_inactive=false",
    ],
    [
      { includeInactive: true },
      "/api/authenticator/v1/api-tokens?include_inactive=true",
    ],
    [
      { includeInactive: false, cursor: "c/1+" },
      "/api/authenticator/v1/api-tokens?include_inactive=false&cursor=c%2F1%2B",
    ],
  ])("asks for the page %j at %s", async (request, url) => {
    const page = { items: [ENTRY], next_cursor: null };
    mockFetch.mockResolvedValueOnce(response(page));

    await expect(listApiTokens(request)).resolves.toEqual(page);
    expect(mockFetch).toHaveBeenCalledWith(url, { signal: undefined });
  });

  it("raises a refusal with its status", async () => {
    mockFetch.mockResolvedValueOnce(
      response(
        { context: { reason: "admin_role_required" } },
        { ok: false, status: 403 }
      )
    );

    await expect(
      listApiTokens({ includeInactive: false })
    ).rejects.toMatchObject({
      status: 403,
    });
  });
});

describe("createApiToken", () => {
  it("posts the label and lifetime and hands back the token once", async () => {
    const created = {
      token_id: "t-2",
      token: "iapi_synthetic-token-for-tests",
      label: "ci",
      hint: "iapi_v1_…ests",
      created_at: "2026-11-12T10:00:00Z",
      expires_at: "2026-12-12T10:00:00Z",
    };
    mockFetch.mockResolvedValueOnce(response(created, { status: 201 }));

    await expect(
      createApiToken({ label: "ci", lifetime_days: 30 })
    ).resolves.toEqual(created);
    expect(mockFetch).toHaveBeenCalledWith("/api/authenticator/v1/api-tokens", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ label: "ci", lifetime_days: 30 }),
    });
  });
});

describe("revokeApiToken", () => {
  it("posts the reason to the token's revoke action", async () => {
    const revoked = {
      ...ENTRY,
      status: "revoked",
      revoke_reason: "superseded",
    };
    mockFetch.mockResolvedValueOnce(response(revoked));

    await expect(revokeApiToken("t-1", "superseded")).resolves.toEqual(revoked);
    expect(mockFetch).toHaveBeenCalledWith(
      "/api/authenticator/v1/api-tokens/t-1/revoke",
      {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ reason: "superseded" }),
      }
    );
  });
});

describe("isConflict", () => {
  it.each([
    [new CustomApiError(409, null), true],
    [new CustomApiError(400, null), false],
    [new CustomApiError(403, null), false],
    [new Error("Custom API 409"), false],
    [null, false],
  ])("matches only a 409 answer: %o", (error, expected) => {
    expect(isConflict(error), `should be ${expected}`).toBe(expected);
  });
});
