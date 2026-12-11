import { describe, expect, it } from "vitest";

import { MAX_BINDINGS_PER_CALL } from "@/api/identity-client";

import { correctionCalls, type DecidedAccount } from "./decision";

const SOURCE_ID = "01900000-0000-7000-8000-00000000aa01";
const ANN = { person_id: "01900000-0000-7000-8000-0000000000a1", display_name: "Ann Lee" };
const HOLDER = "01900000-0000-7000-8000-0000000000b2";

function account(id: string, over: Partial<DecidedAccount> = {}): DecidedAccount {
  return { source: "github", source_id: SOURCE_ID, account_id: id, ...over };
}

function wire(id: string) {
  return { source: "github", source_id: SOURCE_ID, id };
}

describe("correctionCalls", () => {
  it("assigns every account to the person in one bind call", () => {
    expect(correctionCalls([account("a1"), account("a2")], { kind: "assign", person: ANN })).toEqual([
      {
        verb: "bind",
        bindings: [
          { account: wire("a1"), person_id: ANN.person_id },
          { account: wire("a2"), person_id: ANN.person_id },
        ],
      },
    ]);
  });

  it("splits an assign into calls the service accepts, losing no account", () => {
    const many = Array.from({ length: MAX_BINDINGS_PER_CALL * 2 + 1 }, (_, at) => account(`a${at}`));

    const calls = correctionCalls(many, { kind: "assign", person: ANN });

    const sizes = calls.map((call) => (call.verb === "bind" ? call.bindings.length : 0));
    expect(sizes).toEqual([MAX_BINDINGS_PER_CALL, MAX_BINDINGS_PER_CALL, 1]);
    const sent = calls.flatMap((call) => (call.verb === "bind" ? call.bindings : []));
    expect(sent.map((binding) => binding.account.id)).toEqual(many.map((a) => a.account_id));
  });

  it("keeps each account with the person it has and leaves out an account with nobody", () => {
    const calls = correctionCalls(
      [account("a1", { bound_to: HOLDER }), account("a2", { bound_to: null }), account("a3", { bound_to: ANN.person_id })],
      { kind: "keep" },
    );

    expect(calls).toEqual([
      {
        verb: "bind",
        bindings: [
          { account: wire("a1"), person_id: HOLDER },
          { account: wire("a3"), person_id: ANN.person_id },
        ],
      },
    ]);
  });

  it.each([
    ["not_a_person", "exclude"],
    ["separate", "detach"],
  ] as const)("sends one %s call per account, in order", (kind, verb) => {
    expect(correctionCalls([account("a1"), account("a2")], { kind })).toEqual([
      { verb, account: wire("a1") },
      { verb, account: wire("a2") },
    ]);
  });

  it.each(["assign", "keep", "not_a_person", "separate"] as const)(
    "sends nothing for %s with no account",
    (kind) => {
      const decision = kind === "assign" ? { kind, person: ANN } : { kind };
      expect(correctionCalls([], decision)).toEqual([]);
    },
  );
});
