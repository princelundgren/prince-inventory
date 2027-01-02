import { DateInput } from '@astryxdesign/core/DateInput';
import { VStack } from '@astryxdesign/core/VStack';
import type { ISODateString } from '@astryxdesign/core/Calendar';
import type { BuiltInPanelProps } from './NamePanel';
import { PanelHeader } from './PanelHeader';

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
  const isActive = filter[from] !== undefined || filter[to] !== undefined;
  return (
    <VStack gap={3}>
      <PanelHeader
        title={title}
        headerStart={headerStart}
        onClear={
          isActive
            ? () =>
                onChange({ ...filter, [from]: undefined, [to]: undefined, offset: undefined })
            : undefined
        }
      />
      {[
        { parameter: from, label: 'From' },
        { parameter: to, label: 'To' },
      ].map(({ parameter, label }) => (
        <DateInput
          key={parameter}
          size="sm"
          width="100%"
          label={label}
          // A browser's own date control does not report a half-typed date.
          presentation="adaptive-bottom-sheet"
          format="system_date"
          placeholder="YYYY-MM-DD"
          hasClear
          value={filter[parameter] as ISODateString | undefined}
          onChange={(day) => onChange({ ...filter, [parameter]: day, offset: undefined })}
        />
      ))}
    </VStack>
  );
}
