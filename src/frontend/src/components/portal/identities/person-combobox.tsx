import { X } from "lucide-react";
import { useId, useLayoutEffect, useRef, useState } from "react";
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
  ComboboxLabel,
  ComboboxList,
  ComboboxSeparator,
  ComboboxTrigger,
  InputGroupButton,
} from "@gears-frontx/ui-kit";
import { useAutoLoadOnScroll } from "@/hooks/use-auto-load-on-scroll";
import { useDebouncedValue } from "@/hooks/use-debounced-value";
import { samePerson, type SuggestedMatch } from "@/lib/identities/match-rows";
import { personName } from "@/lib/identities/person-display";
import { searchListState } from "@/lib/identities/search-list";
import { getInitials } from "@/lib/insight/get-initials";
import { cn } from "@/lib/utils";
import {
  listsAnyone,
  MAX_SEARCH_CHARS,
  SEARCH_DEBOUNCE_MS,
  usePersonList,
} from "@/queries/identity-resolution";

interface PersonGroup {
  value: "holds" | "has_email" | "suggested" | "found";
  items: PersonSummary[];
}

const GROUP_LABEL = {
  holds: "identities.picker.holds",
  has_email: "identities.account.has_email",
  suggested: "identities.review.suggested",
  found: null,
} as const satisfies Record<PersonGroup["value"], string | null>;

function PersonInline({
  person,
  details = false,
  mark,
}: {
  person: PersonSummary;
  details?: boolean;
  mark?: React.ReactNode;
}) {
  const { t } = useTranslation();
  const name = personName(person);
  const title = details ? person.job_title?.trim() : undefined;

  return (
    <span className="flex min-w-0 items-center gap-2">
      {mark ?? (
        <Avatar size="sm" aria-hidden>
          <AvatarFallback>{name ? getInitials(name) : "?"}</AvatarFallback>
        </Avatar>
      )}
      {/* INVARIANT: the name gives way last, after the title and the marks. */}
      <span className={details ? "max-w-full shrink-0 truncate" : "min-w-0 truncate"}>
        {name ?? t("identities.person.unnamed")}
      </span>
      {title ? <span className="shrink-999 truncate text-muted-foreground">{title}</span> : null}
      {details ? (
        <span className="flex min-w-0 shrink overflow-hidden">
          <PersonMarks person={person} insideButton />
        </span>
      ) : null}
    </span>
  );
}

function Placeholder({ text, short }: { text: string; short?: string }) {
  const box = useRef<HTMLSpanElement>(null);
  const [fits, setFits] = useState(true);

  useLayoutEffect(() => {
    const element = box.current;
    if (!element || !short) return;
    const fit = () => setFits(element.scrollWidth <= element.clientWidth);

    fit();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(fit);
    observer.observe(element);
    return () => observer.disconnect();
  }, [text, short]);

  if (!short || fits) {
    return (
      <span ref={box} className="block truncate">
        {text}
      </span>
    );
  }
  // INVARIANT: the full text stays in the flow, unseen, so the box can tell when it fits again.
  return (
    <span ref={box} className="relative block overflow-hidden whitespace-nowrap">
      <span aria-hidden className="invisible">
        {text}
      </span>
      <span className="absolute inset-0 truncate">{short}</span>
    </span>
  );
}

function pickerEmptyKey(state: { failed: boolean; noMatches: boolean; loading: boolean; asked: boolean }) {
  if (state.failed) return "identities.picker.failed";
  if (state.noMatches) return "identities.picker.no_matches";
  if (state.loading) return "identities.picker.loading_more";
  if (!state.asked) return "identities.picker.hint";
  return null;
}

export function PersonCombobox({
  suggested: suggestions,
  value,
  exclude = [],
  label,
  placeholder,
  shortPlaceholder,
  accounts = 1,
  offered = false,
  open,
  onOpenChange,
  onPick,
  onRevert,
  triggerProps,
}: {
  suggested: readonly SuggestedMatch[];
  value: PersonSummary | null;
  exclude?: readonly PersonSummary[];
  label: string;
  placeholder: string;
  shortPlaceholder?: string;
  accounts?: number;
  offered?: boolean;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onPick: (person: PersonSummary) => void;
  onRevert?: () => void;
  triggerProps?: Record<string, string>;
}) {
  const { t } = useTranslation();
  const stagedNote = useId();
  const trigger = useRef<HTMLButtonElement>(null);
  const unsaved = onRevert ? t("identities.table.staged") : offered ? t("identities.table.offered") : null;
  const [typed, setTyped] = useState("");
  const debounced = useDebouncedValue(typed, SEARCH_DEBOUNCE_MS);
  const term = open ? debounced : "";
  const asked = listsAnyone(term, "match");
  const list = usePersonList(term, "match");

  const shownSuggestions = asked ? [] : suggestions;
  const found = asked
    ? (list.data?.pages ?? [])
        .flatMap((page) => page.items)
        .filter((person) => !exclude.some((each) => samePerson(each, person)))
    : [];
  const groups: PersonGroup[] = [
    {
      value: "holds" as const,
      items: shownSuggestions.flatMap(({ person, holds }) => (holds ? [person] : [])),
    },
    {
      value: "has_email" as const,
      items: shownSuggestions.flatMap(({ person, hasEmail, holds }) => (hasEmail && !holds ? [person] : [])),
    },
    {
      value: "suggested" as const,
      items: shownSuggestions.flatMap(({ person, hasEmail, holds }) => (hasEmail || holds ? [] : [person])),
    },
    { value: "found" as const, items: found },
  ].filter((group) => group.items.length > 0);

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
  const emptyKey = pickerEmptyKey({ failed: asked && list.isError, noMatches, loading, asked });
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
      {/* INVARIANT: the wrapper stays while a pick comes and goes, so the trigger keeps its focus. */}
      <div className="relative w-full min-w-0">
        <ComboboxTrigger
          ref={trigger}
          variant="select"
          // WORKAROUND: the undo button takes the corner of the chevron, as the kit's clear button does in a combobox input.
          className={cn("w-full", unsaved && "border-primary", onRevert && "[&>svg]:invisible")}
          aria-label={label}
          aria-describedby={unsaved ? stagedNote : undefined}
          onKeyDown={(event) => {
            if (!onRevert || open || event.key !== "Escape") return;
            event.preventDefault();
            event.stopPropagation();
            onRevert();
          }}
          {...triggerProps}
        >
          {value ? (
            <PersonInline
              person={value}
              mark={unsaved ? <Badge variant="outline">{t("identities.table.not_saved")}</Badge> : undefined}
            />
          ) : (
            <Placeholder text={placeholder} short={shortPlaceholder} />
          )}
          {unsaved ? (
            <span id={stagedNote} hidden>
              {unsaved}
            </span>
          ) : null}
        </ComboboxTrigger>
        {onRevert ? (
          <InputGroupButton
            icon={<X />}
            aria-label={t("identities.table.staged")}
            className="absolute end-1 top-1/2 -translate-y-1/2"
            onClick={() => {
              onRevert();
              trigger.current?.focus();
            }}
          />
        ) : null}
      </div>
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
          {groups.map((group, index) => {
            const label = GROUP_LABEL[group.value];
            return (
              <ComboboxGroup key={group.value} items={group.items}>
                {index > 0 ? <ComboboxSeparator /> : null}
                {label ? <ComboboxLabel>{t(label, { count: accounts })}</ComboboxLabel> : null}
                {group.items.map((person) => (
                  <ComboboxItem key={person.person_id} value={person}>
                    <PersonInline person={person} details />
                  </ComboboxItem>
                ))}
              </ComboboxGroup>
            );
          })}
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
