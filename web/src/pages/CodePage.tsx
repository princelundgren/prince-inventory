import { Button } from '@astryxdesign/core/Button';
import { useQuery } from '@tanstack/react-query';
import { Navigate, useParams } from 'react-router';
import { hasCode } from '../api/request';
import { itemCodeQuery } from '../items/item-query';
import { NotLoaded, Problem } from './missing-data';

/**
 * Where a label leads: replaces itself in the history with the page of the record that has the
 * code, so that going back does not lead here again.
 */
export function CodePage() {
  const { code = '' } = useParams();
  const item = useQuery(itemCodeQuery(code));

  if (hasCode(item.error, 'not_found')) {
    return (
      <Problem
        title="Not found"
        description="No record has this code."
        action={<Button label="All items" href="/" />}
      />
    );
  }
  if (item.data === undefined) {
    return <NotLoaded title="Could not get the record" queries={[item]} />;
  }
  return <Navigate to={`/items/${item.data.id}`} replace />;
}
