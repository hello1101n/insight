export const SCOPES = ["review", "accounts", "people"] as const;

export type Scope = (typeof SCOPES)[number];

export const DEFAULT_SCOPE: Scope = "review";

const LEGACY_SCOPES: ReadonlyMap<string, Scope> = new Map([
  ["queue", "review"],
  ["person", "people"],
]);

export function parseScope(scope: string | undefined): Scope | undefined {
  if (scope === undefined) return DEFAULT_SCOPE;
  return SCOPES.find((known) => known === scope) ?? LEGACY_SCOPES.get(scope);
}

export const SCOPE_LABELS: Readonly<Record<Scope, string>> = {
  review: "To review",
  accounts: "Accounts",
  people: "People",
};
