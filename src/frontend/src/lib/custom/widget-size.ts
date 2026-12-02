import type { WidgetSize } from "@/api/custom-client";

export const WIDGET_SIZES: readonly { value: WidgetSize; label: string }[] = [
  { value: "small", label: "Small" },
  { value: "medium", label: "Medium" },
  { value: "large", label: "Full width" },
];

export const DEFAULT_SIZE: WidgetSize = "medium";

export interface SizedWidget {
  place: number;
  widget: string;
  size: WidgetSize;
}

interface Layout {
  items?: unknown;
  widgets?: unknown;
}

function listedItems({ items, widgets }: Layout): unknown[] | undefined {
  const listed =
    items ??
    (Array.isArray(widgets) ? widgets.map((widget) => ({ widget })) : []);
  return Array.isArray(listed) ? listed : undefined;
}

function widgetItem(
  item: unknown
): { widget: string; size?: unknown } | undefined {
  if (item === null || typeof item !== "object") return undefined;
  const { widget } = item as { widget?: unknown };
  return typeof widget === "string" ? (item as { widget: string }) : undefined;
}

export function sizedWidgets(document: Layout): SizedWidget[] {
  return (listedItems(document) ?? []).flatMap((item, place) => {
    const found = widgetItem(item);
    if (!found) return [];

    const known = WIDGET_SIZES.find((option) => option.value === found.size);
    return [
      { place, widget: found.widget, size: known?.value ?? DEFAULT_SIZE },
    ];
  });
}

export function resized<T extends Layout>(
  body: T,
  place: number,
  size: WidgetSize
): T {
  const listed = listedItems(body);
  if (!listed) return body;

  const { widgets: _shorthand, ...kept } = body;
  const items = listed.map((item, at) => {
    const found = widgetItem(item);
    return at === place && found ? { ...found, size } : item;
  });
  return { ...kept, items } as T;
}
