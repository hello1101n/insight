import type {
  AttentionItem,
  CorrectionItemResult,
  CorrectionResponse,
} from "@/api/identity-client";
import { accountKey } from "@/lib/identities/account-key";

export function combineOutcomes(
  results: readonly CorrectionResponse[],
): CorrectionResponse {
  return {
    applied: results.reduce((sum, r) => sum + r.applied, 0),
    already_decided: results.reduce((sum, r) => sum + r.already_decided, 0),
    items: results.flatMap((r) => r.items),
    new_person_id: results.findLast((r) => r.new_person_id != null)
      ?.new_person_id,
  };
}

export function refusedCount(result: CorrectionResponse): number {
  return result.items.filter((item) => item.outcome === "refused").length;
}

export function fullyDecided(result: CorrectionResponse): boolean {
  return result.applied + result.already_decided === result.items.length;
}

export function decidedAccountKeys(
  items: readonly CorrectionItemResult[],
): Set<string> {
  return new Set(
    items
      .filter((item) => item.outcome === "applied" || item.outcome === "already_decided")
      .map(accountKey),
  );
}

export function dropDecided(
  items: AttentionItem[],
  outcomes: readonly CorrectionItemResult[],
): AttentionItem[] {
  const decided = decidedAccountKeys(outcomes);
  if (decided.size === 0) return items;
  return items.filter((item) => !decided.has(accountKey(item)));
}
