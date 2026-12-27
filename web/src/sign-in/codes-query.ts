import { queryOptions } from '@tanstack/react-query';
import { getCodes } from '../api/generated/client';

export const codesQuery = queryOptions({
  queryKey: ['codes'],
  queryFn: ({ signal }) => getCodes({ signal }),
});
