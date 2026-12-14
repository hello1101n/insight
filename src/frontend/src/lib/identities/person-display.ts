import type { TFunction } from "i18next";

import { LOCALE } from "@/config/constants";

const NAME_LIST = new Intl.ListFormat(LOCALE, { type: "conjunction" });

export interface PersonNaming {
  display_name?: string | null;
  username?: string | null;
  email?: string | null;
}

export function personName(person: PersonNaming): string | null {
  return (
    person.display_name?.trim() ||
    person.username?.trim() ||
    person.email?.trim() ||
    null
  );
}

export function personDetail(person: PersonNaming & { job_title?: string | null }): string {
  const name = personName(person);
  return [person.job_title, person.email]
    .map((value) => value?.trim())
    .filter((value): value is string => Boolean(value) && value !== name)
    .join(" · ");
}

export function personNames(people: readonly PersonNaming[], t: TFunction): string {
  const named = people.map(personName).filter((name) => name !== null);
  const unnamed = people.length - named.length;
  if (unnamed === 0) return NAME_LIST.format(named);
  return NAME_LIST.format([...named, t("identities.person.unnamed_people", { count: unnamed })]);
}

export function personDisplayName(
  person: PersonNaming & { person_id: string },
): string {
  return personName(person) ?? person.person_id;
}
