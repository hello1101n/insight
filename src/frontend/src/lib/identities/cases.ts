import type {
  AttentionItem,
  CorrectionItemResult,
  PersonSummary,
} from "@/api/identity-client";
import { accountKey } from "@/lib/identities/account-key";
import { decidedAccountKeys } from "@/lib/identities/outcomes";

export const CONSOLE_SEARCH_MATCH_KIND = "match";

export function isQueueItem(kind: string): boolean {
  return kind !== CONSOLE_SEARCH_MATCH_KIND;
}

export function holderCard(
  boundId: string | null,
  holder: PersonSummary | null | undefined,
  candidates: readonly PersonSummary[]
): PersonSummary | null {
  if (holder != null && holder.person_id === boundId) return holder;
  return candidates.find((c) => c.person_id === boundId) ?? null;
}

export function detachOffered(
  holderId: string | null,
  holderAccountCount: number | undefined
): boolean {
  if (holderId == null) return true;
  return holderAccountCount !== undefined && holderAccountCount > 1;
}

export function dropDecided(
  items: AttentionItem[],
  outcomes: readonly CorrectionItemResult[],
): AttentionItem[] {
  const decided = decidedAccountKeys(outcomes);
  if (decided.size === 0) return items;
  return items.filter((item) => !decided.has(accountKey(item)));
}
