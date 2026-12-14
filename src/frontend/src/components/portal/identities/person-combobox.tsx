import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { PersonMarks } from "@/components/portal/person-cell";
import {
  Avatar,
  AvatarFallback,
  Badge,
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxGroup,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxSeparator,
  ComboboxTrigger,
} from "@gears-frontx/ui-kit";
import { useAutoLoadOnScroll } from "@/hooks/use-auto-load-on-scroll";
import { useDebouncedValue } from "@/hooks/use-debounced-value";
import { samePerson, type SuggestedMatch } from "@/lib/identities/match-rows";
import { personName } from "@/lib/identities/person-display";
import { searchListState } from "@/lib/identities/search-list";
import { getInitials } from "@/lib/insight/get-initials";
import { normalizePersonId } from "@/lib/metrics/entity";
import {
  listsAnyone,
  MAX_SEARCH_CHARS,
  SEARCH_DEBOUNCE_MS,
  usePersonList,
} from "@/queries/identity-resolution";

interface PersonGroup {
  value: "suggested" | "found";
  items: PersonSummary[];
}

function PersonInline({
  person,
  note,
  marks = false,
  titleOnWide = false,
}: {
  person: PersonSummary;
  note?: string;
  marks?: boolean;
  titleOnWide?: boolean;
}) {
  const { t } = useTranslation();
  const name = personName(person);
  const title = person.job_title?.trim();

  return (
    <span className="flex min-w-0 items-center gap-2">
      <Avatar size="sm" aria-hidden>
        <AvatarFallback>{name ? getInitials(name) : "?"}</AvatarFallback>
      </Avatar>
      <span className="truncate">{name ?? t("identities.person.unnamed")}</span>
      {title ? (
        <span
          className={`shrink-999 truncate text-muted-foreground ${titleOnWide ? "max-md:hidden" : ""}`}
        >
          {title}
        </span>
      ) : null}
      {marks ? <PersonMarks person={person} insideButton /> : null}
      {note ? <Badge variant="outline">{note}</Badge> : null}
    </span>
  );
}

function pickerEmptyKey(state: { failed: boolean; noMatches: boolean; loading: boolean }) {
  if (state.failed) return "identities.picker.failed";
  if (state.noMatches) return "identities.picker.no_matches";
  if (state.loading) return "identities.picker.loading_more";
  return null;
}

export function PersonCombobox({
  suggested: suggestions,
  value,
  exclude = [],
  label,
  placeholder,
  open,
  onOpenChange,
  onPick,
  triggerProps,
}: {
  suggested: readonly SuggestedMatch[];
  value: PersonSummary | null;
  exclude?: readonly PersonSummary[];
  label: string;
  placeholder: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (person: PersonSummary) => void;
  triggerProps?: Record<string, string>;
}) {
  const { t } = useTranslation();
  const [typed, setTyped] = useState("");
  const debounced = useDebouncedValue(typed, SEARCH_DEBOUNCE_MS);
  const term = open ? debounced : "";
  const asked = listsAnyone(term, "match");
  const list = usePersonList(term, "match");

  const suggested = suggestions.map(({ person }) => person);
  const known = [...suggested, ...exclude];
  const found = asked
    ? (list.data?.pages ?? [])
        .flatMap((page) => page.items)
        .filter((person) => !known.some((each) => samePerson(each, person)))
    : [];
  const groups: PersonGroup[] = [
    { value: "suggested" as const, items: suggested },
    { value: "found" as const, items: found },
  ].filter((group) => group.items.length > 0);
  const hasEmail = new Set(
    suggestions.flatMap(({ person, hasEmail }) =>
      hasEmail ? [normalizePersonId(person.person_id)] : [],
    ),
  );

  const { loading, unreadPage, noMatches } = searchListState(list, {
    query: open ? typed : "",
    debounced: term,
    asked,
    shown: found.length,
  });
  const scroller = useRef<HTMLDivElement>(null);
  const marker = useAutoLoadOnScroll({
    hasNextPage: unreadPage,
    isFetchingNextPage: list.isFetchingNextPage,
    fetchNextPage: () => void list.fetchNextPage(),
    root: scroller,
  });
  const emptyKey = pickerEmptyKey({ failed: asked && list.isError, noMatches, loading });
  const empty = emptyKey ? t(emptyKey) : null;

  return (
    <Combobox<PersonSummary>
      items={groups}
      value={value}
      filter={null}
      itemToStringLabel={(person) => personName(person) ?? t("identities.person.unnamed")}
      isItemEqualToValue={samePerson}
      onValueChange={(person) => {
        if (person) onPick(person);
      }}
      onInputValueChange={setTyped}
      open={open}
      onOpenChange={onOpenChange}
    >
      <ComboboxTrigger
        variant="select"
        className="w-full"
        aria-label={label}
        {...triggerProps}
      >
        {value ? <PersonInline person={value} titleOnWide /> : placeholder}
      </ComboboxTrigger>
      <ComboboxContent className="min-w-80 md:min-w-96">
        <ComboboxInput
          showTrigger={false}
          aria-label={t("identities.picker.placeholder")}
          placeholder={t("identities.picker.placeholder")}
          maxLength={MAX_SEARCH_CHARS}
        />
        {/* WORKAROUND: the kit pads the empty part even while it hides its text, which leaves a gap above a full list. */}
        {groups.length === 0 && empty ? <ComboboxEmpty>{empty}</ComboboxEmpty> : null}
        {/* WORKAROUND: an IntersectionObserver ignores targets outside its root, so the marker stays inside the list. */}
        <ComboboxList ref={scroller}>
          {groups.map((group) => (
            <ComboboxGroup key={group.value} items={group.items}>
              {group.value === "found" && suggested.length > 0 ? <ComboboxSeparator /> : null}
              {group.items.map((person) => (
                <ComboboxItem key={person.person_id} value={person}>
                  <PersonInline
                    person={person}
                    marks
                    note={
                      hasEmail.has(normalizePersonId(person.person_id))
                        ? t("identities.account.has_email")
                        : undefined
                    }
                  />
                </ComboboxItem>
              ))}
            </ComboboxGroup>
          ))}
          {unreadPage ? (
            <p ref={marker} aria-live="polite" className="px-3 py-2 text-sm text-muted-foreground">
              {list.isFetchingNextPage ? t("identities.picker.loading_more") : null}
            </p>
          ) : null}
        </ComboboxList>
      </ComboboxContent>
    </Combobox>
  );
}
