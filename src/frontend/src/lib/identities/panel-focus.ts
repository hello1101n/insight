const FIRST_ACTION = "button:not(:disabled), input:not(:disabled)";

export function focusFirstAction(panel: HTMLElement | null): void {
  panel?.querySelector<HTMLElement>(FIRST_ACTION)?.focus();
}
