import type { Virtualizer } from "@tanstack/react-virtual";
import { useImperativeHandle, useState } from "react";

export interface ListHandle {
  focusRow: (key: string) => void;
}

const ROW_KEY = "data-list-row";

function rowElement(scroller: HTMLElement | null, key: string): HTMLElement | null {
  return scroller?.querySelector<HTMLElement>(`[${ROW_KEY}="${CSS.escape(key)}"]`) ?? null;
}

export function useKeyboardList({
  ref,
  scroller,
  virtualizer,
  keys,
  indexOf,
  selectedKey,
  selectOnArrow,
  onSelect,
  onOpen,
  onSpace,
}: {
  ref?: React.Ref<ListHandle>;
  scroller: React.RefObject<HTMLElement | null>;
  virtualizer: Virtualizer<HTMLDivElement, Element>;
  keys: readonly string[];
  indexOf: (key: string) => number;
  selectedKey: string | null;
  selectOnArrow: boolean;
  onSelect: (key: string) => void;
  onOpen: (key: string) => void;
  onSpace?: (key: string) => void;
}) {
  const [focused, setFocused] = useState<string | null>(null);
  const tabStop =
    [focused, selectedKey].find((key) => key !== null && keys.includes(key)) ?? keys[0];

  const focusRow = (key: string) => {
    const index = indexOf(key);
    if (index === -1) return;
    virtualizer.scrollToIndex(index, { align: "auto" });
    const shown = rowElement(scroller.current, key);
    if (shown) shown.focus();
    else requestAnimationFrame(() => rowElement(scroller.current, key)?.focus());
  };
  useImperativeHandle(ref, () => ({ focusRow }));

  const onKeyDown = (event: React.KeyboardEvent<HTMLElement>, key: string) => {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const next = keys[keys.indexOf(key) + (event.key === "ArrowDown" ? 1 : -1)];
      if (next === undefined) return;
      if (selectOnArrow) onSelect(next);
      focusRow(next);
      return;
    }
    if (event.key === " " && onSpace) {
      event.preventDefault();
      onSpace(key);
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      if (!event.repeat) onOpen(key);
    }
  };

  return (key: string) => ({
    [ROW_KEY]: key,
    tabIndex: key === tabStop ? 0 : -1,
    onFocus: () => setFocused(key),
    onKeyDown: (event: React.KeyboardEvent<HTMLElement>) => onKeyDown(event, key),
  });
}
