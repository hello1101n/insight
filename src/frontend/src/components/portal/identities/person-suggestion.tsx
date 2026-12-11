import type { PersonSummary } from "@/api/identity-client";
import { PersonFace } from "@/components/portal/person-cell";
import { Button, Item, ItemActions } from "@gears-frontx/ui-kit";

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
