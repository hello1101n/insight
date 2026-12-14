import type { AccountMatch, PersonSummary } from "@/api/identity-client";
import { accountKey } from "@/lib/identities/account-key";
import { normalizePersonId } from "@/lib/metrics/entity";

interface RowLink {
  person?: string;
  acct?: string;
}

export type FindRow =
  | { kind: "person"; key: string; person: PersonSummary }
  | { kind: "account"; key: string; account: AccountMatch };

const personKey = (personId: string) => `person:${normalizePersonId(personId)}`;
const accountRowKey = (key: string) => `account:${key}`;

export function personRow(person: PersonSummary): FindRow {
  return { kind: "person", key: personKey(person.person_id), person };
}

export function accountRow(account: AccountMatch): FindRow {
  return { kind: "account", key: accountRowKey(accountKey(account)), account };
}

export function linkedRowKey({ person, acct }: RowLink): string | null {
  if (person) return personKey(person);
  return acct ? accountRowKey(acct) : null;
}

export function rowSearch(row: FindRow): RowLink {
  return row.kind === "person"
    ? { person: normalizePersonId(row.person.person_id), acct: undefined }
    : { acct: accountKey(row.account), person: undefined };
}
