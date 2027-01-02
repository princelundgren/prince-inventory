import { useQuery } from '@tanstack/react-query';
import { useMemo } from 'react';
import { locationOptions, locationsQuery } from '../locations/locations-query';

/** Every location, empty until they are known. */
export function useLocationOptions() {
  const tree = useQuery(locationsQuery);
  return useMemo(() => locationOptions(tree.data ?? []), [tree.data]);
}
