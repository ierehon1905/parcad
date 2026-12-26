import { Icon, type IconName } from "../icons";
import { tip } from "../tooltip";
import { SEGMENT_TROUGH, Toggle } from "./Toggle";

/** A closed set of choices, all of them visible at once. */
export function Segments({
  value,
  options,
  fill = false,
  onPick,
}: {
  value: string;
  options: { value: string; icon?: IconName; label: string; tip?: { title: string; text: string } }[];
  /** The choices share the whole width they are given. */
  fill?: boolean;
  onPick: (value: string) => void;
}) {
  return (
    <div class={SEGMENT_TROUGH}>
      {options.map((option) => (
        <Toggle
          key={option.value}
          size="segment"
          grow={fill}
          pressed={option.value === value}
          onClick={() => onPick(option.value)}
          {...(option.tip ? tip(option.tip) : {})}
        >
          {option.icon && <Icon name={option.icon} class="size-3.5 shrink-0" />}
          <span>{option.label}</span>
        </Toggle>
      ))}
    </div>
  );
}
