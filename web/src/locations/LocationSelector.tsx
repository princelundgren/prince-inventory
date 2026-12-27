import { Selector, SelectorOption } from '@astryxdesign/core/Selector';
import { useMemo } from 'react';
import type { LocationNode } from '../api/generated/model';
import { LocationLabel } from './LocationLabel';
import { locationOptions } from './locations-query';

interface LocationSelectorProps {
  label: string;
  tree: LocationNode[];
  /** The id of the location, or empty for none. */
  value: string;
  onChange: (location: string) => void;
  /** What no location means. */
  placeholder: string;
}

/** Chooses a location from its path, or none. */
export function LocationSelector({
  label,
  tree,
  value,
  onChange,
  placeholder,
}: LocationSelectorProps) {
  const locations = useMemo(
    () => new Map(locationOptions(tree).map((location) => [String(location.id), location])),
    [tree],
  );
  // The label is what a search looks in, so it is the whole path.
  const options = useMemo(
    () => [...locations].map(([value, { path }]) => ({ value, label: path })),
    [locations],
  );
  return (
    <Selector
      label={label}
      options={options}
      renderOption={(option) => {
        const location = locations.get(option.value);
        return location === undefined ? option.label : <LocationLabel {...location} />;
      }}
      // The closed control has one line, so it leads with the location's own name.
      renderValue={(option) => {
        const location = locations.get(option.value);
        return location === undefined ? (
          option.label
        ) : (
          <SelectorOption
            label={location.name}
            description={location.containers || undefined}
            layout="inline"
          />
        );
      }}
      placeholder={placeholder}
      hasSearch
      hasClear
      width="100%"
      value={value === '' ? null : value}
      onChange={(location) => onChange(location ?? '')}
    />
  );
}
