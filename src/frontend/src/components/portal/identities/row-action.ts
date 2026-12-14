const ATTRIBUTE = "data-row-action";

export function rowActionProps(key: string): Record<typeof ATTRIBUTE, string> {
  return { [ATTRIBUTE]: key };
}

export function rowActionOf(root: HTMLElement | null, key: string): HTMLElement | null {
  return root?.querySelector<HTMLElement>(`[${ATTRIBUTE}="${CSS.escape(key)}"]`) ?? null;
}

export function firstRowAction(root: HTMLElement | null): HTMLElement | null {
  return root?.querySelector<HTMLElement>(`[${ATTRIBUTE}]`) ?? null;
}

export function rowActionAt(root: HTMLElement | null, index: number): HTMLElement | null {
  return root?.querySelector<HTMLElement>(`[data-index="${index}"] [${ATTRIBUTE}]`) ?? null;
}
