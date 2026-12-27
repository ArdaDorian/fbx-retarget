import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open } from "@tauri-apps/plugin-dialog";
import { useCallback, useEffect, useRef, useState } from "react";
import * as api from "./api";
import type { OnExisting, Outcome, RootMotion, TargetInfo } from "./api";
import { FileList, hasWarnings, type Item } from "./FileList";
import "./App.css";

const FBX = [{ name: "FBX", extensions: ["fbx"] }];
const WAITING = { status: "waiting" } as const;
const MODES: [RootMotion, string][] = [
  ["horizontal", "Horizontal"],
  ["full", "Horizontal + vertical"],
  ["in-place", "Off (in place)"],
];
const FILTERS = {
  all: ["All files", () => true],
  converted: ["Converted", (i: Item) => i.state.status === "converted"],
  warnings: ["With warnings", hasWarnings],
  failed: ["Failed", (i: Item) => i.state.status === "failed"],
} as const;
type Filter = keyof typeof FILTERS;

const files = (count: number) => (count === 1 ? "1 file" : `${count} files`);

const toSource = ({ path, relative }: Item) => ({ path, relative });

export default function App() {
  const [loaded, setLoaded] = useState(false);
  const [target, setTarget] = useState<TargetInfo | null>(null);
  const [output, setOutput] = useState<string | null>(null);
  const [rootMotion, setRootMotion] = useState<RootMotion>("horizontal");
  const [items, setItems] = useState<Item[]>([]);
  const [filter, setFilter] = useState<Filter>("all");
  const [misfit, setMisfit] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [run, setRun] = useState<{ done: number; total: number } | null>(null);
  const [cancelling, setCancelling] = useState(false);
  const [question, setQuestion] = useState<{
    indices: number[];
    conflicts: number;
  } | null>(null);
  const [dragging, setDragging] = useState(false);
  const [copied, setCopied] = useState(false);
  const locked = run !== null || question !== null;

  // the drop handler is registered once and needs the current values
  const latest = useRef({ locked, output });
  latest.current = { locked, output };
  // covers the moment between a click and the next render
  const starting = useRef(false);

  const attempt = useCallback(async (action: () => Promise<unknown>) => {
    setMessage(null);
    try {
      await action();
    } catch (error) {
      setMessage(String(error));
    }
  }, []);

  useEffect(() => {
    attempt(async () => {
      const settings = await api.loadSettings();
      setTarget(settings.target);
      setOutput(settings.output);
      setRootMotion(settings.root_motion);
      setMessage(settings.problem);
    }).finally(() => setLoaded(true));
  }, [attempt]);

  const addPaths = useCallback(
    (paths: string[]) =>
      attempt(async () => {
        const found = await api.collect(paths, latest.current.output);
        if (latest.current.locked) return;
        setItems((items) => {
          const known = new Set(items.map((item) => item.path));
          const added = found.files.filter((file) => !known.has(file.path));
          return [...items, ...added.map((f) => ({ ...f, state: WAITING }))];
        });
        const notes = [...found.problems];
        if (found.files.length === 0) notes.push("No FBX files found.");
        else if (found.ignored > 0)
          notes.push(`${files(found.ignored)} ignored, not FBX.`);
        if (notes.length > 0) setMessage(notes.join("\n"));
      }),
    [attempt],
  );

  useEffect(() => {
    const listening = getCurrentWebview().onDragDropEvent(({ payload }) => {
      const { locked } = latest.current;
      setDragging(
        !locked && (payload.type === "enter" || payload.type === "over"),
      );
      if (payload.type === "drop" && !locked) addPaths(payload.paths);
    });
    return () => {
      listening.then((stop) => stop());
    };
  }, [addPaths]);

  // depends on the paths only, not on the progress of every file
  const paths = items.map((item) => item.path).join("\n");
  useEffect(() => {
    let current = true;
    setMisfit(null);
    if (output !== null && items.length > 0) {
      api.check(items.map(toSource), output).then(
        () => {},
        (error) => current && setMisfit(String(error)),
      );
    }
    return () => {
      current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [paths, output]);

  /** Results belong to the settings they were made with. */
  const forgetResults = () =>
    setItems((items) => items.map((item) => ({ ...item, state: WAITING })));

  const chooseTarget = () =>
    attempt(async () => {
      const path = await open({ filters: FBX, title: "Choose SKM_Manny FBX" });
      if (path === null) return;
      setTarget(await api.setTarget(path));
      forgetResults();
    });

  const chooseOutput = () =>
    attempt(async () => {
      const path = await open({ directory: true, title: "Output folder" });
      if (path === null || path === output) return;
      await api.setOutput(path);
      setOutput(path);
      forgetResults();
    });

  const chooseMode = (mode: RootMotion) =>
    attempt(async () => {
      setRootMotion(mode);
      forgetResults();
      await api.setRootMotion(mode);
    });

  const add = (directory: boolean) =>
    attempt(async () => {
      const filters = directory ? undefined : FBX;
      const paths = await open({ directory, multiple: true, filters });
      if (paths !== null) await addPaths(paths);
    });

  const remove = useCallback(
    (path: string) =>
      setItems((items) => items.filter((item) => item.path !== path)),
    [],
  );

  const setState = (index: number, state: Item["state"]) =>
    setItems((items) =>
      items.map((item, i) => (i === index ? { ...item, state } : item)),
    );

  const convert = (indices: number[], existing: OnExisting) =>
    attempt(async () => {
      if (output === null || starting.current) return;
      starting.current = true;
      setQuestion(null);
      setCancelling(false);
      setCopied(false);
      setFilter("all");
      setRun({ done: 0, total: indices.length });
      const chosen = new Set(indices);
      const sources = items.map(toSource);
      setItems((items) =>
        items.map((item, i) =>
          chosen.has(i) ? { ...item, state: WAITING } : item,
        ),
      );
      try {
        const outcomes = await api.convert(
          { files: sources, indices, output, rootMotion, existing },
          (progress) => {
            if (progress.kind === "started") {
              setItems((items) =>
                items.map((item, i) =>
                  i === progress.index && item.state.status === "waiting"
                    ? { ...item, state: { status: "converting" } }
                    : item,
                ),
              );
            } else {
              setState(progress.index, progress.outcome);
              setRun((run) => run && { ...run, done: run.done + 1 });
            }
          },
        );
        const results = new Map(indices.map((index, i) => [index, outcomes[i]]));
        setItems((items) =>
          items.map((item, i) => {
            const state = results.get(i);
            return state ? { ...item, state } : item;
          }),
        );
      } finally {
        starting.current = false;
        setRun(null);
      }
    });

  /** Asks first when output files exist. */
  const start = (indices: number[]) =>
    attempt(async () => {
      if (output === null) return;
      setRun({ done: 0, total: indices.length }); // locks the list during the check
      let conflicts = 0;
      try {
        const exists = await api.check(items.map(toSource), output);
        conflicts = indices.filter((index) => exists[index]).length;
      } finally {
        setRun(null);
      }
      if (conflicts > 0) setQuestion({ indices, conflicts });
      else await convert(indices, "skip");
    });

  const indicesOf = (...states: Item["state"]["status"][]) =>
    items.flatMap((item, i) => (states.includes(item.state.status) ? [i] : []));
  const pending = indicesOf("waiting", "cancelled", "skipped");
  const failed = indicesOf("failed");
  const converted = indicesOf("converted").length;
  const skipped = indicesOf("skipped").length;
  const cancelled = indicesOf("cancelled").length;
  const warned = items.filter(hasWarnings).length;
  const finished = items.filter(
    ({ state }) => state.status !== "waiting" && state.status !== "converting",
  );

  const missing = [
    target === null && "the target mannequin",
    output === null && "an output folder",
    items.length === 0 && "files to convert",
  ].filter((part) => part !== false);
  const blocked = !loaded
    ? "Loading…"
    : missing.length > 0
      ? `Still needed: ${missing.join(", ")}.`
      : misfit !== null
        ? misfit
        : pending.length === 0
          ? "No files are waiting."
          : null;

  const copyReport = () =>
    attempt(async () => {
      const entries = finished.map(({ relative, state }) => ({
        name: relative,
        outcome: state as Outcome,
      }));
      await navigator.clipboard.writeText(await api.report(entries));
      setCopied(true);
    });

  const visible = items.filter(FILTERS[filter][1]);

  return (
    <main className={dragging ? "dragging" : ""}>
      <section className="settings" aria-label="Settings">
        <span className="label">Target</span>
        <span className="value">
          {target ? (
            `${target.name} · ${target.profile}`
          ) : (
            <>
              Choose your SKM_Manny FBX
              <small>
                In Unreal, right-click SKM_Manny, then Asset Actions › Export,
                and save it as FBX. You only do this once.
              </small>
            </>
          )}
        </span>
        <button onClick={chooseTarget} disabled={locked}>
          {target ? "Change" : "Choose"}
        </button>

        <span className="label">Output</span>
        <span className="value path" title={output ?? undefined}>
          {output ?? "Choose where converted files go"}
        </span>
        <span className="buttons">
          {output && (
            <button onClick={() => attempt(api.openOutput)}>Open</button>
          )}
          <button onClick={chooseOutput} disabled={locked}>
            {output ? "Change" : "Choose"}
          </button>
        </span>

        <span className="label">Root motion</span>
        <fieldset disabled={locked}>
          <legend>Root motion</legend>
          {MODES.map(([mode, label]) => (
            <label key={mode}>
              <input
                type="radio"
                name="root-motion"
                checked={rootMotion === mode}
                onChange={() => chooseMode(mode)}
              />
              {label}
            </label>
          ))}
        </fieldset>
      </section>

      {message && (
        <p className="message" role="alert">
          {message}
          <button onClick={() => setMessage(null)} aria-label="Dismiss">
            ×
          </button>
        </p>
      )}

      <section className="toolbar">
        <span>{items.length > 0 ? files(items.length) : "No files yet"}</span>
        {items.length > 0 && (
          <select
            aria-label="Show"
            value={filter}
            onChange={(event) => setFilter(event.target.value as Filter)}
          >
            {Object.entries(FILTERS).map(([key, [label]]) => (
              <option key={key} value={key}>
                {label}
              </option>
            ))}
          </select>
        )}
        <span className="space" />
        <button onClick={() => add(false)} disabled={locked}>
          Add files
        </button>
        <button onClick={() => add(true)} disabled={locked}>
          Add folder
        </button>
        <button
          onClick={() => setItems([])}
          disabled={locked || items.length === 0}
        >
          Clear
        </button>
      </section>

      {visible.length > 0 ? (
        <FileList items={visible} locked={locked} onRemove={remove} />
      ) : (
        <div className="empty">
          {items.length > 0
            ? "No files match this filter."
            : "Drop Mixamo FBX files or folders here"}
        </div>
      )}

      <footer>
        {run ? (
          <>
            <progress value={run.done} max={run.total} aria-label="Progress" />
            <span>
              {run.done} / {run.total}
            </span>
            <button
              disabled={cancelling}
              onClick={() => {
                setCancelling(true);
                attempt(api.cancel);
              }}
            >
              {cancelling ? "Cancelling…" : "Cancel"}
            </button>
          </>
        ) : (
          <>
            <div className="summary" role="status">
              {finished.length > 0 && (
                <strong>
                  {converted} converted
                  {warned > 0 && ` (${warned} with warnings, output written)`}
                  {` · ${failed.length} failed`}
                  {skipped > 0 && ` · ${skipped} skipped`}
                  {cancelled > 0 && ` · ${cancelled} cancelled`}
                </strong>
              )}
              {blocked && <span className="reason">{blocked}</span>}
            </div>
            {finished.length > 0 && (
              <button onClick={copyReport}>
                {copied ? "Copied" : "Copy report"}
              </button>
            )}
            {failed.length > 0 && (
              <button
                disabled={locked || misfit !== null}
                onClick={() => start(failed)}
              >
                Retry failed ({failed.length})
              </button>
            )}
            <button
              className="primary"
              disabled={locked || blocked !== null}
              onClick={() => start(pending)}
            >
              {pending.length > 0
                ? `Convert ${files(pending.length)}`
                : "Convert"}
            </button>
          </>
        )}
      </footer>

      {question && (
        <ConflictDialog
          conflicts={question.conflicts}
          onChoose={(existing) => convert(question.indices, existing)}
          onClose={() => setQuestion(null)}
        />
      )}
    </main>
  );
}

function ConflictDialog(props: {
  conflicts: number;
  onChoose: (existing: OnExisting) => void;
  onClose: () => void;
}) {
  const dialog = useRef<HTMLDialogElement>(null);
  const skip = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    dialog.current?.showModal(); // focuses the first button
    skip.current?.focus();
  }, []);
  const { conflicts, onChoose, onClose } = props;
  return (
    <dialog ref={dialog} onClose={onClose} aria-labelledby="conflict-title">
      <h2 id="conflict-title">
        {conflicts === 1
          ? "1 output file already exists"
          : `${conflicts} output files already exist`}
      </h2>
      <p>
        Skip leaves them as they are. Keep both saves new files with a number.
        Replace overwrites the old output. Your source files never change.
      </p>
      <div className="buttons">
        <button onClick={onClose}>Cancel</button>
        <span className="space" />
        <button onClick={() => onChoose("replace")}>Replace</button>
        <button onClick={() => onChoose("keep-both")}>Keep both</button>
        <button
          ref={skip}
          className="primary"
          onClick={() => onChoose("skip")}
        >
          Skip
        </button>
      </div>
    </dialog>
  );
}
