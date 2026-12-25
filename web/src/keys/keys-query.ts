import { queryOptions } from '@tanstack/react-query';
import { listApiKeys } from '../api/generated/client';

export const apiKeysQuery = queryOptions({
  queryKey: ['api-keys'],
  queryFn: ({ signal }) => listApiKeys({ signal }),
});
