import type { BuiltInFilterId } from './built-in-filters';
import { DateRangePanel } from './DateRangePanel';
import {
  CREATED_FILTER,
  LOCATION_FILTER,
  NAME_FILTER,
  QUANTITY_FILTER,
  UPDATED_FILTER,
} from './filter-buttons';
import { LocationPanel } from './LocationPanel';
import { NamePanel, type BuiltInPanelProps } from './NamePanel';
import { QuantityPanel } from './QuantityPanel';

export function BuiltInFilterPanel({ id, ...props }: BuiltInPanelProps & { id: BuiltInFilterId }) {
  switch (id) {
    case NAME_FILTER:
      return <NamePanel {...props} />;
    case LOCATION_FILTER:
      return <LocationPanel {...props} />;
    case QUANTITY_FILTER:
      return <QuantityPanel {...props} />;
    case CREATED_FILTER:
      return <DateRangePanel title="Added" from="created_from" to="created_to" {...props} />;
    case UPDATED_FILTER:
      return <DateRangePanel title="Updated" from="updated_from" to="updated_to" {...props} />;
  }
}
