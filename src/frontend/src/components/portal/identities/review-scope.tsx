import { useNavigate } from "@tanstack/react-router";
import { PartyPopper, TriangleAlert } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { AttentionResponse } from "@/api/identity-client";
import { ReviewList } from "@/components/portal/identities/review-list";
import { ReviewPanel } from "@/components/portal/identities/review-panel";
import { SelectionBar } from "@/components/portal/identities/selection-bar";
import { SplitView } from "@/components/portal/identities/split-view";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { ComingSoon } from "@/components/widgets/coming-soon";
import {
  Alert,
  AlertDescription,
  Button,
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
import { focusFirstAction } from "@/lib/identities/panel-focus";
import { type DecideAccounts, useDecide } from "@/lib/identities/use-decide";
import type { ListHandle } from "@/lib/identities/use-keyboard-list";
import type { ReviewQueue } from "@/lib/identities/use-review-queue";
import { useReviewSelection } from "@/lib/identities/use-review-selection";
import {
  type IdentitiesSearch,
  usePortalSearch,
  useSetPortalSearch,
} from "@/lib/portal/portal-search";
import { useShellLayout } from "@/lib/portal/use-shell-layout";

function rowAccount(row: ReviewRow): string | undefined {
  const [first] = row.accounts;
  return first ? accountKey(first) : undefined;
}

function LoadFailed({ queue, variant }: { queue: ReviewQueue; variant: "card" | "row" }) {
  const { t } = useTranslation();
  return (
    <ComingSoon
      variant={variant}
      state="error"
      label={t(
        queue.askedForMore
          ? "identities.review.longer_read_failed"
          : "identities.review.load_failed",
      )}
      onRetry={queue.retry}
    />
  );
}

export function ReviewScope({
  queue,
  query,
  sources,
}: {
  queue: ReviewQueue;
  query: string;
  sources: readonly string[];
}) {
  if (queue.data) {
    return <Workspace data={queue.data} queue={queue} query={query} sources={sources} />;
  }
  if (queue.attention.isLoading) return <CenteredSpinner className="min-h-[60vh]" />;
  return (
    <div className="mx-auto w-full max-w-md p-8">
      <LoadFailed queue={queue} variant="card" />
    </div>
  );
}

function Workspace({
  data,
  queue,
  query,
  sources,
}: {
  data: AttentionResponse;
  queue: ReviewQueue;
  query: string;
  sources: readonly string[];
}) {
  const { t } = useTranslation();
  const { acct } = usePortalSearch();
  const setSearch = useSetPortalSearch();
  const navigate = useNavigate();
  const wide = useShellLayout() === "wide";
  const decision = useDecide();
  const list = useRef<ListHandle>(null);
  const panel = useRef<HTMLDivElement>(null);
  const refocus = useRef(false);
  const [checked, setChecked] = useState<ReadonlySet<string>>(new Set());
  const [decided, setDecided] = useState<ReadonlySet<string>>(new Set());
  const view = `${query}\n${sources.join(",")}`;
  const [shownView, setShownView] = useState(view);
  if (shownView !== view) {
    setShownView(view);
    setChecked(new Set());
  }

  const { items, rates, truncated, items_truncated: itemsTruncated } = data;
  const rows = useMemo(() => reviewRows(items), [items]);
  const sections = useMemo(
    () => reviewSections(rows.filter((row) => matchesReviewSearch(row, query))),
    [rows, query],
  );
  const selection = useReviewSelection(acct, sections, decided);
  const selected = selection.kind === "outside" ? null : selection.row;
  const checkedRows = sections.flatMap((section) =>
    section.rows.filter((row) => checked.has(row.key)),
  );
  if (checkedRows.length < checked.size) {
    setChecked(new Set(checkedRows.map((row) => row.key)));
  }

  const selectRow = (row: ReviewRow | null) =>
    setSearch({ acct: row ? rowAccount(row) : undefined }, { replace: true });

  const movedTo =
    selection.kind === "moved" ? (selection.row ? rowAccount(selection.row) : null) : undefined;
  useEffect(() => {
    if (movedTo !== undefined) setSearch({ acct: movedTo ?? undefined }, { replace: true });
  }, [movedTo, setSearch]);

  const outside = selection.kind === "outside";
  useEffect(() => {
    if (!outside) return;
    void navigate({
      to: "/manage/identities/$mode",
      params: { mode: "accounts" },
      search: (prev: IdentitiesSearch) => prev,
      replace: true,
    });
  }, [outside, navigate]);

  useEffect(() => {
    if (!refocus.current) return;
    refocus.current = false;
    if (wide && selected) list.current?.focusRow(selected.key);
  }, [selected, wide]);

  const decide: DecideAccounts = async (accounts, choice) => {
    if (decision.running) return null;
    refocus.current = true;
    setDecided(new Set(accounts.map(accountKey)));
    const report = await decision.decide(accounts, choice);
    if (report && report.failure !== null) refocus.current = false;
    return report;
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
      {queue.attention.isError ? <LoadFailed queue={queue} variant="row" /> : null}
      <p className="shrink-0 text-sm text-muted-foreground">{summary}</p>

      {rows.length === 0 && !queue.loadMore ? (
        <NothingToReview />
      ) : (
        <SplitView
          panelRef={panel}
          placeholder={t("identities.review.pick_row")}
          detail={
            selected
              ? {
                  title: selected.label,
                  open: Boolean(acct),
                  body: (showTitle) => panelFor(selected, showTitle),
                }
              : null
          }
          onEscape={() => selected && list.current?.focusRow(selected.key)}
          onClose={() => setSearch({ acct: undefined }, { replace: true })}
          list={
            <>
              {sections.length === 0 ? (
                <p className="p-4 text-sm text-muted-foreground">
                  {t("identities.review.no_matches")}
                </p>
              ) : (
                <ReviewList
                  ref={list}
                  sections={sections}
                  selectedKey={selected?.key ?? null}
                  selectOnArrow={wide}
                  checked={checked}
                  onSelect={(key) => selectRow(byKey(key))}
                  onCheck={check}
                  onOpen={(key) => {
                    if (wide) focusFirstAction(panel.current);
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
                  {t(
                    queue.loadingMore
                      ? "identities.review.loading_more"
                      : "identities.review.load_more",
                  )}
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
            </>
          }
        />
      )}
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
