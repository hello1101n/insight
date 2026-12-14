import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { AccountPanel } from "@/components/portal/identities/account-panel";
import { AccountSummary } from "@/components/portal/identities/account-summary";
import { PersonPanel } from "@/components/portal/identities/person-panel";
import { PickList } from "@/components/portal/identities/pick-list";
import { SplitView } from "@/components/portal/identities/split-view";
import { PersonFace } from "@/components/portal/person-cell";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { ComingSoon } from "@/components/widgets/coming-soon";
import { Button } from "@gears-frontx/ui-kit";
import { useDebouncedValue } from "@/hooks/use-debounced-value";
import { accountKey, parseAccountKey } from "@/lib/identities/account-key";
import {
  accountRow,
  type FindRow,
  linkedRowKey,
  personRow,
  rowSearch,
} from "@/lib/identities/find-rows";
import { focusFirstAction } from "@/lib/identities/panel-focus";
import { personName } from "@/lib/identities/person-display";
import { accountLabel } from "@/lib/identities/review-rows";
import { type DecideAccounts, useDecide } from "@/lib/identities/use-decide";
import type { ListHandle } from "@/lib/identities/use-keyboard-list";
import { normalizePersonId } from "@/lib/metrics/entity";
import { usePortalSearch, useSetPortalSearch } from "@/lib/portal/portal-search";
import { useShellLayout } from "@/lib/portal/use-shell-layout";
import {
  SEARCH_DEBOUNCE_MS,
  useAccountList,
  usePersonList,
} from "@/queries/identity-resolution";

const PEOPLE_PREVIEW = 5;

const MISSING = {
  person: {
    loading: "identities.people.loading",
    failed: "identities.people.load_failed",
    gone: "identities.people.not_found",
  },
  account: {
    loading: "identities.account.loading",
    failed: "identities.account.load_failed",
    gone: "identities.account.not_found",
  },
} as const;

interface Linked {
  row: FindRow | undefined;
  loading: boolean;
  failed: boolean;
}

function useLinkedPerson(personId: string | null): Linked {
  const wanted = personId === null ? null : normalizePersonId(personId);
  const found = usePersonList(wanted ?? "", "match", "identities");
  const person = found.data?.pages
    .flatMap((page) => page.items)
    .find((each) => normalizePersonId(each.person_id) === wanted);
  return { row: person && personRow(person), loading: found.isLoading, failed: found.isError };
}

function useLinkedAccount(acct: string | null): Linked {
  const ref = parseAccountKey(acct ?? undefined);
  const found = useAccountList(ref?.account_id ?? "", "match", ref ? [ref.source] : []);
  const wanted = ref ? accountKey(ref) : null;
  const account = found.data?.pages
    .flatMap((page) => page.items)
    .find((each) => accountKey(each) === wanted);
  return { row: account && accountRow(account), loading: found.isLoading, failed: found.isError };
}

