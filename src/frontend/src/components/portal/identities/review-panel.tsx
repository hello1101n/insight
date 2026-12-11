import { Ellipsis, TriangleAlert } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { AttentionItem, PersonSummary } from "@/api/identity-client";
import { MergeDialog } from "@/components/portal/identities/merge-dialog";
import { PersonSuggestion } from "@/components/portal/identities/person-suggestion";
import { ReviewAccounts, SectionLabel } from "@/components/portal/identities/review-accounts";
import { OutcomeAlert } from "@/components/portal/outcome-alert";
import { PersonPicker } from "@/components/portal/person-picker";
import {
  Alert,
  AlertDescription,
  Button,
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
  ItemGroup,
} from "@gears-frontx/ui-kit";
import { accountKey } from "@/lib/identities/account-key";
import { detachOffered } from "@/lib/identities/cases";
import type { Decision } from "@/lib/identities/decision";
import { personName } from "@/lib/identities/person-display";
import type { ReviewRow, SuggestedPerson } from "@/lib/identities/review-rows";
import type { SequenceReport } from "@/lib/identities/use-correction-sequence";
import type { DecideAccounts } from "@/lib/identities/use-decide";
import { normalizePersonId } from "@/lib/metrics/entity";
import { usePersonAccounts } from "@/queries/identity-resolution";

function holdsEvery(person: PersonSummary, accounts: readonly AttentionItem[]): boolean {
  const id = normalizePersonId(person.person_id);
  return (
    accounts.length > 0 &&
    accounts.every((account) => account.bound_to && normalizePersonId(account.bound_to) === id)
  );
}

export function ReviewPanel({
  row,
  running,
  showTitle = true,
  onDecide,
}: {
  row: ReviewRow;
  running: boolean;
  showTitle?: boolean;
  onDecide: DecideAccounts;
}) {
  const { t } = useTranslation();
  const [unchecked, setUnchecked] = useState<ReadonlySet<string>>(new Set());
  const [picked, setPicked] = useState<PersonSummary[]>([]);
  const [report, setReport] = useState<SequenceReport | null>(null);
  const [merging, setMerging] = useState(false);

  const checked = row.accounts.filter((account) => !unchecked.has(accountKey(account)));
  const people: SuggestedPerson[] = [
    ...picked.map((person) => ({ person, holds: false })),
    ...row.people,
  ];
  const idle = !running && checked.length > 0;

  const decide = async (decision: Decision) => {
    setReport(await onDecide(checked, decision));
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
    return t("identities.review.keep_with", { name });
  };

  return (
    <div className="flex flex-col gap-5">
      <header className="flex flex-col gap-1">
        {showTitle ? (
          <h2 className="truncate text-base font-semibold select-text">{row.label}</h2>
        ) : null}
        {row.reason === "other" ? null : (
          <p className="text-sm text-muted-foreground">
            {t(`identities.reasons.${row.reason}.sentence`)}
          </p>
        )}
      </header>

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
                onDecide={() => void decide({ kind: "assign", person })}
              />
            ))}
          </ItemGroup>
        </section>
      ) : null}

      <section className="flex flex-col gap-2">
        <SectionLabel>{t("identities.review.someone_else")}</SectionLabel>
        <PersonPicker
          excludeIds={people.map(({ person }) => person.person_id)}
          onPick={(person) =>
            setPicked((current) => [
              person,
              ...current.filter((other) => other.person_id !== person.person_id),
            ])
          }
        />
      </section>

      <div className="flex flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={!idle}
          onClick={() => void decide({ kind: "not_a_person" })}
        >
          {t("identities.review.not_a_person", { count: checked.length })}
        </Button>
        {people.length >= 2 ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={running}
            onClick={() => setMerging(true)}
          >
            {t("identities.review.merge")}
          </Button>
        ) : null}
        <SeparateMenu
          account={checked.length === 1 ? checked[0] : undefined}
          disabled={!idle}
          onSeparate={() => void decide({ kind: "separate" })}
        />
      </div>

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
    </div>
  );
}

function DecisionReport({ report }: { report: SequenceReport | null }) {
  if (report?.failure == null) return null;
  if (report.outcome.items.length > 0) return <OutcomeAlert outcome={report.outcome} />;
  return (
    <Alert variant="destructive">
      <TriangleAlert />
      <AlertDescription>{report.failure}</AlertDescription>
    </Alert>
  );
}

function SeparateMenu({
  account,
  disabled,
  onSeparate,
}: {
  account: AttentionItem | undefined;
  disabled: boolean;
  onSeparate: () => void;
}) {
  const { t } = useTranslation();
  const holder = account?.bound_to ?? null;
  const owned = usePersonAccounts(account ? holder : null);
  if (!account || !detachOffered(holder, owned.data?.accounts.length)) return null;

  return (
    <DropdownMenu>
      <DropdownMenuTrigger
        render={
          <Button type="button" variant="ghost" size="sm" icon={<Ellipsis />}>
            {t("identities.review.more")}
          </Button>
        }
      />
      <DropdownMenuContent align="end">
        <DropdownMenuItem disabled={disabled} onClick={onSeparate}>
          <span className="flex flex-col">
            <span>{t("identities.review.separate")}</span>
            <span className="text-xs text-muted-foreground">
              {t("identities.review.separate_description")}
            </span>
          </span>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  );
}
