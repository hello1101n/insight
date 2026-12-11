import { PartyPopper, TriangleAlert } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { AttentionResponse } from "@/api/identity-client";
import { CaseDialog } from "@/components/portal/case-dialog";
import { ReviewList, type ReviewListHandle } from "@/components/portal/identities/review-list";
import { ReviewPanel } from "@/components/portal/identities/review-panel";
import { SelectionBar } from "@/components/portal/identities/selection-bar";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { ComingSoon } from "@/components/widgets/coming-soon";
import {
  Alert,
  AlertDescription,
  Button,
  Card,
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@gears-frontx/ui-kit";
import { accountKey } from "@/lib/identities/account-key";
import {
  matchesReviewSearch,
  type ReviewRow,
  reviewRows,
  reviewSections,
} from "@/lib/identities/review-rows";
import { type DecideAccounts, useDecide } from "@/lib/identities/use-decide";
import type { ReviewQueue } from "@/lib/identities/use-review-queue";
import { useReviewSelection } from "@/lib/identities/use-review-selection";
import { usePortalSearch, useSetPortalSearch } from "@/lib/portal/portal-search";
import { useShellLayout } from "@/lib/portal/use-shell-layout";

const FIRST_ACTION = "button:not(:disabled), input:not(:disabled)";

function rowAccount(row: ReviewRow): string | undefined {
  const [first] = row.accounts;
  return first ? accountKey(first) : undefined;
}

export function ReviewScope({ queue, query }: { queue: ReviewQueue; query: string }) {
  const { t } = useTranslation();
  const { attention, askedForMore } = queue;

  if (attention.isLoading) return <CenteredSpinner className="min-h-[60vh]" />;
  if (attention.isError || !attention.data) {
    return (
      <div className="mx-auto w-full max-w-md p-8">
        <ComingSoon
          variant="card"
          state="error"
          label={t(
            askedForMore ? "identities.review.longer_read_failed" : "identities.review.load_failed",
          )}
          onRetry={queue.retry}
        />
      </div>
    );
  }
  return <Workspace data={attention.data} queue={queue} query={query} />;
}

function Workspace({
  data,
  queue,
  query,
}: {
  data: AttentionResponse;
  queue: ReviewQueue;
  query: string;
}) {
  const { t } = useTranslation();
  const { acct } = usePortalSearch();
  const setSearch = useSetPortalSearch();
  const wide = useShellLayout() === "wide";
  const decision = useDecide();
  const list = useRef<ReviewListHandle>(null);
  const panel = useRef<HTMLDivElement>(null);
  const refocus = useRef(false);
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());

  const { items, rates, truncated, items_truncated: itemsTruncated } = data;
  const rows = useMemo(() => reviewRows(items), [items]);
  const sections = useMemo(
    () => reviewSections(rows.filter((row) => matchesReviewSearch(row, query))),
    [rows, query],
  );
  const selection = useReviewSelection(acct, sections);
  const selected = selection.kind === "outside" ? null : selection.row;
  const checkedRows = sections.flatMap((section) =>
    section.rows.filter((row) => checked.has(row.key)),
  );

  const selectRow = (row: ReviewRow | null) =>
    setSearch({ acct: row ? rowAccount(row) : undefined }, { replace: true });

  const movedTo =
    selection.kind === "moved" ? (selection.row ? rowAccount(selection.row) : null) : undefined;
  useEffect(() => {
    if (movedTo !== undefined) setSearch({ acct: movedTo ?? undefined }, { replace: true });
  }, [movedTo, setSearch]);

  useEffect(() => {
    if (!refocus.current || !wide || !selected) return;
    refocus.current = false;
    list.current?.focusRow(selected.key);
  }, [selected, wide]);

  const decide: DecideAccounts = (accounts, choice) => {
    refocus.current = true;
    return decision.decide(accounts, choice);
  };
  const byKey = (key: string) =>
    sections.flatMap((section) => section.rows).find((row) => row.key === key) ?? null;
  const check = (keys: readonly string[], on: boolean) =>
    setChecked((current) => {
      const next = new Set(current);
      for (const key of keys) {
        if (on) next.add(key);
        else next.delete(key);
      }
      return next;
    });

  const summary = [
    t("identities.summary.bound", { bound: rates.bound, observed: rates.observed }),
    t("identities.summary.review", { shown: queue.count }),
    t("identities.summary.excluded", { count: rates.excluded }),
  ].join(" · ");

  const panelFor = (row: ReviewRow, showTitle: boolean) => (
    <ReviewPanel
      key={row.key}
      row={row}
      running={decision.running}
      showTitle={showTitle}
      onDecide={decide}
    />
  );

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-3">
      {truncated ? (
        <Alert variant="destructive" role="status">
          <TriangleAlert />
          <AlertDescription>{t("identities.review.truncated")}</AlertDescription>
        </Alert>
      ) : null}
      {itemsTruncated && !truncated && (!queue.loadMore || items.length === 0) ? (
        <Alert role="status">
          <TriangleAlert />
          <AlertDescription>{t("identities.review.items_truncated")}</AlertDescription>
        </Alert>
      ) : null}
      <p className="shrink-0 text-sm text-muted-foreground">{summary}</p>

      {rows.length === 0 && !queue.loadMore ? (
        <NothingToReview />
      ) : (
        <div className="grid min-h-0 flex-1 gap-4 lg:grid-cols-[minmax(0,2fr)_minmax(0,3fr)]">
          <Card variant="panel" className="flex min-h-0 flex-col gap-2 p-2">
            {sections.length === 0 ? (
              <p className="p-4 text-sm text-muted-foreground">{t("identities.review.no_matches")}</p>
            ) : (
              <ReviewList
                ref={list}
                sections={sections}
                selectedKey={selected?.key ?? null}
                checked={checked}
                onSelect={(key) => selectRow(byKey(key))}
                onCheck={check}
                onOpen={(key) => {
                  if (wide) panel.current?.querySelector<HTMLElement>(FIRST_ACTION)?.focus();
                  else selectRow(byKey(key));
                }}
              />
            )}
            {queue.loadMore ? (
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="self-start"
                disabled={queue.loadingMore}
                onClick={queue.loadMore}
              >
                {t(queue.loadingMore ? "identities.review.loading_more" : "identities.review.load_more")}
              </Button>
            ) : null}
            {checkedRows.length > 0 ? (
              <SelectionBar
                rows={checkedRows}
                running={decision.running}
                onDecide={decide}
                onClear={() => setChecked(new Set())}
              />
            ) : null}
          </Card>

          {wide ? (
            <Card
              ref={panel}
              variant="panel"
              className="min-h-0 overflow-y-auto p-4"
              onKeyDown={(event: React.KeyboardEvent) => {
                if (event.key !== "Escape" || !selected) return;
                event.preventDefault();
                list.current?.focusRow(selected.key);
              }}
            >
              {selected ? (
                panelFor(selected, true)
              ) : (
                <p className="text-sm text-muted-foreground">{t("identities.review.pick_row")}</p>
              )}
            </Card>
          ) : null}
        </div>
      )}

      {!wide && acct && selected ? (
        <Dialog open onOpenChange={(open) => !open && setSearch({ acct: undefined }, { replace: true })}>
          <DialogContent className="flex max-h-[85vh] flex-col overflow-y-auto sm:max-w-lg">
            <DialogHeader>
              <DialogTitle className="truncate">{selected.label}</DialogTitle>
            </DialogHeader>
            {panelFor(selected, false)}
          </DialogContent>
        </Dialog>
      ) : null}

      {selection.kind === "outside" ? (
        <CaseDialog
          acct={acct}
          items={[]}
          onClose={() => setSearch({ acct: undefined }, { replace: true })}
        />
      ) : null}
    </div>
  );
}

function NothingToReview() {
  const { t } = useTranslation();
  return (
    <Empty className="mx-auto">
      <EmptyHeader>
        <EmptyMedia variant="icon">
          <PartyPopper />
        </EmptyMedia>
        <EmptyTitle>{t("identities.review.empty_title")}</EmptyTitle>
        <EmptyDescription>{t("identities.review.empty_description")}</EmptyDescription>
      </EmptyHeader>
    </Empty>
  );
}
