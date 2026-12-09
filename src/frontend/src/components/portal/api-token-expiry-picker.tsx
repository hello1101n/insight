import { CalendarIcon } from "lucide-react";
import { useState } from "react";
import { useTranslation } from "react-i18next";

import {
  Button,
  Calendar,
  Popover,
  PopoverContent,
  PopoverTrigger,
} from "@gears-frontx/ui-kit";
import { formatDate } from "@/lib/format";
import { keepNavigationKeysInside } from "@/lib/keep-navigation-keys-inside";
import {
  fromInputDate,
  toInputDate,
  type CustomDateRange,
} from "@/lib/portal/api-token-lifetime";

const DATE_PATTERN = "d MMM yyyy";

export function ApiTokenExpiryPicker({
  id,
  range,
  value,
  onChange,
}: {
  id: string;
  range: CustomDateRange;
  value: string;
  onChange: (date: string) => void;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const selected = fromInputDate(value) ?? undefined;
  const label = t("api_tokens.create.custom_date");
  const shown = selected === undefined ? null : formatDate(value, DATE_PATTERN);
  const outside = [{ before: range.first }, { after: range.last }];

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger
        render={
          <Button
            id={id}
            variant="outline"
            className="w-full justify-start font-normal"
            icon={<CalendarIcon className="text-muted-foreground" />}
            aria-label={shown === null ? label : `${label}: ${shown}`}
          >
            {shown ?? (
              <span className="text-muted-foreground">
                {t("api_tokens.create.custom_date_placeholder")}
              </span>
            )}
          </Button>
        }
      />
      <PopoverContent
        align="start"
        className="w-auto p-0"
        onKeyDown={keepNavigationKeysInside}
      >
        <Calendar
          mode="single"
          weekStartsOn={1}
          captionLayout="dropdown"
          showOutsideDays={false}
          startMonth={range.first}
          endMonth={range.last}
          hidden={outside}
          disabled={outside}
          defaultMonth={selected ?? range.first}
          selected={selected}
          onSelect={(date) => {
            if (date === undefined) return;
            onChange(toInputDate(date));
            setOpen(false);
          }}
        />
      </PopoverContent>
    </Popover>
  );
}
