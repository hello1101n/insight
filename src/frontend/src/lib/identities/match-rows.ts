import type { TFunction } from "i18next";

import type { AttentionItem, PersonSummary } from "@/api/identity-client";
import { accountKey } from "@/lib/identities/account-key";
import type { Decision } from "@/lib/identities/decision";
import { personName } from "@/lib/identities/person-display";
import { isInactive, type ReviewRow } from "@/lib/identities/review-rows";
import { normalizePersonId } from "@/lib/metrics/entity";

export interface SuggestedMatch {
  person: PersonSummary;
  hasEmail: boolean;
}

export type RowAction =
  | { kind: "confirm" | "assign" | "not_a_person"; decision: Decision }
  | { kind: "choose_first" };

export interface MatchRow {
  review: ReviewRow;
  detail: string;
  inactive: boolean;
  suggested: SuggestedMatch[];
  filled: PersonSummary | null;
  placeholder: string;
  action: RowAction;
}

export function holdsEvery(person: PersonSummary, accounts: readonly AttentionItem[]): boolean {
  const id = normalizePersonId(person.person_id);
  return (
    accounts.length > 0 &&
    accounts.every((account) => account.bound_to && normalizePersonId(account.bound_to) === id)
  );
}

function hasEmail(row: ReviewRow): boolean {
  return row.accounts.some((account) => Boolean(account.email?.trim()));
}

function emailHolderIds(row: ReviewRow): Set<string> {
  if (!hasEmail(row)) return new Set();
  return new Set(
    row.accounts.flatMap((account) =>
      account.candidates.map((candidate) => normalizePersonId(candidate.person_id)),
    ),
  );
}

function rowDetail(row: ReviewRow, holders: number, t: TFunction): string {
  const reason = t(`identities.table.reasons.${row.reason}`, { count: holders });
  const [only] = row.accounts;
  if (row.accounts.length === 1 && only) return `${only.source} · ${reason}`;

  const sources = [...new Set(row.accounts.map((account) => account.source))].join(", ");
  const accounts = t("identities.review.row_accounts", { count: row.accounts.length, sources });
  return `${accounts} · ${reason}`;
}

function placeholder(suggested: readonly SuggestedMatch[], holders: number, t: TFunction): string {
  const names = suggested.map(
    ({ person }) => personName(person) ?? t("identities.person.unnamed"),
  );
  const [first, second] = names;
  if (first === undefined || second === undefined) return t("identities.table.choose_person");
  if (new Set(names).size < names.length) {
    return holders > 1
      ? t("identities.table.reasons.shared_email", { count: holders })
      : t("identities.table.choose_person");
  }

  const more = names.length - 2;
  return more > 0
    ? t("identities.table.either_more", { first, second, count: more })
    : t("identities.table.either", { first, second });
}

function rowAction(row: ReviewRow, filled: PersonSummary | null): RowAction {
  if (filled) {
    return holdsEvery(filled, row.accounts)
      ? { kind: "confirm", decision: { kind: "keep" } }
      : { kind: "assign", decision: { kind: "assign", person: filled } };
  }
  return hasEmail(row)
    ? { kind: "choose_first" }
    : { kind: "not_a_person", decision: { kind: "not_a_person" } };
}

export function matchRow(row: ReviewRow, pick: PersonSummary | undefined, t: TFunction): MatchRow {
  const holders = emailHolderIds(row);
  const suggested = row.people.map(({ person }) => ({
    person,
    hasEmail: holders.has(normalizePersonId(person.person_id)),
  }));
  const [onlySuggested] = suggested;
  const filled = pick ?? (suggested.length === 1 && onlySuggested ? onlySuggested.person : null);

  return {
    review: row,
    detail: rowDetail(row, holders.size, t),
    inactive: row.accounts.some(isInactive),
    suggested,
    filled,
    placeholder: placeholder(suggested, holders.size, t),
    action: rowAction(row, filled),
  };
}

export interface BulkConfirm {
  rows: number;
  accounts: AttentionItem[];
  decision: Decision;
}

export function bulkConfirm(rows: readonly MatchRow[]): BulkConfirm {
  const filled = rows.flatMap((row) => (row.filled ? [{ row, person: row.filled }] : []));
  const accounts = filled.flatMap(({ row }) => row.review.accounts);
  const people = new Map(
    filled.flatMap(({ row, person }) =>
      row.review.accounts.map((account) => [accountKey(account), person] as const),
    ),
  );
  return { rows: filled.length, accounts, decision: { kind: "assign_each", people } };
}
