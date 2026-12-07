import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";

import {
  createApiToken,
  listApiTokens,
  revokeApiToken,
  type ApiTokenRequest,
  type RevokeReason,
} from "@/api/api-tokens-client";
import { sessionAuthorizationScope } from "@/auth/session-scope";
import { useAuth } from "@/auth/use-auth";

const LIST_KEY = ["api-tokens", "list"] as const;

export function useApiTokens(includeInactive: boolean) {
  const { session } = useAuth();
  return useInfiniteQuery({
    queryKey: [
      ...LIST_KEY,
      sessionAuthorizationScope(session),
      includeInactive,
    ],
    queryFn: ({ pageParam, signal }) =>
      listApiTokens({ includeInactive, cursor: pageParam }, signal),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (page) => page.next_cursor ?? undefined,
    staleTime: 0,
    refetchOnMount: "always",
  });
}

export function useCreateApiToken() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: (body: ApiTokenRequest) => createApiToken(body),
    gcTime: 0,
    onSuccess: () => client.invalidateQueries({ queryKey: LIST_KEY }),
  });
}

export function useRevokeApiToken() {
  const client = useQueryClient();
  return useMutation({
    mutationFn: ({
      tokenId,
      reason,
    }: {
      tokenId: string;
      reason: RevokeReason;
    }) => revokeApiToken(tokenId, reason),
    onSuccess: () => client.invalidateQueries({ queryKey: LIST_KEY }),
  });
}
