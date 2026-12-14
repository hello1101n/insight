import type { TFunction } from "i18next";

import type { AttentionItem, PersonSummary } from "@/api/identity-client";
import { accountKey, type AccountRef } from "@/lib/identities/account-key";
import type { DecidedAccount, Decision } from "@/lib/identities/decision";
import { personName, personNames } from "@/lib/identities/person-display";
import { isInactive, type ReviewRow } from "@/lib/identities/review-rows";
import { normalizePersonId } from "@/lib/metrics/entity";

// INVARIANT: a roster record describes an employee, so its row never offers Not a person as the one-press action.
const ROSTER_SOURCES: ReadonlySet<string> = new Set(["hr"]);

export interface SuggestedMatch {
  person: PersonSummary;
  hasEmail: boolean;
}

export interface Move {
  from: readonly PersonSummary[];
  count: number;
}

export type RowAction =
  | { kind: "confirm" | "assign" | "not_a_person"; decision: Decision }
  | ({ kind: "move"; to: PersonSummary } & Move)
  | { kind: "choose_first" };

export interface RowOffers {
  notAPerson: boolean;
  merge: readonly PersonSummary[];
  separate: DecidedAccount | undefined;
}

export interface MatchRow {
  key: string;
  label: string;
  subject: string;
  detail: string;
  inactive: boolean;
  accounts: readonly DecidedAccount[];
  suggested: SuggestedMatch[];
  filled: PersonSummary | null;
  staged: boolean;
  placeholder: string;
  action: RowAction | null;
  offers: RowOffers;
}

export function isStaged(pick: PersonSummary | undefined, shown: PersonSummary | null): boolean {
  return pick !== undefined && !(shown && samePerson(pick, shown));
}

export function withPick(
  picks: ReadonlyMap<string, PersonSummary>,
  key: string,
  person: PersonSummary | null,
): ReadonlyMap<string, PersonSummary> {
  const next = new Map(picks);
  if (person) next.set(key, person);
  else next.delete(key);
  return next;
}

export function accountSetKey(row: { key: string; accounts: readonly AccountRef[] }): string {
  return JSON.stringify([row.key, ...row.accounts.map(accountKey).toSorted()]);
}

export function samePerson(left: PersonSummary, right: PersonSummary): boolean {
  return normalizePersonId(left.person_id) === normalizePersonId(right.person_id);
}

export function holdsEvery(person: PersonSummary, accounts: readonly AttentionItem[]): boolean {
  const id = normalizePersonId(person.person_id);
  return (
    accounts.length > 0 &&
    accounts.every((account) => account.bound_to && normalizePersonId(account.bound_to) === id)
  );
}

function holderId(account: DecidedAccount): string | null {
  return account.bound_to ? normalizePersonId(account.bound_to) : null;
}

function leaves(holder: string, account: DecidedAccount, decision: Decision): boolean {
  switch (decision.kind) {
    case "keep":
      return false;
    case "not_a_person":
    case "separate":
      return true;
    case "assign":
      return holder !== normalizePersonId(decision.person.person_id);
    case "assign_each": {
      const to = decision.people.get(accountKey(account));
      return to !== undefined && holder !== normalizePersonId(to.person_id);
    }
  }
}

export function moveOf(
  accounts: readonly DecidedAccount[],
  decision: Decision,
  people: readonly PersonSummary[],
): Move | null {
  const holderOfEachMoved = accounts.flatMap((account) => {
    const holder = holderId(account);
    return holder && leaves(holder, account, decision) ? [holder] : [];
  });
  if (holderOfEachMoved.length === 0) return null;

  const known = new Map(people.map((person) => [normalizePersonId(person.person_id), person]));
  const from = [...new Set(holderOfEachMoved)].map((id) => known.get(id) ?? { person_id: id });
  return { from, count: holderOfEachMoved.length };
}

const NOBODY_LOSES: Move = { from: [], count: 0 };

// SAFETY: Not a person and a new person have no undo, so both ask first even when no person loses an account.
export function askFirst(
  accounts: readonly DecidedAccount[],
  decision: Decision,
  people: readonly PersonSummary[],
): Move | null {
  const move = moveOf(accounts, decision, people);
  if (move) return move;
  return decision.kind === "not_a_person" || decision.kind === "separate" ? NOBODY_LOSES : null;
}

