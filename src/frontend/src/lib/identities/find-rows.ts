import type { TFunction } from "i18next";

import type { AccountMatch, PersonSummary } from "@/api/identity-client";
import { accountKey } from "@/lib/identities/account-key";
import type { DecidedAccount } from "@/lib/identities/decision";
import {
  type MatchRow,
  type RowAction,
  type SuggestedMatch,
  samePerson,
} from "@/lib/identities/match-rows";
import { accountLabel, sourceLabel } from "@/lib/identities/review-rows";

export interface AccountMatchRow extends MatchRow {
  account: AccountMatch;
}

export function decidedAccount(account: AccountMatch): DecidedAccount {
  return { ...account, bound_to: account.person?.person_id ?? null };
}

function suggestions(account: AccountMatch): SuggestedMatch[] {
  const current = account.person ?? null;
  const byEmail = account.address_holder ?? null;
  if (current && byEmail && samePerson(current, byEmail)) return [{ person: current, hasEmail: true }];
  return [
    ...(current ? [{ person: current, hasEmail: false }] : []),
    ...(byEmail ? [{ person: byEmail, hasEmail: true }] : []),
  ];
}

function accountAction(current: PersonSummary | null, filled: PersonSummary | null): RowAction | null {
  if (!filled || (current && samePerson(current, filled))) return null;
  return current
    ? { kind: "move", from: current, to: filled }
    : { kind: "assign", decision: { kind: "assign", person: filled } };
}

export function accountMatchRow(
  account: AccountMatch,
  pick: PersonSummary | undefined,
  t: TFunction,
): AccountMatchRow {
  const current = account.person ?? null;
  const offered = !current && !account.excluded ? (account.address_holder ?? null) : null;
  const filled = pick ?? current ?? offered;
  const decided = decidedAccount(account);

  return {
    key: accountKey(account),
    label: accountLabel(account),
    account,
    detail: sourceLabel(account),
    inactive: false,
    accounts: [decided],
    suggested: suggestions(account),
    filled,
    placeholder: t(
      account.excluded ? "identities.accounts.not_a_person" : "identities.table.choose_person",
    ),
    action: accountAction(current, filled),
    offers: { notAPerson: !account.excluded, merge: [], separate: decided },
  };
}
