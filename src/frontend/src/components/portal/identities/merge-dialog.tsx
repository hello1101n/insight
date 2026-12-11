import { useState } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { ConfirmDialog } from "@/components/confirm-dialog";
import { PersonLine } from "@/components/portal/identities/person-suggestion";
import { Button, Checkbox, Label, RadioGroup, RadioGroupItem } from "@gears-frontx/ui-kit";
import { personName } from "@/lib/identities/person-display";
import { useCorrectionSequence } from "@/lib/identities/use-correction-sequence";
import { useMergePersons, usePersonAccountsMany } from "@/queries/identity-resolution";

const PREVIEW_ROWS = 5;

export function MergeDialog({
  people,
  onClose,
}: {
  people: readonly PersonSummary[];
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const sequence = useCorrectionSequence();
  const merge = useMergePersons();
  const [keptId, setKeptId] = useState(() => people[0]?.person_id ?? "");
  const [left, setLeft] = useState<ReadonlySet<string>>(new Set());

  const kept = people.find((person) => person.person_id === keptId) ?? people[0];
  const others = people.filter((person) => person !== kept);
  const taking = others.filter((person) => !left.has(person.person_id));
  const moving = usePersonAccountsMany(taking.map((person) => person.person_id));
  const keptName = (kept && personName(kept)) ?? t("identities.person.unnamed");

  const toggle = (personId: string) =>
    setLeft((current) => {
      const next = new Set(current);
      if (!next.delete(personId)) next.add(personId);
      return next;
    });

  const confirm = async () => {
    if (!kept) return;
    const report = await sequence.run(
      taking.map(
        (person) => () =>
          merge.mutateAsync({
            source_person_id: person.person_id,
            target_person_id: kept.person_id,
          }),
      ),
      (outcome) => t("identities.merge.done", { count: outcome.applied, name: keptName }),
    );
    if (report.failure === null) onClose();
  };

  return (
    <ConfirmDialog
      open
      onOpenChange={(open) => !open && onClose()}
      title={t("identities.merge.title")}
      description={t("identities.merge.description")}
      confirmLabel={t("identities.merge.confirm")}
      destructive
      isPending={sequence.running}
      confirmDisabled={taking.length === 0 || !moving.ready || moving.accounts.length === 0}
      error={sequence.failure}
      onConfirm={() => void confirm()}
    >
      <div className="flex flex-col gap-3">
        <SectionLabel>{t("identities.merge.keep")}</SectionLabel>
        <RadioGroup
          value={keptId}
          onValueChange={(value) => setKeptId(String(value))}
          aria-label={t("identities.merge.keep")}
        >
          {people.map((person) => (
            <Label key={person.person_id} className="flex items-center gap-2">
              <RadioGroupItem value={person.person_id} disabled={sequence.running} />
              <PersonLine person={person} />
            </Label>
          ))}
        </RadioGroup>

        {others.length > 1 ? (
          <>
            <SectionLabel>{t("identities.merge.merged")}</SectionLabel>
            {others.map((person) => (
              <Label key={person.person_id} className="flex items-center gap-2">
                <Checkbox
                  checked={!left.has(person.person_id)}
                  disabled={sequence.running}
                  onCheckedChange={() => toggle(person.person_id)}
                />
                <PersonLine person={person} />
              </Label>
            ))}
          </>
        ) : null}

        <MergePreview
          nobody={taking.length === 0}
          moving={moving}
          name={keptName}
        />
      </div>
    </ConfirmDialog>
  );
}

function MergePreview({
  nobody,
  moving,
  name,
}: {
  nobody: boolean;
  moving: ReturnType<typeof usePersonAccountsMany>;
  name: string;
}) {
  const { t } = useTranslation();
  if (nobody) {
    return <p className="text-sm text-muted-foreground">{t("identities.merge.none_chosen")}</p>;
  }
  if (moving.failed) {
    return (
      <div className="flex items-center gap-2 text-sm text-destructive">
        <span>{t("identities.merge.preview_failed")}</span>
        <Button type="button" size="sm" variant="outline" onClick={() => moving.refetch()}>
          {t("common.actions.retry")}
        </Button>
      </div>
    );
  }
  if (!moving.ready) {
    return <p className="text-sm text-muted-foreground">{t("identities.merge.preview_loading")}</p>;
  }

  return (
    <div className="text-sm">
      <p>{t("identities.merge.preview", { count: moving.accounts.length, name })}</p>
      <ul className="mt-1.5 flex flex-col gap-1">
        {moving.accounts.slice(0, PREVIEW_ROWS).map((account) => (
          <li
            key={`${account.source}:${account.source_id}:${account.account_id}`}
            className="truncate font-mono text-xs text-muted-foreground"
          >
            {account.source} · {account.email ?? account.username ?? account.account_id}
          </li>
        ))}
      </ul>
      {moving.accounts.length > PREVIEW_ROWS ? (
        <p className="mt-1 text-xs text-muted-foreground">
          {t("identities.merge.preview_more", { count: moving.accounts.length - PREVIEW_ROWS })}
        </p>
      ) : null}
    </div>
  );
}

function SectionLabel({ children }: { children: React.ReactNode }) {
  return (
    <div className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
      {children}
    </div>
  );
}
