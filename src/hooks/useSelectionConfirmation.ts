import { useState } from "react";

// Every edit and rescan replaces the Set, even when the same items are selected again.
export function useSelectionConfirmation<T>(selection: Set<string>, closed: T) {
  const [pending, setPending] = useState<{ selection: Set<string>; action: T } | null>(null);
  const action = selection.size && pending?.selection === selection ? pending.action : closed;
  return [action, (next: T) => setPending(next === closed ? null : { selection, action: next })] as const;
}
