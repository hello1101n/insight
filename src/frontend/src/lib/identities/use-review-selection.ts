import { useMemo, useState } from "react";

import {
  type ReviewRow,
  type ReviewSection,
  rowHoldingAccount,
  selectionAfterDecision,
} from "@/lib/identities/review-rows";

export type ReviewSelection =
  | { kind: "row"; row: ReviewRow | null }
  | { kind: "moved"; row: ReviewRow | null }
  | { kind: "outside" };

interface Held {
  acct: string;
  key: string;
  keys: readonly string[];
}

function sameKeys(a: readonly string[], b: readonly string[]): boolean {
  return a.length === b.length && a.every((key, at) => key === b[at]);
}

export function useReviewSelection(
  acct: string | undefined,
  sections: readonly ReviewSection[],
  decided: ReadonlySet<string>,
): ReviewSelection {
  const rows = useMemo(() => sections.flatMap((section) => section.rows), [sections]);
  const keys = useMemo(() => rows.map((row) => row.key), [rows]);
  const found = acct ? rowHoldingAccount(rows, acct) : undefined;
  const [held, setHeld] = useState<Held | null>(null);

  // INVARIANT: the query cache drops decided rows before the decision resolves, so the next row
  // comes from the order held here, before the drop.
  if (acct && found && (held?.acct !== acct || held.key !== found.key || !sameKeys(held.keys, keys))) {
    setHeld({ acct, key: found.key, keys });
  }

  if (!acct) return { kind: "row", row: rows[0] ?? null };
  if (found) return { kind: "row", row: found };
  if (held?.acct !== acct) return { kind: "outside" };
  if (!decided.has(acct)) return { kind: "moved", row: null };

  const present = new Set(keys);
  const gone = new Set(held.keys.filter((key) => !present.has(key)));
  const next = selectionAfterDecision(held.keys, gone, held.key);
  return { kind: "moved", row: rows.find((row) => row.key === next) ?? null };
}
