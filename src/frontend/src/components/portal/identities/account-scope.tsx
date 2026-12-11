import { useRef } from "react";
import { useTranslation } from "react-i18next";

import type { AccountMatch } from "@/api/identity-client";
import { AccountPanel } from "@/components/portal/identities/account-panel";
import { AccountSummary } from "@/components/portal/identities/account-summary";
import { PickList } from "@/components/portal/identities/pick-list";
import { SplitView } from "@/components/portal/identities/split-view";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { ComingSoon } from "@/components/widgets/coming-soon";
import { useDebouncedValue } from "@/hooks/use-debounced-value";
import { type AccountRef, accountKey, parseAccountKey } from "@/lib/identities/account-key";
import { accountLabel } from "@/lib/identities/review-rows";
import { focusFirstAction } from "@/lib/identities/panel-focus";
import { type DecideAccounts, useDecide } from "@/lib/identities/use-decide";
import type { ListHandle } from "@/lib/identities/use-keyboard-list";
import { usePortalSearch, useSetPortalSearch } from "@/lib/portal/portal-search";
import { useShellLayout } from "@/lib/portal/use-shell-layout";
import { SEARCH_DEBOUNCE_MS, useAccountList } from "@/queries/identity-resolution";

function useAccountLookup(ref: AccountRef | null) {
  const found = useAccountList(ref?.account_id ?? "", "match", ref ? [ref.source] : []);
  const key = ref ? accountKey(ref) : null;
  const account = found.data?.pages
    .flatMap((page) => page.items)
    .find((each) => accountKey(each) === key);
  return { account, loading: found.isLoading, failed: found.isError };
}

export function AccountScope({
  query,
  sources,
}: {
  query: string;
  sources: readonly string[];
}) {
  const { t } = useTranslation();
  const { acct } = usePortalSearch();
  const setSearch = useSetPortalSearch();
  const wide = useShellLayout() === "wide";
  const decision = useDecide();
  const list = useRef<ListHandle>(null);
  const panel = useRef<HTMLDivElement>(null);

  const debounced = useDebouncedValue(query, SEARCH_DEBOUNCE_MS);
  const search = useAccountList(debounced, "browse", sources);
  const pages = search.data?.pages ?? [];
  const accounts = pages.flatMap((page) => page.items);
  const withheld = pages.some((page) => page.address_holders_withheld === true);

  const selectedKey = acct ?? (accounts[0] ? accountKey(accounts[0]) : null);
  const listed = accounts.find((each) => accountKey(each) === selectedKey);
  const lookup = useAccountLookup(
    acct && !listed && search.isSuccess ? parseAccountKey(acct) : null,
  );
  const selected = listed ?? lookup.account;

  const select = (key: string) => setSearch({ acct: key }, { replace: true });
  const decide: DecideAccounts = async (chosen, choice) => {
    const report = await decision.decide(chosen, choice);
    if (wide && selectedKey) list.current?.focusRow(selectedKey);
    return report;
  };

  if (search.isLoading) return <CenteredSpinner className="min-h-[60vh]" />;
  if (search.isError) {
    return (
      <div className="mx-auto w-full max-w-md p-8">
        <ComingSoon
          variant="card"
          state="error"
          label={t("identities.accounts.failed")}
          onRetry={() => void search.refetch()}
        />
      </div>
    );
  }

  const panelFor = (account: AccountMatch, showTitle: boolean) => (
    <AccountPanel
      key={accountKey(account)}
      account={account}
      running={decision.running}
      showTitle={showTitle}
      onDecide={decide}
    />
  );
  const missing = (
    <p className="text-sm text-muted-foreground">
      {t(
        lookup.loading
          ? "identities.account.loading"
          : lookup.failed
            ? "identities.account.load_failed"
            : "identities.account.not_found",
      )}
    </p>
  );

  return (
    <SplitView
      panelRef={panel}
      placeholder={accounts.length === 0 ? null : t("identities.account.pick")}
      detail={
        selected
          ? {
              title: accountLabel(selected),
              open: Boolean(acct),
              body: (showTitle) => panelFor(selected, showTitle),
            }
          : acct
            ? { title: parseAccountKey(acct)?.account_id ?? acct, open: true, body: () => missing }
            : null
      }
      onEscape={() => selectedKey && list.current?.focusRow(selectedKey)}
      onClose={() => setSearch({ acct: undefined }, { replace: true })}
      list={
        <>
          {withheld ? (
            <p className="px-2 pt-1 text-xs text-muted-foreground">
              {t("identities.accounts.withheld")}
            </p>
          ) : null}
          {accounts.length === 0 ? (
            <p className="p-4 text-sm text-muted-foreground">
              {t(debounced.trim() ? "identities.accounts.no_matches" : "identities.accounts.none")}
            </p>
          ) : (
            <PickList
              ref={list}
              label={t("identities.accounts.list")}
              rows={accounts}
              rowKey={accountKey}
              selectedKey={selectedKey}
              selectOnArrow={wide}
              onSelect={select}
              onOpen={(key) => {
                if (wide) focusFirstAction(panel.current);
                else select(key);
              }}
              renderRow={(account) => <AccountSummary account={account} />}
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
