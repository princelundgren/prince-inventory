import type { UseQueryResult } from '@tanstack/react-query';
import { useState } from 'react';

/** Whether this is what the server has now, not what the app read for an earlier page. */
export function isCurrent<Data>(
  query: UseQueryResult<Data>,
): query is UseQueryResult<Data> & { data: Data } {
  return query.isSuccess && query.isFetchedAfterMount;
}

/** The first value there is. A form keeps it, so that reading data again changes nothing in it. */
export function useFirst<Value>(value: Value | undefined): Value | undefined {
  const [first, setFirst] = useState(value);
  if (first === undefined && value !== undefined) {
    setFirst(value);
  }
  return first;
}
