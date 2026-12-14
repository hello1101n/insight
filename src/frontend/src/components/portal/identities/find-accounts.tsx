import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { AccountMatch, PersonSummary } from "@/api/identity-client";
import { MatchTable } from "@/components/portal/identities/match-table";
import { SectionLabel } from "@/components/portal/identities/panel-parts";
import { rowActionOf, rowPickerOf } from "@/components/portal/identities/row-action";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { ComingSoon } from "@/components/widgets/coming-soon";
import { accountKey } from "@/lib/identities/account-key";
import type { Decision } from "@/lib/identities/decision";
import { accountMatchRow } from "@/lib/identities/find-rows";
import type { MatchRow } from "@/lib/identities/match-rows";
import type { DecideAccounts } from "@/lib/identities/use-decide";

type Picks = ReadonlyMap<string, PersonSummary>;

interface AccountsList {
  isPending: boolean;
  isError: boolean;
  isPlaceholderData: boolean;
  hasNextPage: boolean;
  isFetchingNextPage: boolean;
  fetchNextPage: () => unknown;
  refetch: () => unknown;
}

export function FindAccounts({
  accounts,
  list,
  withheld,
  selected,
  running,
  decide,
  searchRef,
  onOpen,
}: {
  accounts: readonly AccountMatch[];
  list: AccountsList;
  withheld: boolean;
  selected: string | null;
  running: boolean;
  decide: DecideAccounts;
  searchRef: React.RefObject<HTMLInputElement | null>;
  onOpen: (key: string) => void;
}) {
  const { t } = useTranslation();
  const area = useRef<HTMLElement>(null);
  const focusAfter = useRef<string | null>(null);
  const [picks, setPicks] = useState<Picks>(new Map());
  const [deciding, setDeciding] = useState<string | null>(null);

  const rows = accounts.map((account) => accountMatchRow(account, picks.get(accountKey(account)), t));
  const keys = new Set(rows.map((row) => row.key));
  const settled = !list.isPending && !list.isPlaceholderData;
  if (settled && [...picks.keys()].some((key) => !keys.has(key))) {
    setPicks(new Map([...picks].filter(([key]) => keys.has(key))));
  }

  useEffect(() => {
    const key = focusAfter.current;
    if (key === null || running || rowActionOf(area.current, key)) return;
    focusAfter.current = null;
    if (document.activeElement !== document.body) return;
    (rowPickerOf(area.current, key) ?? searchRef.current)?.focus();
  });

  const decideRow = async (row: MatchRow, decision: Decision) => {
    if (running) return;
    focusAfter.current = row.key;
    setDeciding(row.key);
    const report = await decide(row.accounts, decision);
    setDeciding(null);
    if (report?.failure !== null) {
      focusAfter.current = null;
      return;
    }
    setPicks((current) => {
      const next = new Map(current);
      next.delete(row.key);
      return next;
    });
  };

  if (list.isError) {
    return (
      <ComingSoon
        variant="row"
        state="error"
        label={t("identities.accounts.failed")}
        onRetry={() => void list.refetch()}
      />
    );
  }
  if (list.isPending) return <CenteredSpinner className="min-h-24 flex-1" />;
  if (rows.length === 0) return null;

  return (
    <section ref={area} className="flex flex-col gap-2">
      <SectionLabel>
        <h2>{t("identities.accounts.list")}</h2>
      </SectionLabel>
      {withheld ? (
        <p className="text-sm text-muted-foreground">{t("identities.accounts.withheld")}</p>
      ) : null}
      <MatchTable
        label={t("identities.accounts.list")}
        rows={rows}
        inlineAction
        opened={selected}
        className="max-h-[75svh]"
        running={running}
        deciding={deciding}
        next={{
          hasNext: list.hasNextPage,
          loading: list.isFetchingNextPage,
          load: () => void list.fetchNextPage(),
        }}
        onPick={(row, person) => setPicks((current) => new Map(current).set(row.key, person))}
        onDecide={(row, decision) => void decideRow(row, decision)}
        onOpen={(row) => onOpen(row.key)}
      />
      <p aria-live="polite" className="shrink-0 text-sm text-muted-foreground">
        {list.isFetchingNextPage ? t("identities.accounts.loading_more") : null}
      </p>
    </section>
  );
}
