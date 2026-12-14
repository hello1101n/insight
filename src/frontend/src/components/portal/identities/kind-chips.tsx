import { useTranslation } from "react-i18next";

import { Badge, ToggleGroup, ToggleGroupItem } from "@gears-frontx/ui-kit";
import { parseReviewKind, REVIEW_KINDS, type ReviewKind } from "@/lib/identities/review-rows";

export function KindChips({
  counts,
  active,
  onChange,
}: {
  counts: Record<ReviewKind, number>;
  active: ReviewKind;
  onChange: (kind: ReviewKind) => void;
}) {
  const { t } = useTranslation();
  const shown = REVIEW_KINDS.filter(
    (kind) => kind === "all" || kind === active || counts[kind] > 0,
  );

  return (
    <ToggleGroup
      size="sm"
      variant="outline"
      className="flex-wrap"
      value={[active]}
      onValueChange={([next]) => {
        if (next !== undefined) onChange(parseReviewKind(next));
      }}
      aria-label={t("identities.kinds.label")}
    >
      {shown.map((kind) => (
        <ToggleGroupItem key={kind} value={kind}>
          {t(`identities.kinds.${kind}`)}
          <Badge variant="secondary">{counts[kind]}</Badge>
        </ToggleGroupItem>
      ))}
    </ToggleGroup>
  );
}
