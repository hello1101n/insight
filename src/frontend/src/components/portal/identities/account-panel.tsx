import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { AccountMatch, PersonSummary } from "@/api/identity-client";
import { AccountHistory } from "@/components/portal/identities/account-history";
import {
  DecisionReport,
  SectionLabel,
  SeparateMenu,
} from "@/components/portal/identities/panel-parts";
import { PersonSuggestion } from "@/components/portal/identities/person-suggestion";
import { PersonLine } from "@/components/portal/person-cell";
import { PersonPicker } from "@/components/portal/person-picker";
import { Badge, Button, ItemGroup } from "@gears-frontx/ui-kit";
import type { DecidedAccount, Decision } from "@/lib/identities/decision";
import { accountLabel, sourceLabel } from "@/lib/identities/review-rows";
import { singlePress } from "@/lib/identities/single-press";
import type { SequenceReport } from "@/lib/identities/use-correction-sequence";
import type { DecideAccounts } from "@/lib/identities/use-decide";
import { normalizePersonId } from "@/lib/metrics/entity";

interface Suggestion {
  person: PersonSummary;
  hasEmail: boolean;
}

function suggestions(
  account: AccountMatch,
  picked: readonly PersonSummary[],
): Suggestion[] {
  const holder = account.person ? normalizePersonId(account.person.person_id) : null;
  const byEmail = account.address_holder;
  const all = [
    ...picked.map((person) => ({ person, hasEmail: false })),
    ...(byEmail ? [{ person: byEmail, hasEmail: true }] : []),
  ];
  const seen = new Set<string>();
  return all.filter(({ person }) => {
    const id = normalizePersonId(person.person_id);
    if (id === holder || seen.has(id)) return false;
    seen.add(id);
    return true;
  });
}

export function AccountPanel({
  account,
  running,
  showTitle,
  onDecide,
}: {
  account: AccountMatch;
  running: boolean;
  showTitle: boolean;
  onDecide: DecideAccounts;
}) {
  const { t } = useTranslation();
  const [picked, setPicked] = useState<PersonSummary[]>([]);
  const [report, setReport] = useState<SequenceReport | null>(null);

  const holder = account.person ?? null;
  const decided: DecidedAccount = { ...account, bound_to: holder?.person_id ?? null };
  const suggested = suggestions(account, picked);
  const known = [...(holder ? [holder] : []), ...suggested.map(({ person }) => person)];

  const decide = async (decision: Decision) => {
    const report = await onDecide([decided], decision);
    if (report) setReport(report);
  };

  return (
    <div className="flex flex-col gap-5">
      <header className="flex flex-col gap-1">
        {showTitle ? (
          <h2 className="truncate text-base font-semibold select-text">
            {accountLabel(account)}
          </h2>
        ) : null}
        <p className="truncate font-mono text-xs text-muted-foreground select-text">
          {sourceLabel(account)}
        </p>
      </header>

      <DecisionReport report={report} />

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.account.holder")}</SectionLabel>
        {holder ? (
          <div className="flex items-center gap-2">
            <PersonLine person={holder} />
            <Badge variant="outline">
              {t(account.bound_by_operator ? "identities.account.by_admin" : "identities.account.automatic")}
            </Badge>
          </div>
        ) : (
          <p className="text-sm text-muted-foreground">
            {t(account.excluded ? "identities.account.excluded" : "identities.account.nobody")}
          </p>
        )}
      </section>

      {suggested.length > 0 ? (
        <section className="flex flex-col gap-2">
          <SectionLabel>{t("identities.review.suggested")}</SectionLabel>
          <ItemGroup className="gap-2" aria-label={t("identities.review.suggested")}>
            {suggested.map(({ person, hasEmail }) => (
              <PersonSuggestion
                key={person.person_id}
                person={person}
                note={hasEmail ? t("identities.account.has_email") : undefined}
                action={t("identities.review.assign", { count: 1 })}
                primary={suggested.length === 1}
                disabled={running}
                onDecide={() => void decide({ kind: "assign", person })}
              />
            ))}
          </ItemGroup>
        </section>
      ) : null}

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.review.someone_else")}</SectionLabel>
        <PersonPicker
          excludeIds={known.map((person) => person.person_id)}
          onPick={(person) =>
            setPicked((current) => [
              person,
              ...current.filter((other) => other.person_id !== person.person_id),
            ])
          }
        />
      </section>

      <div className="flex flex-wrap items-center gap-2">
        {account.excluded ? null : (
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={running}
            {...singlePress(() => void decide({ kind: "not_a_person" }))}
          >
            {t("identities.review.not_a_person", { count: 1 })}
          </Button>
        )}
        <SeparateMenu
          account={decided}
          disabled={running}
          onSeparate={() => void decide({ kind: "separate" })}
        />
      </div>

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.review.history")}</SectionLabel>
        <AccountHistory accountRef={account} known={known} />
      </section>
    </div>
  );
}
