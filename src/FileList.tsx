import { memo } from "react";
import type { Outcome, SourceFile } from "./api";

export type Item = SourceFile & {
  state: { status: "waiting" } | { status: "converting" } | Outcome;
};

export const hasWarnings = ({ state }: Item) =>
  state.status === "converted" && state.warnings.length > 0;

const LABELS = {
  waiting: ["·", "Waiting"],
  converting: ["◌", "Converting…"],
  converted: ["✓", "Converted"],
  skipped: ["–", "Skipped"],
  failed: ["✕", "Failed"],
  cancelled: ["–", "Cancelled"],
} as const;

const fileName = (path: string) => path.split(/[\\/]/).pop();

function details({ relative, state }: Item): string[] {
  switch (state.status) {
    case "failed":
      return [state.reason];
    case "skipped":
      return ["The output file already exists"];
    case "converted": {
      const lines = [...state.warnings];
      const name = fileName(state.output);
      if (name !== fileName(relative)) lines.push(`Saved as ${name}`);
      if (state.foot)
        lines.push(`Feet below floor: ${state.foot.cm.toFixed(1)} cm`);
      return lines;
    }
    default:
      return [];
  }
}

type RowProps = {
  item: Item;
  locked: boolean;
  onRemove: (path: string) => void;
};

const Row = memo(function Row({ item, locked, onRemove }: RowProps) {
  const warned = hasWarnings(item);
  const [icon, label] = warned
    ? ["!", "Converted, with warning"]
    : LABELS[item.state.status];
  return (
    <li className={`row ${warned ? "warned" : item.state.status}`}>
      <span className="icon" aria-hidden="true">
        {icon}
      </span>
      <span className="name" title={item.path}>
        {item.relative}
      </span>
      <span className="status">
        {label}
        {details(item).map((line) => (
          <small key={line}>{line}</small>
        ))}
      </span>
      <button
        className="remove"
        disabled={locked}
        onClick={() => onRemove(item.path)}
        aria-label={`Remove ${item.relative}`}
        title="Remove from list"
      >
        ×
      </button>
    </li>
  );
});

export function FileList(props: {
  items: Item[];
  locked: boolean;
  onRemove: (path: string) => void;
}) {
  return (
    <ul className="files">
      {props.items.map((item) => (
        <Row
          key={item.path}
          item={item}
          locked={props.locked}
          onRemove={props.onRemove}
        />
      ))}
    </ul>
  );
}
