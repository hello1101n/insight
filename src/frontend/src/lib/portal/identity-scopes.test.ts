import { describe, expect, it } from "vitest";

import { parseScope } from "./identity-scopes";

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