export function FindScope({ query, sources }: { query: string; sources: readonly string[] }) {
  const { t } = useTranslation();
  const link = usePortalSearch();
  const setSearch = useSetPortalSearch();
  const wide = useShellLayout() === "wide";
  const decision = useDecide();
  const list = useRef<ListHandle>(null);
  const panel = useRef<HTMLDivElement>(null);
  const revealAt = useRef<number | null>(null);
  const [allPeopleFor, setAllPeopleFor] = useState<string | null>(null);

  const debounced = useDebouncedValue(query, SEARCH_DEBOUNCE_MS);
  const roster = usePersonList(debounced, "browse", "roster");
  const search = useAccountList(debounced, "browse", sources);
  const people = roster.data?.pages.flatMap((page) => page.items.map(personRow)) ?? [];
  const accountPages = search.data?.pages ?? [];
  const accounts = accountPages.flatMap((page) => page.items.map(accountRow));
  const withheld = accountPages.some((page) => page.address_holders_withheld === true);

  const shownPeople = allPeopleFor === debounced ? people : people.slice(0, PEOPLE_PREVIEW);
  const showMorePeople = () => {
    revealAt.current = shownPeople.length;
    setAllPeopleFor(debounced);
    if (shownPeople.length === people.length) void roster.fetchNextPage();
  };
  useEffect(() => {
    const revealed = revealAt.current === null ? undefined : shownPeople[revealAt.current];
    if (!revealed) return;
    revealAt.current = null;
    list.current?.focusRow(revealed.key);
  });

  const rows = [...people, ...accounts];
  const byKey = (key: string | null) => rows.find((row) => row.key === key);
  const linkedKey = linkedRowKey(link);
  const selectedKey = linkedKey ?? (shownPeople[0] ?? accounts[0])?.key ?? null;
  const listed = byKey(selectedKey);
  const linkedPerson = useLinkedPerson(
    link.person && !listed && !roster.isPending ? link.person : null,
  );
  const linkedAccount = useLinkedAccount(
    !link.person && link.acct && !listed && !search.isPending ? link.acct : null,
  );
  const linked = link.person ? linkedPerson : linkedAccount;
  const selected = listed ?? linked.row;

  const select = (row: FindRow | undefined) => {
    if (row) setSearch(rowSearch(row), { replace: true });
  };
  const decide: DecideAccounts = async (chosen, choice) => {
    const report = await decision.decide(chosen, choice);
    if (wide && selectedKey) list.current?.focusRow(selectedKey);
    return report;
  };

  if (roster.isLoading || search.isLoading) return <CenteredSpinner className="min-h-[60vh]" />;

  const panelFor = (row: FindRow, showTitle: boolean) =>
    row.kind === "person" ? (
      <PersonPanel
        key={row.key}
        person={row.person}
        running={decision.running}
        showTitle={showTitle}
        onDecide={decide}
        onMerged={(kept) => select(personRow(kept))}
      />
    ) : (
      <AccountPanel
        key={row.key}
        account={row.account}
        running={decision.running}
        showTitle={showTitle}
        onDecide={decide}
      />
    );
  const titleOf = (row: FindRow) =>
    row.kind === "person"
      ? (personName(row.person) ?? t("identities.person.unnamed"))
      : accountLabel(row.account);
  const words = MISSING[link.person ? "person" : "account"];
  const missing = (
    <p className="text-sm text-muted-foreground">
      {t(linked.loading ? words.loading : linked.failed ? words.failed : words.gone)}
    </p>
  );
  const missingTitle = link.person
    ? t("identities.person.unnamed")
    : (parseAccountKey(link.acct)?.account_id ?? link.acct ?? "");

  const failed = roster.isError || search.isError;
  const morePeople = shownPeople.length < people.length || roster.hasNextPage;

  return (
    <SplitView
      panelRef={panel}
      placeholder={null}
      detail={
        selected
          ? {
              title: titleOf(selected),
              open: linkedKey !== null,
              body: (showTitle) => panelFor(selected, showTitle),
            }
          : linkedKey
            ? { title: missingTitle, open: true, body: () => missing }
            : null
      }
      onEscape={() => selectedKey && list.current?.focusRow(selectedKey)}
      onClose={() => setSearch({ person: undefined, acct: undefined }, { replace: true })}
      list={
        <>
          {roster.isError ? (
            <ComingSoon
              variant="row"
              state="error"
              label={t("identities.people.failed")}
              onRetry={() => void roster.refetch()}
            />
          ) : null}
          {search.isError ? (
            <ComingSoon
              variant="row"
              state="error"
              label={t("identities.accounts.failed")}
              onRetry={() => void search.refetch()}
            />
          ) : null}
          {rows.length === 0 && !failed ? (
            <p className="p-4 text-sm text-muted-foreground">
              {t(debounced.trim() ? "identities.find.no_matches" : "identities.find.none")}
            </p>
          ) : null}
          {rows.length === 0 ? null : (
            <PickList
              ref={list}
              label={t("identities.find.list")}
              sections={[
                {
                  label: t("identities.people.list"),
                  rows: shownPeople,
                  footer: morePeople ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      disabled={roster.isFetchingNextPage}
                      onClick={showMorePeople}
                    >
                      {t(
                        roster.isFetchingNextPage
                          ? "identities.list.loading_more"
                          : "identities.find.more_people",
                      )}
                    </Button>
                  ) : undefined,
                },
                {
                  label: t("identities.accounts.list"),
                  note: withheld ? t("identities.accounts.withheld") : undefined,
                  rows: accounts,
                },
              ]}
              selectedKey={selectedKey}
              selectOnArrow={wide}
              onSelect={(key) => select(byKey(key))}
              onOpen={(key) => {
                if (wide) focusFirstAction(panel.current);
                else select(byKey(key));
              }}
              renderRow={(row) =>
                row.kind === "person" ? (
                  <PersonFace person={row.person} insideButton />
                ) : (
                  <AccountSummary account={row.account} />
                )
              }
              next={{
                hasNext: search.hasNextPage,
                loading: search.isFetchingNextPage,
                load: () => void search.fetchNextPage(),
              }}
            />
          )}
        </>
      }
    />
  );
}
