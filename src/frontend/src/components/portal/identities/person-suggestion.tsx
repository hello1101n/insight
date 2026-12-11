import { useTranslation } from "react-i18next";

import type { PersonSummary } from "@/api/identity-client";
import { PersonMarks } from "@/components/portal/person-cell";
import {
  Avatar,
  AvatarFallback,
  Badge,
  Button,
  Item,
  ItemActions,
  ItemContent,
  ItemDescription,
  ItemMedia,
  ItemTitle,
} from "@gears-frontx/ui-kit";
import { personName } from "@/lib/identities/person-display";
import { getInitials } from "@/lib/insight/get-initials";

export function PersonFace({ person, note }: { person: PersonSummary; note?: string }) {
  const { t } = useTranslation();
  const name = personName(person);
  const detail = [person.job_title, person.email]
    .map((value) => value?.trim())
    .filter((value): value is string => Boolean(value) && value !== name)
    .join(" · ");

  return (
    <>
      <ItemMedia aria-hidden>
        <Avatar size="sm">
          <AvatarFallback>{name ? getInitials(name) : "?"}</AvatarFallback>
        </Avatar>
      </ItemMedia>
      <ItemContent>
        <ItemTitle>
          {name ?? t("identities.person.unnamed")}
          <PersonMarks person={person} />
          {note ? <Badge variant="outline">{note}</Badge> : null}
        </ItemTitle>
        {detail ? <ItemDescription lineClamp={1}>{detail}</ItemDescription> : null}
      </ItemContent>
    </>
  );
}

export function PersonLine({ person }: { person: PersonSummary }) {
  return (
    <Item size="sm">
      <PersonFace person={person} />
    </Item>
  );
}

export function PersonSuggestion({
  person,
  note,
  action,
  primary,
  disabled,
  onDecide,
}: {
  person: PersonSummary;
  note?: string;
  action: string;
  primary: boolean;
  disabled: boolean;
  onDecide: () => void;
}) {
  return (
    <Item variant="outline" size="sm">
      <PersonFace person={person} note={note} />
      <ItemActions>
        <Button
          type="button"
          size="sm"
          variant={primary ? "default" : "secondary"}
          disabled={disabled}
          onClick={onDecide}
        >
          {action}
        </Button>
      </ItemActions>
    </Item>
  );
}
