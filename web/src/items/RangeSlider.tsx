import { HStack } from '@astryxdesign/core/HStack';
import { Slider } from '@astryxdesign/core/Slider';
import { Spinner } from '@astryxdesign/core/Spinner';
import { Text } from '@astryxdesign/core/Text';
import { VStack } from '@astryxdesign/core/VStack';
import { useRef, useState } from 'react';
import {
  boundsFromThumbs,
  thumbPositions,
  type FieldBounds,
  type SliderScale,
} from './number-range';

/** Keys that move a slider thumb, which repeat while held. */
const SLIDER_KEYS = /^(Arrow|Page|Home$|End$)/;

interface RangeSliderProps {
  label: string;
  /** The query that the ends of the slider come from. */
  query: { isPending: boolean; isLoadingError: boolean };
  /** `undefined` when there is nothing to slide between. */
  scale: SliderScale | undefined;
  bounds: FieldBounds;
  format: (scale: SliderScale, position: number) => string;
  onApply: (bounds: FieldBounds) => void;
}

/** Two thumbs over the values that there are, applied on release. */
export function RangeSlider({ query, scale, ...props }: RangeSliderProps) {
  if (query.isPending) {
    return (
      <HStack hAlign="center">
        <Spinner size="sm" />
      </HStack>
    );
  }
  if (query.isLoadingError) {
    return (
      <Text type="supporting" color="secondary">
        Could not load the slider.
      </Text>
    );
  }
  return scale === undefined ? null : <Thumbs scale={scale} {...props} />;
}

type ThumbsProps = Omit<RangeSliderProps, 'query' | 'scale'> & { scale: SliderScale };

function Thumbs({ label, scale, bounds, format, onApply }: ThumbsProps) {
  const resting = thumbPositions(scale, bounds);
  const [moved, setMoved] = useState<[number, number] | null>(null);
  // The thumbs follow the bounds again once these or the slider's ends change.
  const source = JSON.stringify([
    bounds,
    scale.first,
    scale.last,
    scale.valueAt(scale.first),
    scale.valueAt(scale.last),
  ]);
  const [shownSource, setShownSource] = useState(source);
  if (shownSource !== source) {
    setShownSource(source);
    setMoved(null);
  }
  // Where the thumbs were moved to and not yet applied.
  const pending = useRef<[number, number] | null>(null);
  const isKeyHeld = useRef(false);
  const applyThumbs = () => {
    if (pending.current === null) {
      return;
    }
    const next = boundsFromThumbs(scale, bounds, pending.current);
    pending.current = null;
    if (next.min === bounds.min && next.max === bounds.max) {
      setMoved(null);
    } else {
      onApply(next);
    }
  };
  const formatValue = (position: number) => format(scale, position);

  return (
    <VStack
      gap={1}
      // A held arrow key moves the thumb many times, and is applied once, when let go.
      // A key let go outside the slider would otherwise hold back every later drag.
      onPointerDownCapture={() => {
        isKeyHeld.current = false;
      }}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) {
          isKeyHeld.current = false;
          applyThumbs();
        }
      }}
      onKeyDownCapture={(event) => {
        if (SLIDER_KEYS.test(event.key)) {
          isKeyHeld.current = true;
        }
      }}
      onKeyUp={(event) => {
        if (isKeyHeld.current && SLIDER_KEYS.test(event.key)) {
          isKeyHeld.current = false;
          applyThumbs();
        }
      }}
    >
      <Slider
        label={label}
        isLabelHidden
        width="100%"
        min={scale.first}
        max={scale.last}
        value={moved ?? resting}
        formatValue={formatValue}
        onChange={(next: [number, number]) => {
          pending.current = next;
          setMoved(next);
        }}
        onChangeEnd={(next: [number, number]) => {
          pending.current = next;
          if (!isKeyHeld.current) {
            applyThumbs();
          }
        }}
      />
      <HStack hAlign="between">
        <Text type="supporting" color="secondary">
          {formatValue(scale.first)}
        </Text>
        <Text type="supporting" color="secondary">
          {formatValue(scale.last)}
        </Text>
      </HStack>
    </VStack>
  );
}
