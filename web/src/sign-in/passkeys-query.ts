import { queryOptions } from '@tanstack/react-query';
import { listPasskeys } from '../api/generated/client';

export const passkeysQuery = queryOptions({
  queryKey: ['passkeys'],
  queryFn: ({ signal }) => listPasskeys({ signal }),
});