export function holdersChanged(
  snapshot: readonly DecidedAccount[],
  live: readonly DecidedAccount[],
): boolean {
  const now = new Map(live.map((account) => [accountKey(account), holderId(account)]));
  return snapshot.some((account) => now.get(accountKey(account)) !== holderId(account));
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
  const [first, ...rest] = [...new Set(row.accounts.map((account) => account.source))];
  if (row.accounts.length === 1) return `${reason} · ${first}`;

  const sources = rest.length > 0 ? `${first} +${rest.length}` : first;
  const accounts = t("identities.review.row_accounts", { count: row.accounts.length, sources });
  return `${reason} · ${accounts}`;
}

function placeholder(suggested: readonly SuggestedMatch[], t: TFunction): string {
  const names = suggested.map(
    ({ person }) => personName(person) ?? t("identities.person.unnamed"),
  );
  const [first, second] = names;
  if (first === undefined || second === undefined) return t("identities.table.choose_person");
  if (new Set(names).size < names.length) return t("identities.table.choose_person");

  const more = names.length - 2;
  return more > 0
    ? t("identities.table.either_more", { first, second, count: more })
    : t("identities.table.either", { first, second });
}

function rowAction(row: ReviewRow, filled: PersonSummary | null): RowAction {
  if (!filled) {
    const held = row.accounts.some((account) => account.bound_to);
    const roster = row.accounts.some((account) => ROSTER_SOURCES.has(account.source));
    return hasEmail(row) || held || roster
      ? { kind: "choose_first" }
      : { kind: "not_a_person", decision: { kind: "not_a_person" } };
  }
  if (holdsEvery(filled, row.accounts)) return { kind: "confirm", decision: { kind: "keep" } };

  const decision = { kind: "assign", person: filled } as const;
  const move = moveOf(row.accounts, decision, row.people.map(({ person }) => person));
  return move ? { kind: "move", ...move, to: filled } : { kind: "assign", decision };
}

export function matchRow(
  row: ReviewRow,
  pick: PersonSummary | undefined,
  t: TFunction,
): MatchRow {
  const holders = emailHolderIds(row);
  const suggested = row.people.map(({ person }) => ({
    person,
    hasEmail: holders.has(normalizePersonId(person.person_id)),
  }));
  const [onlySuggested] = suggested.length === 1 ? suggested : [];
  const named = onlySuggested && personName(onlySuggested.person) ? onlySuggested.person : null;
  const filled = pick ?? named;
  const [onlyAccount] = row.accounts.length === 1 ? row.accounts : [];

  return {
    key: row.key,
    label: row.label,
    subject: row.label,
    detail: rowDetail(row, holders.size, t),
    inactive: row.accounts.some(isInactive),
    accounts: row.accounts,
    suggested,
    filled,
    staged: isStaged(pick, named),
    placeholder: placeholder(suggested, t),
    action: rowAction(row, filled),
    offers: {
      notAPerson: true,
      merge: suggested.length >= 2 ? suggested.map(({ person }) => person) : [],
      separate: onlyAccount,
    },
  };
}

export function heldToday(move: Move | null, accounts: number, t: TFunction): string | null {
  if (!move || move.count === 0) return null;
  const name = personNames(move.from, t);
  return accounts === 1
    ? t("identities.confirm.held_single", { name })
    : t("identities.confirm.held_several", { name, count: move.count });
}

export function bulkMove(rows: readonly MatchRow[], decision: Decision): Move | null {
  const accounts = rows.flatMap((row) => row.accounts);
  const people = rows.flatMap((row) => row.suggested.map(({ person }) => person));
  return moveOf(accounts, decision, people);
}

export interface BulkConfirm {
  rows: number;
  accounts: DecidedAccount[];
  decision: Decision;
  move: Move | null;
}

export function bulkConfirm(rows: readonly MatchRow[]): BulkConfirm {
  const filled = rows.flatMap((row) => (row.filled ? [{ row, person: row.filled }] : []));
  const accounts = filled.flatMap(({ row }) => row.accounts);
  const people = new Map(
    filled.flatMap(({ row, person }) =>
      row.accounts.map((account) => [accountKey(account), person] as const),
    ),
  );
  const decision = { kind: "assign_each", people } as const;
  return { rows: filled.length, accounts, decision, move: bulkMove(rows, decision) };
}
