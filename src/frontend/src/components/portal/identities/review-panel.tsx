import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { AttentionItem, PersonSummary } from "@/api/identity-client";
import { MergeDialog } from "@/components/portal/identities/merge-dialog";
import { MoveConfirm, type MoveDecision } from "@/components/portal/identities/move-confirm";
import { PersonSuggestion } from "@/components/portal/identities/person-suggestion";
import {
  DecisionReport,
  SectionLabel,
  SeparateButton,
} from "@/components/portal/identities/panel-parts";
import { ReviewAccounts } from "@/components/portal/identities/review-accounts";
import { SomeoneElsePicker } from "@/components/portal/identities/someone-else-picker";
import { Button, ItemGroup } from "@gears-frontx/ui-kit";
import { accountKey } from "@/lib/identities/account-key";
import type { Decision } from "@/lib/identities/decision";
import { askFirst, holdersChanged, holdsEvery, type Move } from "@/lib/identities/match-rows";
import { personName } from "@/lib/identities/person-display";
import type { ReviewRow, SuggestedPerson } from "@/lib/identities/review-rows";
import { singlePress } from "@/lib/identities/single-press";
import type { SequenceReport } from "@/lib/identities/use-correction-sequence";
import type { DecideAccounts } from "@/lib/identities/use-decide";

type Moving = Move & { decision: MoveDecision; accounts: readonly AttentionItem[] };

export function ReviewPanel({
  row,
  running,
  onDecide,
}: {
  row: ReviewRow;
  running: boolean;
  onDecide: DecideAccounts;
}) {
  const { t } = useTranslation();
  const [unchecked, setUnchecked] = useState<ReadonlySet<string>>(new Set());
  const [picked, setPicked] = useState<PersonSummary[]>([]);
  const [report, setReport] = useState<SequenceReport | null>(null);
  const [merging, setMerging] = useState(false);
  const [moving, setMoving] = useState<Moving | null>(null);

  // INVARIANT: a row with one account shows no checkbox, so a tick removed before a refetch cannot block it.
  const checked =
    row.accounts.length === 1 ? row.accounts : row.accounts.filter((account) => !unchecked.has(accountKey(account)));
  const people: SuggestedPerson[] = [
    ...picked.map((person) => ({ person, holds: false })),
    ...row.people,
  ];
  const idle = !running && checked.length > 0;
  if (moving && holdersChanged(moving.accounts, row.accounts)) setMoving(null);

  const decide = async (decision: Decision, accounts: readonly AttentionItem[] = checked) => {
    const report = await onDecide(accounts, decision);
    if (report) setReport(report);
  };
  const ask = (decision: MoveDecision) => {
    const move = askFirst(checked, decision, row.people.map((each) => each.person));
    if (move) setMoving({ ...move, decision, accounts: checked });
    else void decide(decision);
  };
  const toggle = (key: string) =>
    setUnchecked((current) => {
      const next = new Set(current);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  const actionFor = (person: PersonSummary) => {
    if (!holdsEvery(person, checked)) {
      return t("identities.review.assign", { count: checked.length });
    }
    const name = personName(person) ?? t("identities.person.unnamed");
    return t("identities.review.confirm_person", { name });
  };

  return (
    <div className="flex flex-col gap-5">
      {row.reason === "other" ? null : (
        <p className="text-sm text-muted-foreground">
          {t(`identities.reasons.${row.reason}.sentence`)}
        </p>
      )}

      <DecisionReport report={report} />
      {checked.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t("identities.review.none_checked")}</p>
      ) : null}

      {people.length > 0 ? (
        <section className="flex flex-col gap-2">
          <SectionLabel>{t("identities.review.suggested")}</SectionLabel>
          <ItemGroup className="gap-2" aria-label={t("identities.review.suggested")}>
            {people.map(({ person }) => (
              <PersonSuggestion
                key={person.person_id}
                person={person}
                action={actionFor(person)}
                primary={people.length === 1}
                disabled={!idle}
                onDecide={() => ask({ kind: "assign", person })}
              />
            ))}
          </ItemGroup>
          {people.length >= 2 ? (
            <Button
              type="button"
              variant="outline"
              size="sm"
              className="self-start"
              disabled={running}
              onClick={() => setMerging(true)}
            >
              {t("identities.review.merge")}
            </Button>
          ) : null}
        </section>
      ) : null}

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.review.someone_else")}</SectionLabel>
        <SomeoneElsePicker
          label={t("identities.review.someone_else")}
          exclude={people.map(({ person }) => person)}
          onPick={(person) =>
            setPicked((current) => [
              person,
              ...current.filter((other) => other.person_id !== person.person_id),
            ])
          }
        />
      </section>

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.review.other_decisions")}</SectionLabel>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={!idle}
            {...singlePress(() => ask({ kind: "not_a_person" }))}
          >
            {t("identities.review.not_a_person", { count: checked.length })}
          </Button>
          <SeparateButton
            account={checked.length === 1 ? checked[0] : undefined}
            disabled={!idle}
            onSeparate={() => ask({ kind: "separate" })}
          />
        </div>
      </section>

      <ReviewAccounts
        accounts={row.accounts}
        byEmail={row.key.startsWith("email:")}
        people={people.map(({ person }) => person)}
        unchecked={unchecked}
        onToggle={toggle}
      />

      {merging ? (
        <MergeDialog
          people={people.map(({ person }) => person)}
          onClose={() => setMerging(false)}
        />
      ) : null}

      {moving ? (
        <MoveConfirm
          label={row.label}
          accounts={moving.accounts}
          decision={moving.decision}
          from={moving.from}
          count={moving.count}
          among={moving.among}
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
