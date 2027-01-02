import { VStack } from '@astryxdesign/core/VStack';
import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { localDay } from './days';
import { DayInput } from './DayInput';
import { itemRangesQuery } from './items-query';
import { dayNumber, sliderScale } from './number-range';
import type { BuiltInPanelProps } from './NamePanel';
import { PanelHeader } from './PanelHeader';
import { RangeSlider } from './RangeSlider';

interface DateRangePanelProps extends BuiltInPanelProps {
  title: string;
  from: 'created_from' | 'updated_from';
  to: 'created_to' | 'updated_to';
}

/** The first and last day, both included. */
export function DateRangePanel({
  title,
  from,
  to,
  filter,
  onChange,
  headerStart,
}: DateRangePanelProps) {
  const [clearCount, setClearCount] = useState(0);
  const isActive = filter[from] !== undefined || filter[to] !== undefined;
  const ranges = useQuery(itemRangesQuery(filter, from === 'created_from' ? 'created' : 'updated'));
  const ends = from === 'created_from' ? ranges.data?.created_at : ranges.data?.updated_at;
  const days = ends ? [ends.low, ends.high].map((time) => dayNumber(localDay(time)) ?? NaN) : [];
  return (
    <VStack gap={3}>
      <PanelHeader
        title={title}
        headerStart={headerStart}
        onClear={
          isActive
            ? () => {
                setClearCount(clearCount + 1);
                onChange({ ...filter, [from]: undefined, [to]: undefined, offset: undefined });
              }
            : undefined
        }
      />
      {[
        { parameter: from, label: 'From' },
        { parameter: to, label: 'To' },
      ].map(({ parameter, label }) => (
        <DayInput
          key={parameter}
          label={label}
          day={filter[parameter]}
          onChange={(day) => onChange({ ...filter, [parameter]: day, offset: undefined })}
        />
      ))}
      {/* Remounted by Clear, to drop a move a held key has yet to apply. */}
      <RangeSlider
        key={`slider-${clearCount}`}
        label={`${title} range`}
        query={ranges}
        scale={sliderScale(days, 'date')}
        bounds={{ min: filter[from], max: filter[to] }}
        format={(scale, position) => scale.textAt(position)}
        onApply={({ min, max }) => onChange({ ...filter, [from]: min, [to]: max, offset: undefined })}
      />
    </VStack>
  );
}
