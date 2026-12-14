import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { AccountMatch, PersonSummary } from "@/api/identity-client";
import { AccountHistory } from "@/components/portal/identities/account-history";
import { MoveConfirm, type MoveDecision } from "@/components/portal/identities/move-confirm";
import {
  DecisionReport,
  SectionLabel,
  SeparateButton,
} from "@/components/portal/identities/panel-parts";
import { PersonSuggestion } from "@/components/portal/identities/person-suggestion";
import { SomeoneElsePicker } from "@/components/portal/identities/someone-else-picker";
import { PersonLine } from "@/components/portal/person-cell";
import { Badge, Button, ItemGroup } from "@gears-frontx/ui-kit";
import type { DecidedAccount, Decision } from "@/lib/identities/decision";
import { decidedAccount } from "@/lib/identities/find-rows";
import { holdersChanged, type Move, moveOf } from "@/lib/identities/match-rows";
import { accountLabel, sourceLabel } from "@/lib/identities/review-rows";
import { singlePress } from "@/lib/identities/single-press";
import type { SequenceReport } from "@/lib/identities/use-correction-sequence";
import type { DecideAccounts } from "@/lib/identities/use-decide";
import { useSeparateOffered } from "@/lib/identities/use-separate-offered";
import { normalizePersonId } from "@/lib/metrics/entity";

type Moving = Move & { decision: MoveDecision; accounts: readonly DecidedAccount[] };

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
  onDecide,
}: {
  account: AccountMatch;
  running: boolean;
  onDecide: DecideAccounts;
}) {
  const { t } = useTranslation();
  const [picked, setPicked] = useState<PersonSummary[]>([]);
  const [report, setReport] = useState<SequenceReport | null>(null);
  const [moving, setMoving] = useState<Moving | null>(null);

  const holder = account.person ?? null;
  const decided = decidedAccount(account);
  const suggested = suggestions(account, picked);
  const known = [...(holder ? [holder] : []), ...suggested.map(({ person }) => person)];
  const separateOffered = useSeparateOffered(decided);
  if (moving && holdersChanged(moving.accounts, [decided])) setMoving(null);

  const decide = async (decision: Decision, accounts: readonly DecidedAccount[] = [decided]) => {
    const report = await onDecide(accounts, decision);
    if (report) setReport(report);
  };
  const ask = (decision: MoveDecision) => {
    const move = moveOf([decided], decision, known);
    if (move) setMoving({ ...move, decision, accounts: [decided] });
    else void decide(decision);
  };

  return (
    <div className="flex flex-col gap-5">
      <p className="truncate font-mono text-xs text-muted-foreground select-text">
        {sourceLabel(account)}
      </p>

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
                onDecide={() => ask({ kind: "assign", person })}
              />
            ))}
          </ItemGroup>
        </section>
      ) : null}

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.review.someone_else")}</SectionLabel>
        <SomeoneElsePicker
          exclude={known}
          onPick={(person) =>
            setPicked((current) => [
              person,
              ...current.filter((other) => other.person_id !== person.person_id),
            ])
          }
        />
      </section>

      {account.excluded && !separateOffered ? null : (
        <section className="flex flex-col gap-2">
          <SectionLabel>{t("identities.review.other_decisions")}</SectionLabel>
          <div className="flex flex-wrap items-center gap-2">
            {account.excluded ? null : (
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={running}
                {...singlePress(() => ask({ kind: "not_a_person" }))}
              >
                {t("identities.review.not_a_person", { count: 1 })}
              </Button>
            )}
            <SeparateButton
              account={decided}
              disabled={running}
              onSeparate={() => ask({ kind: "separate" })}
            />
          </div>
        </section>
      )}

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.review.history")}</SectionLabel>
        <AccountHistory accountRef={account} known={known} />
      </section>

      {moving ? (
        <MoveConfirm
          label={accountLabel(account)}
          decision={moving.decision}
          from={moving.from}
          count={moving.count}
          running={running}
          onConfirm={() => {
            setMoving(null);
            void decide(moving.decision, moving.accounts);
          }}
          onClose={() => setMoving(null)}
        />
      ) : null}
    </div>
  );
}
