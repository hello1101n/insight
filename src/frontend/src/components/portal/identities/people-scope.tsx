import { useRef } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { PersonPanel } from "@/components/portal/identities/person-panel";
import { PersonFace } from "@/components/portal/person-cell";
import { PickList } from "@/components/portal/identities/pick-list";
import { SplitView } from "@/components/portal/identities/split-view";
import { CenteredSpinner } from "@/components/widgets/centered-spinner";
import { ComingSoon } from "@/components/widgets/coming-soon";
import { useDebouncedValue } from "@/hooks/use-debounced-value";
import { focusFirstAction } from "@/lib/identities/panel-focus";
import { personName } from "@/lib/identities/person-display";
import { type DecideAccounts, useDecide } from "@/lib/identities/use-decide";
import type { ListHandle } from "@/lib/identities/use-keyboard-list";
import { normalizePersonId } from "@/lib/metrics/entity";
import { usePortalSearch, useSetPortalSearch } from "@/lib/portal/portal-search";
import { useShellLayout } from "@/lib/portal/use-shell-layout";
import { SEARCH_DEBOUNCE_MS, usePersonList } from "@/queries/identity-resolution";

const personKey = (person: PersonSummary) => normalizePersonId(person.person_id);

function usePersonLookup(personId: string | null) {
  const found = usePersonList(personId ?? "", "match", "identities");
  const person = found.data?.pages
    .flatMap((page) => page.items)
    .find((each) => personId !== null && personKey(each) === personId);
  return { person, loading: found.isLoading, failed: found.isError };
}

export function PeopleScope({ query }: { query: string }) {
  const { t } = useTranslation();
  const { person: linked } = usePortalSearch();
  const setSearch = useSetPortalSearch();
  const wide = useShellLayout() === "wide";
  const decision = useDecide();
  const list = useRef<ListHandle>(null);
  const panel = useRef<HTMLDivElement>(null);

  const debounced = useDebouncedValue(query, SEARCH_DEBOUNCE_MS);
  const roster = usePersonList(debounced, "browse", "roster");
  const people = roster.data?.pages.flatMap((page) => page.items) ?? [];

  const wanted = linked ? normalizePersonId(linked) : null;
  const selectedKey = wanted ?? (people[0] ? personKey(people[0]) : null);
  const listed = people.find((each) => personKey(each) === selectedKey);
  const lookup = usePersonLookup(wanted && !listed && roster.isSuccess ? wanted : null);
  const selected = listed ?? lookup.person;

  const select = (key: string) => setSearch({ person: key }, { replace: true });
  const decide: DecideAccounts = async (chosen, choice) => {
    const report = await decision.decide(chosen, choice);
    if (wide && selectedKey) list.current?.focusRow(selectedKey);
    return report;
  };

  if (roster.isLoading) return <CenteredSpinner className="min-h-[60vh]" />;
  if (roster.isError) {
    return (
      <div className="mx-auto w-full max-w-md p-8">
        <ComingSoon
          variant="card"
          state="error"
          label={t("identities.people.failed")}
          onRetry={() => void roster.refetch()}
        />
      </div>
    );
  }

  const panelFor = (person: PersonSummary, showTitle: boolean) => (
    <PersonPanel
      key={personKey(person)}
      person={person}
      running={decision.running}
      showTitle={showTitle}
      onDecide={decide}
      onMerged={(kept) => select(personKey(kept))}
    />
  );
  const missing = (
    <p className="text-sm text-muted-foreground">
      {t(
        lookup.loading
          ? "identities.people.loading"
          : lookup.failed
            ? "identities.people.load_failed"
            : "identities.people.not_found",
      )}
    </p>
  );

  return (
    <SplitView
      panelRef={panel}
      placeholder={people.length === 0 ? null : t("identities.people.pick")}
      detail={
        selected
          ? {
              title: personName(selected) ?? t("identities.person.unnamed"),
              open: Boolean(linked),
              body: (showTitle) => panelFor(selected, showTitle),
            }
          : linked
            ? { title: t("identities.person.unnamed"), open: true, body: () => missing }
            : null
      }
      onEscape={() => selectedKey && list.current?.focusRow(selectedKey)}
      onClose={() => setSearch({ person: undefined }, { replace: true })}
      list={
        people.length === 0 ? (
          <p className="p-4 text-sm text-muted-foreground">
            {t(debounced.trim() ? "identities.people.no_matches" : "identities.people.none")}
          </p>
        ) : (
          <PickList
            ref={list}
            label={t("identities.people.list")}
            rows={people}
            rowKey={personKey}
            selectedKey={selectedKey}
            selectOnArrow={wide}
            onSelect={select}
            onOpen={(key) => {
              if (wide) focusFirstAction(panel.current);
              else select(key);
            }}
            renderRow={(person) => <PersonFace person={person} insideButton />}
            next={{
              hasNext: roster.hasNextPage,
              loading: roster.isFetchingNextPage,
              load: () => void roster.fetchNextPage(),
            }}
          />
        )
      }
    />
  );
}
