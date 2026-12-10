import { useInfiniteQuery } from "@tanstack/react-query";
import { useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import { fetchScoreRecords } from "@/api/scoring-client";
import {
  Button,
  Drawer,
  DrawerContent,
  DrawerHeader,
  DrawerTitle,
  Spinner,
} from "@gears-frontx/ui-kit";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { useAutoLoadOnScroll } from "@/hooks/use-auto-load-on-scroll";
import { TEXT_BODY } from "@/lib/type-scale";

export interface ScoringRecordsTarget {
  personId: string;
  personName: string;
  metricId: string;
  label: string;
  roleId?: string;
}

export function ScoringRecordsDialog({
  target,
  onClose,
}: {
  target: ScoringRecordsTarget | null;
  onClose: () => void;
}) {
  return (
    <Drawer open={target != null} onOpenChange={(open) => !open && onClose()} side="right">
      {target ? (
        <DrawerContent className="flex max-h-[40rem] w-[calc(100vw-2rem)] max-w-3xl flex-col gap-3">
          <DrawerHeader>
            <DrawerTitle>{`${target.label} · ${target.personName}`}</DrawerTitle>
          </DrawerHeader>
          <Records target={target} />
        </DrawerContent>
      ) : null}
    </Drawer>
  );
}

function Records({ target }: { target: ScoringRecordsTarget }) {
  const { t } = useTranslation();
  const [query, setQuery] = useState("");
  const page = useInfiniteQuery({
    queryKey: ["scoring", "records", target.personId, target.metricId, target.roleId ?? "", query],
    queryFn: ({ pageParam }) =>
      fetchScoreRecords({
        person: target.personId,
        metric: target.metricId,
        role: target.roleId,
        q: query,
        limit: 50,
        cursor: pageParam,
      }),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (result) => result.next_cursor ?? undefined,
  });
  const records = useMemo(
    () => page.data?.pages.flatMap((item) => item.records) ?? [],
    [page.data],
  );
  const count = records.length;
  const more = page.hasNextPage;
  const nextPageFailed = page.isFetchNextPageError;
  const scroller = useRef<HTMLDivElement>(null);
  const end = useAutoLoadOnScroll({
    hasNextPage: more && !nextPageFailed,
    isFetchingNextPage: page.isFetchingNextPage,
    fetchNextPage: () => void page.fetchNextPage(),
    root: scroller,
  });

  return (
    <div className="flex min-h-0 flex-col gap-3">
      <label className="flex flex-col gap-1 text-sm">
        {t("scoring.records_search")}
        <input
          value={query}
          onChange={(event) => setQuery(event.target.value)}
          className="rounded-md border px-2 py-1"
        />
      </label>
      <p className={TEXT_BODY}>
        {t(more ? "scoring.records_count_loaded" : "scoring.records_count", { count })}
      </p>
      {page.isPending ? <CenteredSpinner /> : null}
      {page.isError && !nextPageFailed ? (
        <p className="text-sm text-muted-foreground">{t("scoring.load_failed")}</p>
      ) : null}
      {!page.isPending && !more && records.length === 0 ? (
        <p className="text-sm text-muted-foreground">{t("scoring.records_empty")}</p>
      ) : null}
      {records.length > 0 || more ? (
        <div ref={scroller} className="min-h-0 overflow-auto rounded-md border">
          {records.length > 0 ? (
            <table className="w-full text-sm">
              <thead className="bg-muted/40 text-left">
                <tr>
                  <th className="px-3 py-2 font-medium">{t("scoring.records_ref")}</th>
                  <th className="px-3 py-2 font-medium">{t("scoring.records_title")}</th>
                  <th className="px-3 py-2 font-medium">{t("scoring.records_date")}</th>
                </tr>
              </thead>
              <tbody>
                {records.map((record) => (
                  <tr key={`${record.ref}-${record.date}`} className="border-t">
                    <td className="px-3 py-2">{record.ref}</td>
                    <td className="px-3 py-2">{record.title}</td>
                    <td className="px-3 py-2 tabular-nums">{record.date}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : null}
          {more ? (
            <div ref={end} className="flex min-h-10 items-center justify-center gap-3 p-2">
              {page.isFetchingNextPage ? (
                <Spinner />
              ) : nextPageFailed ? (
                <>
                  <span role="alert" className="text-sm text-muted-foreground">
                    {t("scoring.records_more_failed")}
                  </span>
                  <Button type="button" variant="outline" onClick={() => void page.fetchNextPage()}>
                    {t("scoring.records_retry")}
                  </Button>
                </>
              ) : (
                <Button type="button" variant="outline" onClick={() => void page.fetchNextPage()}>
                  {t("scoring.records_more")}
                </Button>
              )}
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
