import { Selector } from '@astryxdesign/core/Selector';
import { useMemo } from 'react';
import type { LocationNode } from '../api/generated/model';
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
  const options = useMemo(
    () => locationOptions(tree).map(({ id, path }) => ({ value: String(id), label: path })),
    [tree],
  );
  return (
    <Selector
      label={label}
      options={options}
      placeholder={placeholder}
      hasSearch
      hasClear
      width="100%"
      value={value === '' ? null : value}
      onChange={(location) => onChange(location ?? '')}
    />
  );
}
