import { useEffect, useRef, useState } from "react";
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
import { accountLabel } from "@/lib/identities/account-display";
import type { DecidedAccount, Decision } from "@/lib/identities/decision";
import { decidedAccount } from "@/lib/identities/find-rows";
import { askFirst, holdersChanged, type Move } from "@/lib/identities/match-rows";
import { personDisplayName } from "@/lib/identities/person-display";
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

function suggestions(account: AccountMatch): Suggestion[] {
  const holder = account.person ? normalizePersonId(account.person.person_id) : null;
  const byEmail = account.address_holder;
  if (!byEmail || normalizePersonId(byEmail.person_id) === holder) return [];
  return [{ person: byEmail, hasEmail: true }];
}

function accountState(account: AccountMatch): string {
  return JSON.stringify([account.person?.person_id ?? null, account.excluded, account.bound_by_operator]);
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
  const [staged, setStaged] = useState<PersonSummary | null>(null);
  const [report, setReport] = useState<SequenceReport | null>(null);
  const [moving, setMoving] = useState<Moving | null>(null);
  const [decidedFrom, setDecidedFrom] = useState<string | null>(null);
  const root = useRef<HTMLDivElement>(null);

  const holder = account.person ?? null;
  const decided = decidedAccount(account);
  const suggested = suggestions(account);
  const known = [...(holder ? [holder] : []), ...suggested.map(({ person }) => person)];
  const separateOffered = useSeparateOffered(decided);
  const changed = decidedFrom !== null && decidedFrom !== accountState(account);
  if (moving && holdersChanged(moving.accounts, [decided])) setMoving(null);

  useEffect(() => {
    // SAFETY: the button that decided can leave with the change, so the focus stays in the drawer instead of the page behind it.
    if (changed && document.activeElement === document.body) {
      root.current?.closest<HTMLElement>("[role=dialog]")?.focus();
    }
  }, [changed]);

  const decide = async (decision: Decision, accounts: readonly DecidedAccount[] = [decided]) => {
    const report = await onDecide(accounts, decision);
    if (report) setReport(report);
    if (report?.failure !== null) return;
    setStaged(null);
    setDecidedFrom(accountState(account));
  };
  const pickLabel = t(holder ? "identities.review.someone_else" : "identities.account.assign_to");
  const ask = (decision: MoveDecision) => {
    const move = askFirst([decided], decision, known);
    if (move) setMoving({ ...move, decision, accounts: [decided] });
    else void decide(decision);
  };

  return (
    <div ref={root} className="flex flex-col gap-5">
      <DecisionReport report={report} />

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.account.holder")}</SectionLabel>
        {holder ? (
          <div className="flex items-center gap-2">
            <PersonLine person={holder} />
            <Badge variant="outline">
              {t(account.bound_by_operator ? "identities.account.by_admin" : "identities.account.automatic")}
            </Badge>
            {account.bound_by_operator ? null : (
              <Button
                type="button"
                size="sm"
                className="ms-auto"
                disabled={running}
                {...singlePress(() => void decide({ kind: "keep", person: holder }))}
              >
                {t("identities.table.confirm")}
              </Button>
            )}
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
        <SectionLabel>{pickLabel}</SectionLabel>
        <div className="flex items-center gap-2">
          <div className="min-w-0 flex-1">
            <SomeoneElsePicker
              label={pickLabel}
              exclude={known}
              value={staged}
              onPick={setStaged}
              onRevert={staged ? () => setStaged(null) : undefined}
            />
          </div>
          <Button
            type="button"
            size="sm"
            disabled={running || !staged}
            aria-label={staged ? t("identities.account.assign_pick", { name: personDisplayName(staged) }) : undefined}
            {...singlePress(() => staged && ask({ kind: "assign", person: staged }))}
          >
            {t("identities.table.assign")}
          </Button>
        </div>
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
