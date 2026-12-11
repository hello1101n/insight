import { describe, expect, it } from "vitest";

import en from "@/locales/en/translation.json";

import { parseScope, SCOPE_LABELS, SCOPES } from "./identity-scopes";

describe("SCOPE_LABELS", () => {
  it("says what the console's own scopes say", () => {
    for (const scope of SCOPES) {
      expect(SCOPE_LABELS[scope]).toBe(en.identities.scopes[scope]);
    }
  });
});

describe("parseScope", () => {
  it.each([
    [undefined, "review"],
    ["review", "review"],
    ["accounts", "accounts"],
    ["people", "people"],
    ["queue", "review"],
    ["person", "people"],
    ["nope", undefined],
    ["", undefined],
  ])("reads %j as the %s scope", (raw, scope) => {
    expect(parseScope(raw)).toBe(scope);
  });
});
