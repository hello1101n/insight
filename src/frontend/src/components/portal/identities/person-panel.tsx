import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { AccountMatch, PersonAccountEntry, PersonSummary } from "@/api/identity-client";
import { AccountPicker } from "@/components/portal/identities/account-picker";
import { AdminRoleControl } from "@/components/portal/identities/admin-role-control";
import { MergeDialog } from "@/components/portal/identities/merge-dialog";
import {
  DecisionReport,
  PersonPickDialog,
  SectionLabel,
} from "@/components/portal/identities/panel-parts";
import { PersonAccounts } from "@/components/portal/identities/person-accounts";
import { PersonMarks } from "@/components/portal/person-cell";
import { PersonId } from "@/components/portal/person-id";
import { ConfirmDialog } from "@/components/confirm-dialog";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { ComingSoon } from "@/components/widgets/coming-soon";
import { Button } from "@gears-frontx/ui-kit";
import { accountKey } from "@/lib/identities/account-key";
import type { DecidedAccount, Decision } from "@/lib/identities/decision";
import { personName } from "@/lib/identities/person-display";
import { normalizePersonId } from "@/lib/metrics/entity";
import { accountLabel } from "@/lib/identities/review-rows";
import type { SequenceReport } from "@/lib/identities/use-correction-sequence";
import type { DecideAccounts } from "@/lib/identities/use-decide";
import { usePersonAccounts } from "@/queries/identity-resolution";

type Step =
  | { kind: "idle" }
  | { kind: "reassign"; account: PersonAccountEntry }
  | { kind: "move"; account: DecidedAccount; from: PersonSummary; to: PersonSummary }
  | { kind: "merge_pick" }
  | { kind: "merge"; other: PersonSummary };

export function PersonPanel({
  person,
  running,
  showTitle,
  onDecide,
  onMerged,
}: {
  person: PersonSummary;
  running: boolean;
  showTitle: boolean;
  onDecide: DecideAccounts;
  onMerged: (kept: PersonSummary) => void;
}) {
  const { t } = useTranslation();
  const owned = usePersonAccounts(person.person_id);
  const [step, setStep] = useState<Step>({ kind: "idle" });
  const [report, setReport] = useState<SequenceReport | null>(null);

  const name = personName(person) ?? t("identities.person.unnamed");
  const accounts = owned.data?.accounts ?? [];
  const close = () => setStep({ kind: "idle" });
  const decide = async (chosen: readonly DecidedAccount[], decision: Decision) => {
    close();
    const report = await onDecide(chosen, decision);
    if (report) setReport(report);
  };
  const held = (account: PersonAccountEntry): DecidedAccount => ({
    ...account,
    bound_to: person.person_id,
  });
  const add = (account: AccountMatch) => {
    const from = account.person;
    const chosen = { ...account, bound_to: from?.person_id ?? null };
    if (from && normalizePersonId(from.person_id) !== normalizePersonId(person.person_id)) {
      setStep({ kind: "move", account: chosen, from, to: person });
      return;
    }
    void decide([chosen], { kind: "assign", person });
  };
  const nameOf = (other: PersonSummary) => personName(other) ?? t("identities.person.unnamed");

  return (
    <div className="flex flex-col gap-5">
      <header className="flex flex-col gap-1">
        <div className="flex min-w-0 items-center gap-2">
          {showTitle ? (
            <h2 className="truncate text-base font-semibold select-text">{name}</h2>
          ) : null}
          <PersonMarks person={person} />
        </div>
        <div className="flex flex-wrap items-center gap-1 text-muted-foreground">
          <PersonId id={person.person_id} />
          <AdminRoleControl key={person.person_id} personId={person.person_id} />
        </div>
      </header>

      <DecisionReport report={report} />

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.person.accounts", { count: accounts.length })}</SectionLabel>
        {owned.isLoading ? (
          <CenteredSpinner className="min-h-16" />
        ) : owned.isError ? (
          <ComingSoon
            variant="card"
            state="error"
            label={t("identities.person.accounts_failed")}
            onRetry={() => void owned.refetch()}
          />
        ) : (
          <PersonAccounts
            personId={person.person_id}
            accounts={accounts}
            running={running}
            onDecide={(account, decision) => void decide([held(account)], decision)}
            onReassign={(account) => setStep({ kind: "reassign", account })}
          />
        )}
      </section>

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.person.add_account")}</SectionLabel>
        <AccountPicker
          placeholder={t("identities.person.find_account")}
          excludeKeys={accounts.map(accountKey)}
          disabled={running}
          onPick={add}
        />
      </section>

      <div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={running}
          onClick={() => setStep({ kind: "merge_pick" })}
        >
          {t("identities.person.merge")}
        </Button>
      </div>

      {step.kind === "reassign" ? (
        <PersonPickDialog
          title={t("identities.person.reassign_title", { label: accountLabel(step.account) })}
          excludeIds={[person.person_id]}
          onPick={(other) =>
            setStep({ kind: "move", account: held(step.account), from: person, to: other })
          }
          onClose={close}
        />
      ) : null}
      {step.kind === "move" ? (
        <ConfirmDialog
          open
          onOpenChange={(open) => !open && close()}
          title={t("identities.person.move_title", {
            label: accountLabel(step.account),
            name: nameOf(step.to),
          })}
          description={t("identities.person.move_description", { name: nameOf(step.from) })}
          confirmLabel={t("identities.person.move_confirm")}
          isPending={running}
          onConfirm={() => void decide([step.account], { kind: "assign", person: step.to })}
        />
      ) : null}
      {step.kind === "merge_pick" ? (
        <PersonPickDialog
          title={t("identities.person.merge_title", { name })}
          excludeIds={[person.person_id]}
          onPick={(other) => setStep({ kind: "merge", other })}
          onClose={close}
        />
      ) : null}
      {step.kind === "merge" ? (
        <MergeDialog people={[person, step.other]} onMerged={onMerged} onClose={close} />
      ) : null}
    </div>
  );
}
