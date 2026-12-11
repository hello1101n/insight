import { useState } from "react";

import { QUEUE_FIRST_PAGE, QUEUE_MAX_ITEMS } from "@/api/identity-client";
import { useAttention } from "@/queries/identity-resolution";

export type ReviewQueue = ReturnType<typeof useReviewQueue>;

export function useReviewQueue(sources: readonly string[]) {
  const [readLength, setReadLength] = useState(QUEUE_FIRST_PAGE);
  const attention = useAttention(readLength, sources);
  const askedForMore = readLength > QUEUE_FIRST_PAGE;
  const capped = attention.data?.items_truncated === true;

  const data = attention.data;
  return {
    attention,
    count: data ? `${data.items.length}${capped ? "+" : ""}` : null,
    askedForMore,
    loadingMore: attention.isFetching && attention.isPlaceholderData,
    loadMore:
      capped && readLength < QUEUE_MAX_ITEMS
        ? () => setReadLength((asked) => Math.min(asked * 2, QUEUE_MAX_ITEMS))
        : null,
    retry: () => {
      if (askedForMore) setReadLength(QUEUE_FIRST_PAGE);
      else void attention.refetch();
    },
  };
}
