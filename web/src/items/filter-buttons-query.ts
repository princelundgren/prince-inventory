import { useToast } from '@astryxdesign/core/Toast';
import {
  mutationOptions,
  queryOptions,
  useMutation,
  useMutationState,
  useQuery,
  useQueryClient,
  type QueryClient,
} from '@tanstack/react-query';
import { filterButtons, setFilterButtons } from '../api/generated/client';
import type { FieldDefinition, FilterButtons } from '../api/generated/model';
import { hasCode } from '../api/request';
import { writeFailure } from '../api/use-write';
import { togglePin } from './filter-buttons';

/** The signed-in person's stored choice of filter buttons. */
export const filterButtonsQuery = queryOptions({
  queryKey: ['filter-buttons'],
  queryFn: ({ signal }) => filterButtons({ signal }),
});

const saveKey = ['save-filter-buttons'];

/**
 * Saves run one after another, so the one made last is the one stored. A failed one stops being
 * pending at once: `onFailure` says why it failed, and what is stored is read again.
 */
export function saveFilterButtons(queryClient: QueryClient, onFailure: (error: Error) => void) {
  return mutationOptions({
    mutationKey: saveKey,
    scope: { id: 'filter-buttons' },
    mutationFn: (buttons: FilterButtons) => setFilterButtons(buttons),
    onSuccess: async (stored) => {
      await queryClient.cancelQueries(filterButtonsQuery);
      queryClient.setQueryData(filterButtonsQuery.queryKey, stored);
    },
    onError: (error) => {
      onFailure(error);
      // Not returned: the save would stay pending, and shown as chosen, while the read retries.
      void queryClient.invalidateQueries(filterButtonsQuery);
    },
  });
}

/**
 * The choice that the next pin starts from: that of the last save under way, else the stored one.
 * `undefined` until the stored one is read.
 */
export function latestChoice(queryClient: QueryClient): FilterButtons | undefined {
  const saving = queryClient
    .getMutationCache()
    .findAll({ mutationKey: saveKey, status: 'pending' })
    .at(-1);
  return (
    (saving?.state.variables as FilterButtons | undefined) ??
    queryClient.getQueryData(filterButtonsQuery.queryKey)
  );
}

/**
 * The person's filter buttons, showing a choice as soon as it is made, and pinning or unpinning.
 * A failed save shows a toast, and then what is stored.
 */
export function useFilterButtons(isEnabled: boolean) {
  const queryClient = useQueryClient();
  const showToast = useToast();
  const stored = useQuery({ ...filterButtonsQuery, enabled: isEnabled });
  const saving = useMutationState({
    filters: { mutationKey: saveKey, status: 'pending' },
    select: (mutation) => mutation.state.variables as FilterButtons,
  }).at(-1);
  const { mutate } = useMutation(
    saveFilterButtons(queryClient, (error) => {
      if (!hasCode(error, 'unauthenticated')) {
        showToast({ type: 'error', body: writeFailure(error) });
      }
    }),
  );

  return {
    stored,
    /** `null` is the default, `undefined` not read yet. */
    choice: saving === undefined ? stored.data?.filters : saving.filters,
    toggle: (fields: readonly FieldDefinition[], id: string) => {
      const current = latestChoice(queryClient);
      if (current !== undefined) {
        mutate({ filters: togglePin(current.filters, fields, id) });
      }
    },
  };
}
