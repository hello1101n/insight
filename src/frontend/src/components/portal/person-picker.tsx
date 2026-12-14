import { Search } from "lucide-react";
import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { PersonFace, PersonInline } from "@/components/portal/person-cell";
import { searchListState } from "@/lib/identities/search-list";
import { normalizePersonId } from "@/lib/metrics/entity";
import { Input, Item, Spinner } from "@gears-frontx/ui-kit";
import { useAutoLoadOnScroll } from "@/hooks/use-auto-load-on-scroll";
import { useDebouncedValue } from "@/hooks/use-debounced-value";
import {
  listsAnyone,
  MAX_SEARCH_CHARS,
  type PersonListSource,
  SEARCH_DEBOUNCE_MS,
  usePersonList,
} from "@/queries/identity-resolution";
import { cn } from "@/lib/utils";

export function PersonPicker({
  onPick,
  excludeIds = [],
  onlyIds,
  source = "identities",
  suggested = [],
  emptyHint,
  fill = false,
  compact = false,
}: {
  onPick: (person: PersonSummary) => void;
  excludeIds?: string[];
  onlyIds?: ReadonlySet<string>;
  source?: PersonListSource;
  suggested?: readonly PersonSummary[];
  emptyHint?: string;
  fill?: boolean;
  compact?: boolean;
}) {
  const { t } = useTranslation();
  const suggestedLabel = useId();
  const [query, setQuery] = useState("");
  const debounced = useDebouncedValue(query, SEARCH_DEBOUNCE_MS);

  const asked = listsAnyone(debounced, "match");
  const list = usePersonList(debounced, "match", source);

  const excluded = new Set(excludeIds.map(normalizePersonId));
  const offered = (p: PersonSummary) => {
    const id = normalizePersonId(p.person_id);
    return !excluded.has(id) && (onlyIds === undefined || onlyIds.has(id));
  };
  const results = asked
    ? (list.data?.pages ?? []).flatMap((page) => page.items).filter(offered)
    : [];
  const { loading, answersPreviousTerm, unreadPage, noMatches } =
    searchListState(list, { query, debounced, asked, shown: results.length });
  const suggesting = !asked && query.trim() === "";
  const shown = suggesting ? suggested.filter(offered) : results;
  const scroller = useRef<HTMLDivElement>(null);
  const loadMore = useAutoLoadOnScroll({
    hasNextPage: unreadPage,
    isFetchingNextPage: list.isFetchingNextPage,
    fetchNextPage: () => void list.fetchNextPage(),
    root: scroller,
  });

  return (
    <div className={cn("flex flex-col gap-2", fill && "min-h-0 flex-1")}>
      <div className="w-full shrink-0">
        <Input
          type="search"
          icon={<Search />}
          end={loading ? <Spinner /> : undefined}
          className={cn(loading && "[&::-webkit-search-cancel-button]:hidden")}
          placeholder={t("identities.picker.placeholder")}
          aria-label={t("identities.picker.placeholder")}
          maxLength={MAX_SEARCH_CHARS}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
      </div>
      {asked && list.isError ? (
        <p className="text-sm text-destructive">
          {t("identities.picker.failed")}
        </p>
      ) : null}
      {noMatches ? (
        <p className="text-sm text-muted-foreground">
          {t("identities.picker.no_matches")}
        </p>
      ) : null}
      {suggesting && shown.length === 0 && emptyHint ? (
        <p className="text-sm text-muted-foreground">{emptyHint}</p>
      ) : null}
      {/* WORKAROUND: an IntersectionObserver ignores targets outside its root, so the marker stays inside the scroller. */}
      {suggesting && shown.length > 0 ? (
        <p id={suggestedLabel} className="text-xs text-muted-foreground">
          {t("identities.review.suggested")}
        </p>
      ) : null}
      {shown.length > 0 || unreadPage ? (
        <div
          ref={scroller}
          className={cn("overflow-y-auto", fill ? "min-h-0 flex-1" : "max-h-64")}
        >
          <ul
            aria-labelledby={suggesting ? suggestedLabel : undefined}
            aria-busy={answersPreviousTerm}
            className={cn(
              "flex flex-col gap-1",
              answersPreviousTerm && "opacity-60"
            )}
          >
            {shown.map((person) => (
              <li key={person.person_id}>
                <Item
                  size={compact ? "xs" : "sm"}
                  className={cn(compact && "text-xs")}
                  render={<button type="button" onClick={() => onPick(person)} />}
                >
                  {compact ? (
                    <PersonInline person={person} details />
                  ) : (
                    <PersonFace person={person} insideButton />
                  )}
                </Item>
              </li>
            ))}
          </ul>
          {unreadPage ? (
            <p
              ref={loadMore}
              aria-live="polite"
              className="p-2 text-sm text-muted-foreground"
            >
              {list.isFetchingNextPage
                ? t("identities.picker.loading_more")
                : null}
            </p>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}
