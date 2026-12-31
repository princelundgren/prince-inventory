import { queryOptions } from '@tanstack/react-query';
import { listPeople } from '../api/generated/client';

export const peopleQuery = queryOptions({
  queryKey: ['people'],
  queryFn: ({ signal }) => listPeople({ signal }),
});
