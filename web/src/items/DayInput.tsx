import { DateInput } from '@astryxdesign/core/DateInput';
import type { ISODateString } from '@astryxdesign/core/Calendar';

interface DayInputProps {
  label: string;
  /** `YYYY-MM-DD` */
  day: string | undefined;
  onChange: (day: string | undefined) => void;
}

export function DayInput({ label, day, onChange }: DayInputProps) {
  return (
    <DateInput
      size="sm"
      width="100%"
      label={label}
      // A browser's own date control does not report a half-typed date.
      presentation="adaptive-bottom-sheet"
      format="system_date"
      placeholder="YYYY-MM-DD"
      hasClear
      value={day as ISODateString | undefined}
      onChange={onChange}
    />
  );
}
